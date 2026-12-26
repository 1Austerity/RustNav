/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: el texto por el que se mueve el cursor, tal como se ve: sin los espacios
//! que no se pintan, con un salto entre bloques y con un hueco por cada imagen o control. Sabe a qué
//! sitio del documento corresponde cada posición, así que mover el cursor es moverse por un texto.

use app_units::Au;
use embedder_traits::EditingDirection;
use euclid::{Point2D, Rect, Size2D};
use js::context::JSContext;
use layout_api::QueryMsg;
use script_bindings::inheritance::Castable;
use script_bindings::root::DomRoot;
use servo_base::{Rope, RopeMovement};
use servo_base::text::{RangeAny, Utf8CodeUnits, Utf16CodeUnits, Utf32CodeUnits};
use style::computed_values::white_space_collapse::T as WhiteSpaceCollapse;
use style::values::specified::box_::DisplayOutside;
use style_traits::CSSPixel;

use crate::dom::bindings::codegen::Bindings::HTMLElementBinding::HTMLElementMethods;
use crate::dom::bindings::codegen::Bindings::NodeBinding::NodeMethods;
use crate::dom::characterdata::CharacterData;
use crate::dom::element::Element;
use crate::dom::html::htmlelement::HTMLElement;
use crate::dom::node::{Node, NodeTraits};
use crate::dom::selection_range::RootedSelectionBoundary;
use crate::dom::svg::svgsvgelement::SVGSVGElement;
use crate::dom::text::Text;
use crate::dom::types::{
    HTMLAudioElement, HTMLBRElement, HTMLButtonElement, HTMLCanvasElement, HTMLEmbedElement,
    HTMLHRElement, HTMLIFrameElement, HTMLImageElement, HTMLInputElement, HTMLMeterElement,
    HTMLObjectElement, HTMLProgressElement, HTMLSelectElement, HTMLTextAreaElement,
    HTMLVideoElement,
};

/// Hasta dónde se baja en el árbol: más que cualquier página normal, y sin agotar la pila.
const DEEPEST_NODE: usize = 400;

/// Hasta dónde llega un movimiento.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CaretMotion {
    Character,
    Word,
    /// Como lo hacen las teclas: en Windows, hacia delante se llega al principio de la palabra
    /// siguiente, no al final de esta.
    WordByKeyboard,
    Sentence,
    Line,
    Page,
    Paragraph,
    LineBoundary,
    SentenceBoundary,
    ParagraphBoundary,
    DocumentBoundary,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum UnitKind {
    Text,
    /// Una imagen, un control o una isla que no se puede editar: el cursor la salta entera.
    Atomic,
    /// Un `<br>` o un salto de línea escrito en el texto.
    Break,
    /// El paso de un bloque a otro. No está en ningún sitio del documento.
    Boundary,
}

#[derive(Clone, Copy, Debug)]
struct Unit {
    character: char,
    kind: UnitKind,
    /// Posición en [`CaretText::containers`].
    container: usize,
    start: u32,
    end: u32,
    /// `start` contado en caracteres, que es como lo pide la maquetación.
    start_utf32: Utf32CodeUnits,
}

/// A la espera de saber si detrás del punto buscado hay algo en la misma línea.
#[derive(Clone, Copy)]
struct FoundIndex {
    index: usize,
    waits_for_boundary: bool,
}

pub(crate) struct CaretText {
    containers: Vec<DomRoot<Node>>,
    units: Vec<Unit>,
    /// El sitio de la última línea, si está vacía.
    empty_last_line: Option<RootedSelectionBoundary>,
    pending_boundary: bool,
    target: RootedSelectionBoundary,
    found: Option<FoundIndex>,
    editable: bool,
    /// En un campo de texto, un salto al final deja debajo una línea vacía. En una página, no.
    is_text_control: bool,
}

impl CaretText {
    /// Lee lo que hay dentro de `scope` y busca en qué posición cae `target`.
    pub(crate) fn new(
        cx: &mut JSContext,
        scope: &Node,
        target: RootedSelectionBoundary,
    ) -> Option<(Self, usize)> {
        Self::read(cx, scope, target, false)
    }

    /// Lo mismo, con el texto que muestra un campo.
    pub(crate) fn of_text_control(
        cx: &mut JSContext,
        value: &Node,
        offset: Utf16CodeUnits,
    ) -> Option<(Self, usize)> {
        let scope = value.GetParentNode()?;
        let target =
            RootedSelectionBoundary::new_with_utf16_offset(DomRoot::from_ref(value), offset.0);
        Self::read(cx, &scope, target, true)
    }

    fn read(
        cx: &mut JSContext,
        scope: &Node,
        target: RootedSelectionBoundary,
        is_text_control: bool,
    ) -> Option<(Self, usize)> {
        let mut text = Self {
            containers: Vec::new(),
            units: Vec::new(),
            empty_last_line: None,
            pending_boundary: false,
            target,
            found: None,
            editable: scope.is_editing_host(),
            is_text_control,
        };
        let collapsible = scope
            .downcast::<Element>()
            .is_none_or(|element| collapses_white_space(cx, element));
        // Aquí se maqueta por última vez: a partir de ahora solo se lee.
        scope.owner_window().layout_reflow(cx, QueryMsg::BoxAreas);
        text.visit_children(scope, collapsible, 0);
        text.finish();
        let index = text.found?.index.min(text.units.len());
        Some((text, index))
    }

    pub(crate) fn len(&self) -> usize {
        self.units.len()
    }

    fn visit_children(&mut self, node: &Node, collapsible: bool, depth: usize) {
        let is_target = *self.target.container == *node;
        let mut count = 0;
        for child in node.children() {
            if is_target && count == self.target.offset {
                self.note_target();
            }
            if depth < DEEPEST_NODE {
                self.visit(node, count, &child, collapsible, depth + 1);
            }
            count += 1;
        }
        if is_target {
            self.note_target();
        }
    }

    fn visit(
        &mut self,
        parent: &Node,
        index: u32,
        node: &Node,
        collapsible: bool,
        depth: usize,
    ) {
        if let Some(text) = node.downcast::<Text>() {
            self.push_text(text, collapsible);
            return;
        }
        let Some(element) = node.downcast::<Element>() else {
            return;
        };
        let Some(style) = element.style_without_reflow() else {
            return;
        };
        let display = style.get_box().display;
        if display.is_none() {
            return;
        }
        if element.is::<HTMLBRElement>() {
            self.push_in_parent(parent, index, '\n', UnitKind::Break);
            return;
        }

        let is_block = !display.is_contents() && display.outside() != DisplayOutside::Inline;
        if is_block {
            self.end_block();
        }
        if self.is_atomic(element) {
            self.push_in_parent(parent, index, '\u{FFFC}', UnitKind::Atomic);
            // El cursor puede estar dentro, por ejemplo si se ha elegido un trozo de una isla.
            if self.found.is_none() && node.is_inclusive_ancestor_of(&self.target.container) {
                self.note_target();
            }
        } else {
            let collapsible = style.get_inherited_text().white_space_collapse !=
                WhiteSpaceCollapse::Preserve &&
                style.get_inherited_text().white_space_collapse != WhiteSpaceCollapse::BreakSpaces;
            self.visit_children(node, collapsible, depth);
        }
        if is_block {
            self.end_block();
        }
    }

    fn is_atomic(&self, element: &Element) -> bool {
        element.is::<HTMLImageElement>() ||
            element.is::<HTMLInputElement>() ||
            element.is::<HTMLTextAreaElement>() ||
            element.is::<HTMLSelectElement>() ||
            element.is::<HTMLButtonElement>() ||
            element.is::<HTMLVideoElement>() ||
            element.is::<HTMLAudioElement>() ||
            element.is::<HTMLCanvasElement>() ||
            element.is::<HTMLIFrameElement>() ||
            element.is::<HTMLEmbedElement>() ||
            element.is::<HTMLObjectElement>() ||
            element.is::<HTMLMeterElement>() ||
            element.is::<HTMLProgressElement>() ||
            element.is::<HTMLHRElement>() ||
            element.is::<SVGSVGElement>() ||
            (self.editable &&
                element
                    .downcast::<HTMLElement>()
                    .is_some_and(|element| element.ContentEditable().str() == "false"))
    }

    fn note_target(&mut self) {
        if self.found.is_none() {
            self.found = Some(FoundIndex {
                index: self.units.len(),
                waits_for_boundary: self.pending_boundary,
            });
        }
    }

    fn at_line_start(&self) -> bool {
        self.pending_boundary ||
            self.units
                .last()
                .is_none_or(|unit| matches!(unit.kind, UnitKind::Break | UnitKind::Boundary))
    }

    fn push(&mut self, unit: Unit) {
        if std::mem::take(&mut self.pending_boundary) {
            let index = self.units.len();
            self.units.push(Unit {
                character: '\n',
                kind: UnitKind::Boundary,
                container: usize::MAX,
                start: 0,
                end: 0,
                start_utf32: Utf32CodeUnits(0),
            });
            if let Some(found) = &mut self.found &&
                found.waits_for_boundary
            {
                found.index = index + 1;
                found.waits_for_boundary = false;
            }
        }
        self.units.push(unit);
    }

    fn container_index(&mut self, node: &Node) -> usize {
        if self.containers.last().is_none_or(|last| **last != *node) {
            self.containers.push(DomRoot::from_ref(node));
        }
        self.containers.len() - 1
    }

    fn push_in_parent(&mut self, parent: &Node, index: u32, character: char, kind: UnitKind) {
        let container = self.container_index(parent);
        self.push(Unit {
            character,
            kind,
            container,
            start: index,
            end: index + 1,
            start_utf32: Utf32CodeUnits(index),
        });
    }

    fn push_text(&mut self, text: &Text, collapsible: bool) {
        let node = text.upcast::<Node>();
        let target_offset = (*self.target.container == *node).then_some(self.target.offset);
        let character_data = text.upcast::<CharacterData>();
        let Some(rendered) = character_data.rendered_characters() else {
            if target_offset.is_some() {
                self.note_target();
            }
            return;
        };

        let container = self.container_index(node);
        let data = character_data.data();
        let mut data_characters = data.chars();
        let (mut utf32, mut utf16) = (0, 0);
        // Las posiciones llegan en orden, así que basta con recorrer el texto una vez.
        let mut to_utf16 = |offset: Utf32CodeUnits| {
            while utf32 < offset.0 &&
                let Some(character) = data_characters.next()
            {
                utf32 += 1;
                utf16 += character.len_utf16() as u32;
            }
            utf16
        };
        for (character, start_utf32, end_utf32) in rendered {
            let start = to_utf16(start_utf32);
            let end = to_utf16(end_utf32);
            let is_space_at_line_start =
                collapsible && character == ' ' && self.at_line_start();
            // Una letra que se pinta como dos solo cuenta una vez.
            if start == end || is_space_at_line_start {
                continue;
            }
            let is_break = character == '\n';
            let units_before = self.units.len() + usize::from(self.pending_boundary);
            self.push(Unit {
                character,
                kind: if is_break {
                    UnitKind::Break
                } else {
                    UnitKind::Text
                },
                container,
                start,
                end,
                start_utf32,
            });
            if self.found.is_none() && target_offset.is_some_and(|target| target <= start) {
                self.found = Some(FoundIndex {
                    index: units_before,
                    waits_for_boundary: false,
                });
            }
        }
        if target_offset.is_some() {
            self.note_target();
        }
    }

    fn remove_trailing_space(&mut self) {
        // Un espacio normal al final de una línea no se pinta. Los que sí, son de otro tipo o están
        // en un texto que los conserva, donde quitarlo solo ahorra una pulsación.
        if self
            .units
            .last()
            .is_some_and(|unit| unit.kind == UnitKind::Text && unit.character == ' ') &&
            self.last_text_collapses_spaces()
        {
            self.units.pop();
            if let Some(found) = &mut self.found &&
                !found.waits_for_boundary
            {
                found.index = found.index.min(self.units.len());
            }
        }
    }

    fn last_text_collapses_spaces(&self) -> bool {
        self.units.last().is_some_and(|unit| {
            self.containers[unit.container]
                .GetParentElement()
                .and_then(|parent| parent.style_without_reflow())
                .is_none_or(|style| {
                    !matches!(
                        style.get_inherited_text().white_space_collapse,
                        WhiteSpaceCollapse::Preserve | WhiteSpaceCollapse::BreakSpaces
                    )
                })
        })
    }

    fn end_block(&mut self) {
        if self.units.is_empty() || self.pending_boundary {
            return;
        }
        self.remove_trailing_space();
        let length = self.units.len();
        // El último `<br>` de un bloque ya hace de salto: solo está para que la línea exista.
        if self
            .units
            .last()
            .is_some_and(|unit| unit.kind == UnitKind::Break)
        {
            if let Some(found) = &mut self.found &&
                found.index == length
            {
                found.index = length - 1;
            }
            return;
        }
        self.pending_boundary = !self.units.is_empty();
    }

    fn finish(&mut self) {
        self.pending_boundary = false;
        if self.is_text_control {
            return;
        }
        self.remove_trailing_space();
        let Some(last) = self.units.last().copied() else {
            return;
        };
        if last.kind != UnitKind::Break {
            return;
        }
        self.units.pop();
        if self.at_line_start() {
            self.empty_last_line = Some(RootedSelectionBoundary::new_with_utf16_offset(
                self.containers[last.container].clone(),
                last.start,
            ));
        }
    }

    /// El sitio del documento que corresponde a una posición. Entre dos textos gana el de antes,
    /// para que lo que se escriba siga con el estilo de la letra anterior.
    pub(crate) fn dom_position(&self, index: usize) -> Option<RootedSelectionBoundary> {
        let previous = index.checked_sub(1).and_then(|index| self.units.get(index));
        let next = self.units.get(index);
        let is = |unit: Option<&Unit>, kind| unit.is_some_and(|unit| unit.kind == kind);
        let before = |unit: &Unit| (unit.container, unit.start);
        let after = |unit: &Unit| (unit.container, unit.end);
        let (container, offset) = if is(previous, UnitKind::Text) {
            after(previous?)
        } else if is(next, UnitKind::Text) {
            before(next?)
        } else if is(previous, UnitKind::Atomic) {
            after(previous?)
        } else if is(next, UnitKind::Atomic) || is(next, UnitKind::Break) {
            before(next?)
        } else if let Some(empty_last_line) = &self.empty_last_line {
            return Some(empty_last_line.clone());
        } else if is(previous, UnitKind::Break) {
            after(previous?)
        } else {
            return None;
        };
        Some(RootedSelectionBoundary::new_with_utf16_offset(
            self.containers[container].clone(),
            offset,
        ))
    }

    /// Los dos extremos de un trozo. Al contrario que [`Self::dom_position`], se pegan a lo que hay
    /// dentro, para que borrar una imagen no se lleve el texto de al lado.
    pub(crate) fn dom_positions_around(
        &self,
        start: usize,
        end: usize,
    ) -> Option<(RootedSelectionBoundary, RootedSelectionBoundary)> {
        let is_inside = |unit: &&Unit| matches!(unit.kind, UnitKind::Text | UnitKind::Atomic);
        let first = (start < end)
            .then(|| self.units.get(start))
            .flatten()
            .filter(is_inside);
        let last = (start < end)
            .then(|| self.units.get(end - 1))
            .flatten()
            .filter(is_inside);
        let position = |container: usize, offset| {
            RootedSelectionBoundary::new_with_utf16_offset(
                self.containers[container].clone(),
                offset,
            )
        };
        Some((
            match first {
                Some(unit) => position(unit.container, unit.start),
                None => self.dom_position(start)?,
            },
            match last {
                Some(unit) => position(unit.container, unit.end),
                None => self.dom_position(end)?,
            },
        ))
    }

    pub(crate) fn is_within_line(&self, start: usize, end: usize) -> bool {
        self.units[start..end]
            .iter()
            .all(|unit| matches!(unit.kind, UnitKind::Text | UnitKind::Atomic))
    }

    /// Si la orden normal de borrar, que quita una unidad UTF-16, dejaría algo a medias.
    pub(crate) fn needs_selection_to_delete(&self, start: usize, end: usize) -> bool {
        end - start > 1 ||
            self.units[start..end]
                .iter()
                .any(|unit| unit.kind == UnitKind::Atomic || unit.end - unit.start > 1)
    }

    fn move_in_rope(&self, index: usize, movement: RopeMovement, amount: isize) -> usize {
        let text: String = self.units.iter().map(|unit| unit.character).collect();
        let bytes_before: usize = self.units[..index]
            .iter()
            .map(|unit| unit.character.len_utf8())
            .sum();
        let rope = Rope::new(text);
        let origin = rope.utf8_offset_to_rope_index(Utf8CodeUnits(bytes_before as u32));
        let target: usize = rope
            .index_to_utf8_offset(rope.move_by(origin, movement, amount))
            .into();
        let mut bytes = 0;
        self.units
            .iter()
            .position(|unit| {
                let reached = bytes >= target;
                bytes += unit.character.len_utf8();
                reached
            })
            .unwrap_or(self.units.len())
    }

    fn next_word_start(&self, index: usize) -> usize {
        let skip_spaces = |position: usize| {
            let spaces = self.units[position..]
                .iter()
                .take_while(|unit| unit.kind == UnitKind::Text && unit.character.is_whitespace())
                .count();
            position + spaces
        };
        match self.units.get(index) {
            Some(unit) if matches!(unit.kind, UnitKind::Break | UnitKind::Boundary) => index + 1,
            Some(unit) if unit.character.is_whitespace() => skip_spaces(index),
            _ => skip_spaces(self.move_in_rope(index, RopeMovement::Word, 1)),
        }
    }

    /// Las posiciones en que empieza y acaba la línea que contiene `index`, sin contar los saltos
    /// que hace la página para que el texto quepa.
    fn hard_line(&self, index: usize) -> (usize, usize) {
        let is_end = |unit: &Unit| matches!(unit.kind, UnitKind::Break | UnitKind::Boundary);
        let start = self.units[..index]
            .iter()
            .rposition(is_end)
            .map_or(0, |position| position + 1);
        let end = self.units[index..]
            .iter()
            .position(is_end)
            .map_or(self.units.len(), |position| index + position);
        (start, end)
    }

    fn sentence_boundary(&self, index: usize, direction: EditingDirection) -> usize {
        let (start, end) = self.hard_line(index);
        let ends_sentence =
            |character: char| matches!(character, '.' | '!' | '?' | '…' | '。' | '！' | '？');
        // Una frase empieza en la primera letra detrás de un punto y de sus espacios.
        let starts_sentence = |position: usize| {
            if position == start {
                return true;
            }
            !self.units[position].character.is_whitespace() &&
                self.units[start..position]
                    .iter()
                    .rev()
                    .skip_while(|unit| unit.character.is_whitespace())
                    .next()
                    .is_some_and(|unit| ends_sentence(unit.character)) &&
                self.units[position - 1].character.is_whitespace()
        };
        match direction {
            EditingDirection::Forward => (index + 1..end)
                .find(|position| starts_sentence(*position))
                .unwrap_or(end),
            EditingDirection::Backward => (start..index)
                .rev()
                .find(|position| starts_sentence(*position))
                .unwrap_or(start),
        }
    }

    /// A dónde lleva un movimiento desde `index`. `column` es la altura de la línea a la que quiere
    /// volver el cursor al subir o bajar varias líneas de distinto largo.
    pub(crate) fn move_from(
        &self,
        cx: &mut JSContext,
        index: usize,
        motion: CaretMotion,
        direction: EditingDirection,
        column: &mut Option<Au>,
        page_height: Au,
    ) -> usize {
        let forward = direction == EditingDirection::Forward;
        let amount = if forward { 1 } else { -1 };
        match motion {
            CaretMotion::Character => self.move_in_rope(index, RopeMovement::Grapheme, amount),
            CaretMotion::WordByKeyboard if forward && cfg!(windows) => {
                self.next_word_start(index)
            },
            CaretMotion::Word | CaretMotion::WordByKeyboard => {
                self.move_in_rope(index, RopeMovement::Word, amount)
            },
            CaretMotion::Sentence | CaretMotion::SentenceBoundary => {
                let target = self.sentence_boundary(index, direction);
                if target == index && motion == CaretMotion::Sentence {
                    self.move_in_rope(index, RopeMovement::Grapheme, amount)
                } else {
                    target
                }
            },
            CaretMotion::Paragraph => {
                let (start, end) = self.hard_line(index);
                if forward {
                    (end + 1).min(self.len())
                } else if start < index {
                    start
                } else {
                    self.hard_line(start.saturating_sub(1)).0
                }
            },
            CaretMotion::ParagraphBoundary => {
                let (start, end) = self.hard_line(index);
                if forward { end } else { start }
            },
            CaretMotion::DocumentBoundary => {
                if forward {
                    self.len()
                } else {
                    0
                }
            },
            CaretMotion::LineBoundary => {
                let (start, end) = self.visual_line(cx, index);
                if forward { end } else { start }
            },
            CaretMotion::Line => self
                .next_visual_line(cx, index, direction, column)
                .unwrap_or(if forward { self.len() } else { 0 }),
            CaretMotion::Page => {
                let Some(origin) = self.caret_rect(cx, index) else {
                    return index;
                };
                let mut current = index;
                loop {
                    let Some(next) = self.next_visual_line(cx, current, direction, column) else {
                        return if forward { self.len() } else { 0 };
                    };
                    let distance = self.caret_rect(cx, next).map_or(page_height, |rect| {
                        (rect.origin.y - origin.origin.y).abs()
                    });
                    if distance >= page_height && current != index {
                        return current;
                    }
                    if distance >= page_height {
                        return next;
                    }
                    current = next;
                }
            },
        }
    }

    /// Dónde se pinta el cursor en una posición. No tiene ancho.
    pub(crate) fn caret_rect(
        &self,
        cx: &mut JSContext,
        index: usize,
    ) -> Option<Rect<Au, CSSPixel>> {
        let (start, end) = self.hard_line(index);
        if index < end &&
            let Some(rect) = self.unit_rect(cx, index)
        {
            return Some(left_edge(rect));
        }
        // Al final de la línea, y detrás de un espacio que no se pinta, vale lo último que se ve.
        for previous in (start..index).rev().take(4) {
            if let Some(rect) = self.unit_rect(cx, previous) {
                return Some(right_edge(rect));
            }
        }
        self.dom_position(index)
            .and_then(|position| caret_rect_of_position(cx, &position))
    }

    fn unit_rect(&self, cx: &mut JSContext, index: usize) -> Option<Rect<Au, CSSPixel>> {
        let unit = &self.units[index];
        match unit.kind {
            UnitKind::Text => {
                let node = &self.containers[unit.container];
                let range = RangeAny::new(
                    Some(unit.start_utf32),
                    Some(unit.start_utf32 + Utf32CodeUnits(1)),
                );
                node.owner_window()
                    .text_areas_query(cx, node, range)
                    .into_iter()
                    .next()
            },
            UnitKind::Atomic => self.containers[unit.container]
                .children()
                .nth(unit.start as usize)?
                .border_boxes(cx)
                .into_iter()
                .next(),
            UnitKind::Break | UnitKind::Boundary => None,
        }
    }

    /// Las posiciones en que empieza y acaba la línea que se ve.
    fn visual_line(&self, cx: &mut JSContext, index: usize) -> (usize, usize) {
        let (hard_start, hard_end) = self.hard_line(index);
        let Some(rect) = self.caret_rect(cx, index) else {
            return (hard_start, hard_end);
        };

        // Las líneas van de arriba abajo, así que se puede buscar partiendo por la mitad.
        let (mut low, mut high) = (hard_start, index);
        while low < high {
            let middle = low + (high - low) / 2;
            if self
                .caret_rect(cx, middle)
                .is_some_and(|other| is_below(&rect, &other))
            {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let start = low;

        let (mut low, mut high) = (index, hard_end);
        while low < high {
            let middle = high - (high - low) / 2;
            if self
                .caret_rect(cx, middle)
                .is_some_and(|other| is_below(&other, &rect))
            {
                high = middle - 1;
            } else {
                low = middle;
            }
        }
        (start, low)
    }

    /// La posición de la línea de encima o de debajo que queda más cerca de la misma columna.
    fn next_visual_line(
        &self,
        cx: &mut JSContext,
        index: usize,
        direction: EditingDirection,
        column: &mut Option<Au>,
    ) -> Option<usize> {
        let origin = self.caret_rect(cx, index)?;
        let goal = *column.get_or_insert(origin.origin.x);
        let forward = direction == EditingDirection::Forward;

        let mut line = self.visual_line(cx, index);
        let mut best: Option<(Rect<Au, CSSPixel>, usize, Au)> = None;
        loop {
            line = if forward {
                if line.1 >= self.len() {
                    break;
                }
                self.visual_line(cx, line.1 + 1)
            } else {
                if line.0 == 0 {
                    break;
                }
                self.visual_line(cx, line.0 - 1)
            };
            let Some(rect) = self.caret_rect(cx, line.0) else {
                continue;
            };
            match &best {
                // En una tabla, la línea siguiente puede estar al lado y no debajo.
                None => {
                    let advances = if forward {
                        is_below(&rect, &origin)
                    } else {
                        is_below(&origin, &rect)
                    };
                    if !advances {
                        continue;
                    }
                },
                // Y entre las celdas de una fila se elige la que cae en la misma columna.
                Some((first, ..)) => {
                    if is_below(&rect, first) || is_below(first, &rect) {
                        break;
                    }
                },
            }
            let (position, distance) = self.closest_in_line(cx, line, goal);
            if best
                .as_ref()
                .is_none_or(|(_, _, previous)| distance < *previous)
            {
                let first = best.map_or(rect, |(first, ..)| first);
                best = Some((first, position, distance));
            }
            if distance == Au(0) {
                break;
            }
        }
        best.map(|(_, position, _)| position)
    }

    fn closest_in_line(
        &self,
        cx: &mut JSContext,
        (start, end): (usize, usize),
        goal: Au,
    ) -> (usize, Au) {
        let mut best = (start, Au::from_px(i32::MAX / 120));
        for index in start..=end {
            // No se puede quedar en medio de una letra hecha de varias, como un emoji.
            if index > start && index < end && is_joined_to_previous(self.units[index].character) {
                continue;
            }
            if let Some(rect) = self.caret_rect(cx, index) {
                let distance = (rect.origin.x - goal).abs();
                if distance < best.1 {
                    best = (index, distance);
                }
            }
        }
        best
    }
}

/// Marcas que se pintan junto a la letra anterior.
fn is_joined_to_previous(character: char) -> bool {
    matches!(
        character,
        '\u{0300}'..='\u{036F}' |
            '\u{200D}' |
            '\u{20D0}'..='\u{20FF}' |
            '\u{FE00}'..='\u{FE0F}' |
            '\u{1F3FB}'..='\u{1F3FF}'
    )
}

fn collapses_white_space(cx: &mut JSContext, element: &Element) -> bool {
    element.style(cx).is_none_or(|style| {
        !matches!(
            style.get_inherited_text().white_space_collapse,
            WhiteSpaceCollapse::Preserve | WhiteSpaceCollapse::BreakSpaces
        )
    })
}

fn is_below(rect: &Rect<Au, CSSPixel>, other: &Rect<Au, CSSPixel>) -> bool {
    let middle = rect.origin.y + rect.size.height / 2;
    middle >= other.max_y() && rect.origin.y > other.origin.y
}

fn left_edge(rect: Rect<Au, CSSPixel>) -> Rect<Au, CSSPixel> {
    Rect::new(rect.origin, Size2D::new(Au(0), rect.size.height))
}

fn right_edge(rect: Rect<Au, CSSPixel>) -> Rect<Au, CSSPixel> {
    Rect::new(
        Point2D::new(rect.max_x(), rect.origin.y),
        Size2D::new(Au(0), rect.size.height),
    )
}

/// Dónde se pinta el cursor en un sitio del documento.
pub(crate) fn caret_rect_of_position(
    cx: &mut JSContext,
    position: &RootedSelectionBoundary,
) -> Option<Rect<Au, CSSPixel>> {
    let node = &position.container;
    if node.is::<Text>() {
        let offset = Utf32CodeUnits(position.utf32_offset().0);
        return node
            .owner_window()
            .text_areas_query(cx, node, RangeAny::new(Some(offset), Some(offset)))
            .into_iter()
            .next_back()
            .map(left_edge);
    }
    let neighbour = node
        .children()
        .nth(position.offset as usize)
        .and_then(|child| child.border_boxes(cx).into_iter().next());
    let rect = neighbour.or_else(|| node.border_boxes(cx).into_iter().next())?;
    Some(left_edge(rect))
}
