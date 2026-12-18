/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: `text-overflow: ellipsis` y `-webkit-line-clamp`.
//!
//! Los puntos suspensivos solo afectan a lo que se pinta. Las cajas y los anchos de
//! desplazamiento siguen siendo los del texto entero, como en los demás navegadores: muchas webs
//! comparan `scrollWidth` con `clientWidth` para saber si un texto está recortado.

use std::sync::Arc;

use app_units::Au;
use atomic_refcell::AtomicRefCell;
use malloc_size_of_derive::MallocSizeOf;
use style::Zero;
use style::computed_values::_webkit_box_orient::T as BoxOrient;
use style::properties::ComputedValues;
use style::values::specified::box_::DisplayInside;
use style::values::specified::text::TextOverflowSide;
use style::computed_values::overflow_x::T as Overflow;
use webrender_api::FontInstanceKey;

use super::SharedInlineStyles;
use crate::context::LayoutContext;
use crate::flow::inline::text_run::get_font_for_first_font_for_style;
use crate::fragment_tree::{BoxFragment, Fragment, PositioningFragment, TextFragment};
use crate::geom::PhysicalRect;

/// Qué parte de un texto se pinta y dónde van los puntos suspensivos. Las posiciones son
/// horizontales y relativas al borde izquierdo del fragmento.
#[derive(Clone, MallocSizeOf)]
pub(crate) struct TextTruncation {
    pub visible_start: Au,
    pub visible_end: Au,
    pub ellipsis: Option<Ellipsis>,
}

#[derive(Clone, MallocSizeOf)]
pub(crate) struct Ellipsis {
    pub x: Au,
    pub advance: Au,
    #[ignore_malloc_size_of = "Son dos enteros"]
    pub font_key: FontInstanceKey,
    /// Cada glifo con su distancia al comienzo de los puntos suspensivos.
    pub glyphs: Vec<(u32, Au)>,
    /// El estilo del bloque; si no lo hay se usa el del propio texto.
    pub styles: Option<SharedInlineStyles>,
}

pub(crate) type SharedTruncation = AtomicRefCell<Option<Box<TextTruncation>>>;

/// Si los textos que se salen de una caja con este estilo acaban en puntos suspensivos.
pub(crate) fn applies_to(style: &ComputedValues) -> bool {
    style.get_box().overflow_x != Overflow::Visible &&
        !style.writing_mode.is_vertical() &&
        style.get_text().text_overflow.second != TextOverflowSide::Clip
}

/// El número de líneas al que recorta el contenido una caja con este estilo.
/// <https://drafts.csswg.org/css-overflow-4/#webkit-line-clamp>
pub(crate) fn line_clamp(style: &ComputedValues) -> Option<usize> {
    let lines = style.get_box().line_clamp.max_lines.lines_value()?.0;
    (style.get_box().display.inside() == DisplayInside::FlowRoot &&
        style.get_position()._webkit_box_orient == BoxOrient::Vertical &&
        !style.writing_mode.is_vertical())
    .then_some(lines.max(1) as usize)
}

fn make_ellipsis(
    style: &ComputedValues,
    styles: Option<&SharedInlineStyles>,
    layout_context: &LayoutContext,
) -> Option<Ellipsis> {
    let font =
        get_font_for_first_font_for_style(&style.to_arc(), &layout_context.font_context)?;
    let text: &[char] = if font.has_glyph_for('…') {
        &['…']
    } else {
        &['.', '.', '.']
    };
    let mut advance = Au::zero();
    let mut glyphs = Vec::with_capacity(text.len());
    for character in text {
        let glyph = font.glyph_index(*character)?;
        glyphs.push((glyph, advance));
        advance += Au::from_f64_px(font.glyph_h_advance(glyph));
    }
    Some(Ellipsis {
        x: Au::zero(),
        advance,
        font_key: font.key(layout_context.painter_id, &layout_context.font_context),
        glyphs,
        styles: styles.cloned(),
    })
}

enum Item<'a> {
    Text(&'a Arc<TextFragment>),
    Atomic,
}

/// Recorre el contenido de una línea con su posición horizontal dentro de ella.
fn collect_items<'a>(children: &'a [Fragment], origin: Au, items: &mut Vec<(Item<'a>, Au, Au)>) {
    for child in children {
        match child {
            Fragment::Text(text) => {
                let rect = text.base.rect();
                let start = origin + rect.origin.x;
                items.push((Item::Text(text), start, start + rect.size.width));
            },
            Fragment::Box(fragment) => {
                if fragment.with_style().is_inline_box() {
                    let start = origin + fragment.content_rect().origin.x;
                    collect_items(&fragment.children, start, items);
                } else {
                    let rect = fragment.margin_rect();
                    let start = origin + rect.origin.x;
                    items.push((Item::Atomic, start, start + rect.size.width));
                }
            },
            _ => {},
        }
    }
}

/// Pone puntos suspensivos en una línea si su contenido no cabe, o siempre con `always_add`.
pub(crate) fn truncate_line(
    line: &PositioningFragment,
    style: &ComputedValues,
    styles: Option<&SharedInlineStyles>,
    layout_context: &LayoutContext,
    always_add: bool,
) {
    let mut items = Vec::new();
    collect_items(&line.children, Au::zero(), &mut items);
    let width = line.base.rect().size.width;
    let is_rtl = !style.writing_mode.is_bidi_ltr();
    // En un bloque de derecha a izquierda el texto se sale por la izquierda.
    let to_inline = |start: Au, end: Au| {
        if is_rtl {
            (width - end, width - start)
        } else {
            (start, end)
        }
    };
    let overflows = items.iter().any(|(item, start, end)| {
        // El espacio que cuelga al final de la línea no cuenta.
        let hanging = match item {
            Item::Text(text) => text
                .glyphs
                .last()
                .map_or(Au::zero(), |slice| slice.hangable_advance()),
            Item::Atomic => Au::zero(),
        };
        to_inline(*start, *end).1 - hanging > width
    });
    if !overflows && !always_add {
        return;
    }
    let Some(ellipsis) = make_ellipsis(style, styles, layout_context) else {
        return;
    };

    items.sort_by_key(|(_, start, end)| to_inline(*start, *end).0);
    let limit = width - ellipsis.advance;
    let mut last_visible: Option<(&Arc<TextFragment>, Au, Au)> = None;
    let mut placed = false;
    for (item, start, end) in &items {
        let (inline_start, inline_end) = to_inline(*start, *end);
        let Item::Text(text) = item else {
            if inline_end > limit && !placed && let Some((text, start, _)) = last_visible {
                let size = text.base.rect().size.width;
                place(text, &ellipsis, start, Au::zero(), size, size, is_rtl);
                placed = true;
            }
            continue;
        };
        let size = *end - *start;
        if placed {
            *text.truncation.borrow_mut() = Some(Box::new(TextTruncation {
                visible_start: Au::zero(),
                visible_end: Au::zero(),
                ellipsis: None,
            }));
            continue;
        }
        if inline_end <= limit {
            last_visible = Some((text, *start, size));
            continue;
        }

        // Cuánto de este texto cabe antes de los puntos suspensivos, en letras enteras.
        let room = limit - inline_start;
        let mut fitting = Au::zero();
        let text_is_rtl = text.glyphs.first().is_some_and(|slice| slice.is_rtl());
        let mut advances: Vec<Au> = text
            .glyphs
            .iter()
            .flat_map(|slice| {
                let mut advances: Vec<Au> = slice
                    .glyphs()
                    .map(|glyph| {
                        let mut advance = glyph.advance();
                        if glyph.char_is_word_separator() {
                            advance += text.justification_adjustment;
                        }
                        advance
                    })
                    .collect();
                if text_is_rtl {
                    advances.reverse();
                }
                advances
            })
            .collect();
        if text_is_rtl != is_rtl {
            advances.reverse();
        }
        let is_first = last_visible.is_none();
        for (index, advance) in advances.into_iter().enumerate() {
            // La primera letra de la línea se ve siempre.
            if fitting + advance > room && !(is_first && index == 0) {
                break;
            }
            fitting += advance;
        }
        if fitting.is_zero() && let Some((previous, start, size)) = last_visible {
            place(previous, &ellipsis, start, Au::zero(), size, size, is_rtl);
            *text.truncation.borrow_mut() = Some(Box::new(TextTruncation {
                visible_start: Au::zero(),
                visible_end: Au::zero(),
                ellipsis: None,
            }));
        } else {
            place(text, &ellipsis, *start, Au::zero(), fitting, size, is_rtl);
        }
        placed = true;
    }

    if !placed && let Some((text, start, size)) = last_visible {
        place(text, &ellipsis, start, Au::zero(), size, size, is_rtl);
    }
}

fn place(
    text: &TextFragment,
    ellipsis: &Ellipsis,
    _start: Au,
    visible_from: Au,
    visible_to: Au,
    size: Au,
    is_rtl: bool,
) {
    // El espacio final del último texto visible no separa la letra de los puntos.
    let (visible_start, visible_end, x) = if is_rtl {
        (
            size - visible_to,
            size - visible_from,
            size - visible_to - ellipsis.advance,
        )
    } else {
        (visible_from, visible_to, visible_to)
    };
    *text.truncation.borrow_mut() = Some(Box::new(TextTruncation {
        visible_start,
        visible_end,
        ellipsis: Some(Ellipsis {
            x,
            ..ellipsis.clone()
        }),
    }));
}

/// Busca las líneas del contenido de una caja con `-webkit-line-clamp`, pone puntos suspensivos
/// en la última que se ve y devuelve la altura hasta ella, si hay más líneas después.
pub(crate) fn clamp_lines<'a>(
    fragments: impl Iterator<Item = (&'a Fragment, Au)>,
    max_lines: usize,
    style: &ComputedValues,
    layout_context: &LayoutContext,
) -> Option<Au> {
    let mut lines = Vec::new();
    for (fragment, block_start) in fragments {
        collect_lines(fragment, block_start, max_lines + 1, &mut lines);
    }
    if lines.len() <= max_lines {
        return None;
    }
    let (line, bottom) = &lines[max_lines - 1];
    truncate_line(line, style, None, layout_context, true /* always_add */);
    Some(*bottom)
}

fn collect_lines(
    fragment: &Fragment,
    block_start: Au,
    max_lines: usize,
    lines: &mut Vec<(Arc<PositioningFragment>, Au)>,
) {
    if lines.len() >= max_lines {
        return;
    }
    match fragment {
        Fragment::Positioning(positioning) => {
            let height = positioning.base.rect().size.height;
            if positioning.is_line_box() {
                if !height.is_zero() {
                    lines.push((positioning.clone(), block_start + height));
                }
                return;
            }
            for child in &positioning.children {
                collect_lines(child, block_start + child_top(child), max_lines, lines);
            }
        },
        Fragment::Box(fragment) if participates_in_parent_lines(fragment) => {
            for child in &fragment.children {
                collect_lines(child, block_start + child_top(child), max_lines, lines);
            }
        },
        _ => {},
    }
}

fn participates_in_parent_lines(fragment: &BoxFragment) -> bool {
    use crate::style_ext::ComputedValuesExt;
    let style = fragment.style();
    style.get_box().display.inside() == DisplayInside::Flow &&
        !style.establishes_block_formatting_context(fragment.base.flags)
}

fn child_top(fragment: &Fragment) -> Au {
    let rect: PhysicalRect<Au> = match fragment {
        Fragment::Positioning(fragment) => fragment.base.rect(),
        Fragment::Box(fragment) => fragment.content_rect(),
        _ => return Au::zero(),
    };
    rect.origin.y
}
