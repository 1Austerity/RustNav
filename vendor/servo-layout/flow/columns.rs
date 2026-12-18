/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: contenido en varias columnas (`column-count` y `column-width`).
//! <https://drafts.csswg.org/css-multicol/>
//!
//! El contenido se dispone primero en una sola columna, con el ancho de las definitivas, y después
//! se reparte: se corta entre líneas o entre cajas que no se pueden partir, y cada trozo se lleva a
//! su columna. Una caja que ocupa varias columnas solo dibuja su fondo y su borde en la primera.

use app_units::Au;
use style::Zero;
use style::properties::ComputedValues;
use style::values::computed::{BreakWithin, ColumnSpan};
use style::values::generics::column::GenericColumnCount;
use style::values::generics::length::{
    GenericLengthPercentageOrAuto, GenericLengthPercentageOrNormal,
};
use style::values::specified::box_::{DisplayInside, DisplayOutside};

use super::{
    BlockContainer, BlockLevelBox, CollapsibleWithParentStartMargin, layout_block_level_children,
};
use crate::containing_block::{ContainingBlock, ContainingBlockSize};
use crate::context::LayoutContext;
use crate::flow::float::{Clear, SequentialLayoutState};
use crate::fragment_tree::{
    BoxFragment, CollapsedBlockMargins, CollapsedMargin, Fragment, FragmentChildren, FragmentFlags,
};
use crate::geom::{LogicalSides1D, PhysicalPoint, PhysicalRect, PhysicalSize};
use crate::layout_box_base::IndependentFormattingContextLayoutResult;
use crate::positioned::PositioningContext;
use crate::style_ext::ComputedValuesExt;

/// Cuántas columnas hay, cuánto mide cada una y cuánto hay entre el comienzo de dos seguidas.
struct Columns {
    count: usize,
    width: Au,
    stride: Au,
}

impl Columns {
    /// <https://drafts.csswg.org/css-multicol/#pseudo-algorithm>
    fn new(style: &ComputedValues, available: Au) -> Option<Self> {
        let column = style.get_column();
        if !column.is_multicol() || style.writing_mode.is_vertical() {
            return None;
        }
        let gap = match &style.get_position().column_gap {
            GenericLengthPercentageOrNormal::LengthPercentage(gap) => {
                gap.0.to_used_value(available)
            },
            GenericLengthPercentageOrNormal::Normal => {
                Au::from(style.get_font().font_size.computed_size())
            },
        };
        let maximum = match &column.column_count {
            GenericColumnCount::Integer(count) => Some((count.0.max(1) as usize).min(1000)),
            GenericColumnCount::Auto => None,
        };
        let count = match &column.column_width {
            GenericLengthPercentageOrAuto::LengthPercentage(width) => {
                let width = Au::from(width.0).max(Au::from_px(1));
                let fitting = (available + gap).0 / (width + gap).0;
                (fitting.max(1) as usize).min(maximum.unwrap_or(1000))
            },
            GenericLengthPercentageOrAuto::Auto => maximum?,
        };
        let width = ((available - gap * (count as i32 - 1)) / count as i32).max(Au::zero());
        Some(Self {
            count,
            width,
            stride: width + gap,
        })
    }
}

/// Un trozo del contenido que no se puede partir.
struct Piece {
    top: Au,
    bottom: Au,
    /// La columna que le ha tocado.
    column: usize,
    /// Cuánto hay que subirlo para que quede en su sitio dentro de su columna.
    raised: Au,
}

/// El primer y el último trozo de un fragmento.
#[derive(Clone, Copy)]
struct Span {
    first: usize,
    last: usize,
}

/// El fragmento se puede partir entre columnas por sus hijos.
fn is_breakable(fragment: &BoxFragment) -> bool {
    let style = fragment.style();
    let box_ = style.get_box();
    let flags = fragment.base.flags;
    !fragment.children.is_empty() &&
        !flags.intersects(
            FragmentFlags::IS_REPLACED |
                FragmentFlags::IS_WIDGET |
                FragmentFlags::IS_OUTSIDE_LIST_ITEM_MARKER,
        ) &&
        box_.display.inside() == DisplayInside::Flow &&
        box_.display.outside() == DisplayOutside::Block &&
        box_.break_inside == BreakWithin::Auto &&
        !style.establishes_block_formatting_context(flags)
}

/// El sitio de un fragmento antes de haberlo movido. Puede estar ya movido de una vez anterior,
/// porque los bloques que no cambian se aprovechan de una disposición a la siguiente.
fn original_rect(fragment: &Fragment) -> PhysicalRect<Au> {
    fragment.base().map_or_else(Default::default, |base| {
        let moved = base.column_shift();
        let rect = base.rect();
        PhysicalRect::new(
            rect.origin - moved.origin.to_vector(),
            rect.size - moved.size,
        )
    })
}

struct Distribution {
    pieces: Vec<Piece>,
    /// Los trozos de cada fragmento, en el orden en que se recorren.
    spans: Vec<Span>,
}

impl Distribution {
    fn push(&mut self, top: Au, bottom: Au) -> Span {
        // Lo que va al lado de otra cosa (un flotante, la marca de una lista) va con ella.
        if let Some(last) = self.pieces.last_mut() &&
            top + Au::from_px(1) < last.bottom
        {
            last.top = last.top.min(top);
            last.bottom = last.bottom.max(bottom);
        } else {
            self.pieces.push(Piece {
                top,
                bottom,
                column: 0,
                raised: Au::zero(),
            });
        }
        let index = self.pieces.len() - 1;
        Span {
            first: index,
            last: index,
        }
    }

    /// Anota los trozos de un fragmento cuyo contenido va de `top` a `bottom`.
    fn collect(&mut self, fragment: &Fragment, top: Au, bottom: Au) -> Option<Span> {
        let (children, before, after) = match fragment {
            Fragment::AbsoluteOrFixedPositionedPlaceholder(_) | Fragment::LayoutRoot(_) => {
                return None;
            },
            Fragment::Box(fragment) | Fragment::Float(fragment) => {
                let edges = fragment.padding() + fragment.border();
                let can_break =
                    is_breakable(fragment) && bottom > top;
                (
                    can_break.then_some(&fragment.children),
                    edges.top,
                    edges.bottom,
                )
            },
            Fragment::Positioning(fragment) if !fragment.is_line_box() => {
                (Some(&fragment.children), Au::zero(), Au::zero())
            },
            _ => (None, Au::zero(), Au::zero()),
        };
        let slot = self.spans.len();
        self.spans.push(Span { first: 0, last: 0 });
        let mut span: Option<Span> = None;
        for child in children.into_iter().flatten() {
            let rect = original_rect(child);
            let child_top = top + rect.origin.y;
            if let Some(child_span) = self.collect(child, child_top, child_top + rect.size.height) {
                span = Some(Span {
                    first: span.map_or(child_span.first, |span| span.first),
                    last: child_span.last,
                });
            }
        }
        let span = match span {
            Some(span) => {
                // El borde y el relleno van con el primer y el último trozo.
                let first = &mut self.pieces[span.first];
                first.top = first.top.min(top - before);
                let last = &mut self.pieces[span.last];
                last.bottom = last.bottom.max(bottom + after);
                span
            },
            None => self.push(top - before, bottom + after),
        };
        self.spans[slot] = span;
        Some(span)
    }

    /// Reparte los trozos en columnas de este alto. Devuelve cuántas salen y cuánto habría que
    /// crecer, como poco, para que cambiara el reparto.
    fn fill(&mut self, height: Au) -> (usize, Option<Au>) {
        let mut column = 0;
        let mut start = Au::zero();
        let mut is_empty = true;
        let mut needed: Option<Au> = None;
        for piece in &mut self.pieces {
            let excess = piece.bottom - start - height;
            if excess > Au::zero() && !is_empty {
                needed = Some(needed.map_or(excess, |needed| needed.min(excess)));
                column += 1;
                start = piece.top;
            }
            is_empty = false;
            piece.column = column;
            piece.raised = start;
        }
        (column + 1, needed)
    }

    /// El reparto más igualado que cabe en las columnas que hay, o el que permite el alto máximo.
    fn balance(&mut self, total: Au, columns: usize, limit: Option<Au>) -> Au {
        let tallest = self
            .pieces
            .iter()
            .map(|piece| piece.bottom - piece.top)
            .max()
            .unwrap_or_default();
        let mut height = (total / columns as i32).max(tallest);
        for _ in 0..1000 {
            if let Some(limit) = limit &&
                height >= limit
            {
                height = limit;
                self.fill(height);
                break;
            }
            match self.fill(height) {
                (used, Some(needed)) if used > columns => height += needed.max(Au(1)),
                _ => break,
            }
        }
        self.pieces
            .iter()
            .map(|piece| piece.bottom - piece.raised)
            .max()
            .unwrap_or_default()
            .min(limit.unwrap_or(Au(i32::MAX)))
    }
}

/// Lleva cada fragmento a su columna.
struct Mover<'a> {
    distribution: &'a Distribution,
    spans: std::slice::Iter<'a, Span>,
    stride: Au,
    height: Au,
    is_ltr: bool,
}

impl Mover<'_> {
    /// Cuánto se mueve un trozo, hacia el final de la línea y hacia abajo.
    fn offset(&self, piece: usize) -> (Au, Au) {
        let piece = &self.distribution.pieces[piece];
        (self.stride * piece.column as i32, -piece.raised)
    }

    /// Cuánto hay que acortar una caja que sigue en la columna siguiente.
    fn shortened(&self, span: Span, top: Au, bottom: Au) -> Au {
        let first = &self.distribution.pieces[span.first];
        let last = &self.distribution.pieces[span.last];
        if first.column == last.column {
            return Au::zero();
        }
        let end = first.raised + self.height;
        (bottom - end.max(top)).max(Au::zero())
    }

    fn move_children(&mut self, fragment: &Fragment, top: Au, parent: (Au, Au)) {
        let children = match fragment {
            Fragment::Box(fragment) | Fragment::Float(fragment)
                if is_breakable(fragment) =>
            {
                &fragment.children
            },
            Fragment::Positioning(fragment) if !fragment.is_line_box() => &fragment.children,
            _ => return,
        };
        for child in children {
            if matches!(
                child,
                Fragment::AbsoluteOrFixedPositionedPlaceholder(_) | Fragment::LayoutRoot(_)
            ) {
                continue;
            }
            let Some(span) = self.spans.next().copied() else {
                return;
            };
            let original = original_rect(child);
            let child_top = top + original.origin.y;
            let offset = self.offset(span.first);
            let inline = offset.0 - parent.0;
            let shift = PhysicalRect::new(
                PhysicalPoint::new(
                    if self.is_ltr { inline } else { -inline },
                    offset.1 - parent.1,
                ),
                PhysicalSize::new(
                    Au::zero(),
                    -self.shortened(span, child_top, child_top + original.size.height),
                ),
            );
            if let Some(base) = child.base() {
                base.set_column_shift(shift);
                base.set_rect(PhysicalRect::new(
                    original.origin + shift.origin.to_vector(),
                    original.size + shift.size,
                ));
            }
            if original.size.height > Au::zero() || !matches!(child, Fragment::Box(_)) {
                self.move_children(child, child_top, offset);
            }
        }
    }
}

/// Reparte en columnas unos fragmentos ya dispuestos. Devuelve el alto que ocupan.
fn distribute(
    fragments: &mut FragmentChildren,
    total: Au,
    columns: &Columns,
    limit: Option<Au>,
    is_ltr: bool,
) -> Au {
    let FragmentChildren::Logical(fragments) = fragments;
    let mut distribution = Distribution {
        pieces: Vec::new(),
        spans: Vec::new(),
    };
    for fragment in fragments.iter() {
        let top = fragment.logical_rect.start_corner.block;
        let bottom = top + fragment.logical_rect.size.block;
        distribution.collect(&fragment.fragment, top, bottom);
    }
    if distribution.pieces.is_empty() {
        return total;
    }
    let height = distribution.balance(total, columns.count, limit);

    let mut mover = Mover {
        distribution: &distribution,
        spans: distribution.spans.iter(),
        stride: columns.stride,
        height,
        is_ltr,
    };
    for fragment in fragments.iter_mut() {
        if matches!(
            fragment.fragment,
            Fragment::AbsoluteOrFixedPositionedPlaceholder(_) | Fragment::LayoutRoot(_)
        ) {
            continue;
        }
        let Some(span) = mover.spans.next().copied() else {
            break;
        };
        let offset = mover.offset(span.first);
        let rect = &mut fragment.logical_rect;
        let top = rect.start_corner.block;
        let shortened = mover.shortened(span, top, top + rect.size.block);
        let is_solid = rect.size.block <= Au::zero() && matches!(fragment.fragment, Fragment::Box(_));
        rect.start_corner.inline += offset.0;
        rect.start_corner.block += offset.1;
        rect.size.block -= shortened;
        if !is_solid {
            mover.move_children(&fragment.fragment, top, offset);
        }
    }
    // El margen del final cuenta para la última columna.
    let last = distribution.pieces.last().map_or(Au::zero(), |piece| piece.raised);
    height.max(total - last).min(limit.unwrap_or(Au(i32::MAX)))
}

fn spans_all_columns(block: &BlockLevelBox) -> bool {
    matches!(block, BlockLevelBox::Independent(context)
        if context.base.style.get_column().column_span == ColumnSpan::All)
}

/// Dispone en columnas el contenido de un bloque. `None` si el bloque no las pide.
pub(super) fn layout(
    contents: &BlockContainer,
    layout_context: &LayoutContext,
    positioning_context: &mut PositioningContext,
    containing_block: &ContainingBlock,
    style: &ComputedValues,
) -> Option<IndependentFormattingContextLayoutResult> {
    let columns = Columns::new(style, containing_block.inline_size())?;
    let is_ltr = style.writing_mode.is_bidi_ltr();
    let column_block = ContainingBlock {
        size: ContainingBlockSize {
            inline_size: columns.width,
            maybe_quirky_block_size: containing_block.size.maybe_quirky_block_size,
            has_quirky_block_size: containing_block.size.has_quirky_block_size,
        },
        style: containing_block.style,
    };
    let no_margins = LogicalSides1D::new(false, false);
    let close = |result: &mut IndependentFormattingContextLayoutResult,
                 state: SequentialLayoutState| {
        let clearance = state.calculate_clearance(Clear::Both, &CollapsedMargin::zero());
        result.content_block_size += result.collapsible_margins_in_children.end.solve() +
            clearance.unwrap_or_default();
        result.collapsible_margins_in_children = CollapsedBlockMargins::zero();
    };

    let boxes = match contents {
        BlockContainer::BlockLevelBoxes(boxes) => boxes,
        BlockContainer::InlineFormattingContext(context) => {
            let mut state = SequentialLayoutState::new(columns.width);
            let mut result = context.layout(
                layout_context,
                positioning_context,
                &column_block,
                Some(&mut state),
                CollapsibleWithParentStartMargin(false),
                no_margins,
            );
            close(&mut result, state);
            result.content_block_size = distribute(
                &mut result.fragments,
                result.content_block_size,
                &columns,
                containing_block.block_size(),
                is_ltr,
            );
            return Some(result);
        },
    };

    // Los bloques con `column-span: all` cortan el contenido en tramos.
    let mut whole: Option<IndependentFormattingContextLayoutResult> = None;
    let mut start = 0;
    while start < boxes.len() || whole.is_none() {
        let spans_all = boxes
            .get(start)
            .is_some_and(|block| spans_all_columns(&block.borrow()));
        let end = if spans_all {
            start + 1
        } else {
            boxes[start..]
                .iter()
                .position(|block| spans_all_columns(&block.borrow()))
                .map_or(boxes.len(), |length| start + length)
        };
        let block = if spans_all {
            containing_block
        } else {
            &column_block
        };
        let mut state = SequentialLayoutState::new(block.inline_size());
        let mut result = layout_block_level_children(
            layout_context,
            positioning_context,
            &boxes[start..end],
            block,
            Some(&mut state),
            CollapsibleWithParentStartMargin(false),
            no_margins,
        );
        close(&mut result, state);
        let used = whole
            .as_ref()
            .map_or(Au::zero(), |whole| whole.content_block_size);
        if !spans_all {
            let limit = containing_block
                .block_size()
                .filter(|_| start == 0 && end == boxes.len());
            result.content_block_size = distribute(
                &mut result.fragments,
                result.content_block_size,
                &columns,
                limit,
                is_ltr,
            );
        }
        match &mut whole {
            None => whole = Some(result),
            Some(whole) => {
                let FragmentChildren::Logical(fragments) = &mut result.fragments;
                for fragment in fragments {
                    fragment.logical_rect.start_corner.block += used;
                }
                whole.fragments.append(result.fragments);
                whole.content_block_size += result.content_block_size;
                whole.depends_on_block_constraints |= result.depends_on_block_constraints;
                whole.baselines.first = whole
                    .baselines
                    .first
                    .or(result.baselines.first.map(|baseline| baseline + used));
                whole.baselines.last = result
                    .baselines
                    .last
                    .map(|baseline| baseline + used)
                    .or(whole.baselines.last);
            },
        }
        if end >= boxes.len() {
            break;
        }
        start = end;
    }
    whole
}
