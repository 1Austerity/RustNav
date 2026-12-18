/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: contadores de CSS, numeración de listas y comillas anidadas.
//!
//! El valor de un contador depende de todo lo que hay antes en el documento, pero las cajas se
//! construyen por trozos y en paralelo. Por eso los valores se calculan aparte, en un recorrido en
//! orden justo después de los estilos, y se guardan solo los que hacen falta. Si alguno cambia en
//! una parte del documento que no iba a rehacerse, se marca para que también se rehaga.
//!
//! <https://drafts.csswg.org/css-lists-3/#auto-numbering>

use layout_api::{LayoutElement, LayoutNode, PseudoElementChain};
use rustc_hash::FxHashMap;
use script::layout_dom::{ServoLayoutElement, ServoLayoutNode};
use smallvec::{SmallVec, smallvec};
use style::dom::{OpaqueNode, TElement};
use style::properties::ComputedValues;
use style::selector_parser::{PseudoElement, RestyleDamage};
use style::values::generics::counters::{Content, ContentItem};
use stylo_atoms::Atom;
use web_atoms::{local_name, ns};

use crate::context::LayoutContext;
use crate::dom::NodeExt;
use crate::dom_traversal::NodeAndStyleInfo;

type Key = (OpaqueNode, PseudoElementChain);

/// Los valores que ve un pseudoelemento: los de cada contador, de fuera adentro, y cuántas
/// comillas quedan abiertas antes de él.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CounterSnapshot {
    counters: SmallVec<[(Atom, SmallVec<[i32; 2]>); 1]>,
    pub quote_depth: usize,
}

impl CounterSnapshot {
    /// Todos los valores del contador, de fuera adentro. Uno que no existe vale 0.
    pub(crate) fn values(&self, name: &Atom) -> SmallVec<[i32; 2]> {
        self.counters
            .iter()
            .find(|(candidate, _)| candidate == name)
            .map_or_else(|| smallvec![0], |(_, values)| values.clone())
    }

    pub(crate) fn value(&self, name: &Atom) -> i32 {
        self.values(name).last().copied().unwrap_or(0)
    }
}

#[derive(Default)]
pub(crate) struct CounterMap(FxHashMap<Key, CounterSnapshot>);

impl CounterMap {
    pub(crate) fn get(&self, info: &NodeAndStyleInfo<'_>) -> CounterSnapshot {
        self.0
            .get(&(info.node.opaque(), info.pseudo_element_chain()))
            .cloned()
            .unwrap_or_default()
    }
}

/// Si el resultado de un estilo depende de los contadores o de las comillas.
pub(crate) fn style_uses_counters(style: &ComputedValues) -> bool {
    let counters = style.get_counters();
    if !counters.counter_increment.is_empty() || !counters.counter_reset.is_empty() {
        return true;
    }
    if style.get_box().display.is_list_item() && numbers_its_marker(style) {
        return true;
    }
    content_uses_counters(style)
}

fn numbers_its_marker(style: &ComputedValues) -> bool {
    use style::counter_style::CounterStyle;
    let list_style_type = &style.get_list().list_style_type.0;
    !list_style_type.is_bullet() &&
        matches!(
            list_style_type,
            CounterStyle::Name(_) | CounterStyle::Symbols { .. }
        )
}

fn content_uses_counters(style: &ComputedValues) -> bool {
    let Content::Items(items) = &style.get_counters().content else {
        return false;
    };
    items
        .items
        .iter()
        .any(|item| !matches!(item, ContentItem::String(_) | ContentItem::Image(_)))
}

struct Instance {
    /// La profundidad del elemento que lo creó: deja de existir al salir de su padre.
    level: u32,
    value: i32,
    /// Para `<ol reversed>`: cada elemento de la lista resta en vez de sumar.
    reversed: bool,
}

struct Walker<'a> {
    context: &'a LayoutContext<'a>,
    previous: &'a CounterMap,
    map: CounterMap,
    stacks: FxHashMap<Atom, SmallVec<[Instance; 2]>>,
    created: Vec<(u32, Atom)>,
    list_item: Atom,
    quote_depth: usize,
    changed: bool,
}

/// Calcula los valores de todo el documento y marca los elementos que hay que rehacer porque han
/// cambiado. Devuelve los valores y si ha marcado alguno.
pub(crate) fn resolve(
    context: &LayoutContext<'_>,
    root: ServoLayoutNode<'_>,
    previous: &CounterMap,
) -> (CounterMap, bool) {
    let mut walker = Walker {
        context,
        previous,
        map: CounterMap::default(),
        stacks: FxHashMap::default(),
        created: Vec::new(),
        list_item: Atom::from("list-item"),
        quote_depth: 0,
        changed: false,
    };
    walker.visit(root, 0);
    (walker.map, walker.changed)
}

/// <https://html.spec.whatwg.org/multipage/#rules-for-parsing-integers>
fn parse_integer(value: &str) -> Option<i32> {
    let value = value.trim_start();
    let digits_start = usize::from(value.starts_with(['-', '+']));
    let digits = value[digits_start..]
        .find(|character: char| !character.is_ascii_digit())
        .map_or(value.len(), |end| end + digits_start);
    value[..digits].parse().ok()
}

impl Walker<'_> {
    fn visit(&mut self, node: ServoLayoutNode<'_>, level: u32) {
        let Some(element) = node.as_element() else {
            return;
        };
        if element.style_data().is_none() {
            return;
        }
        let Some(style) = element.element_data().styles.get_primary().cloned() else {
            return;
        };
        let display = style.get_box().display;
        if display.is_none() || node.as_svg().is_some() {
            return;
        }

        let is_list_item = display.is_list_item();
        self.reset_for_list(element, &style, level);
        self.apply_style(&style, is_list_item, level);
        if *element.local_name() == local_name!("li") &&
            let Some(value) = element
                .attribute_as_str(&ns!(), &local_name!("value"))
                .and_then(parse_integer)
        {
            let name = self.list_item.clone();
            self.set(&name, value, level);
        }

        if is_list_item {
            let matters = numbers_its_marker(&style) || self.stacks.len() > 1;
            let counters = self
                .stacks
                .iter()
                .filter(|(_, stack)| !stack.is_empty())
                .map(|(name, stack)| (name.clone(), stack.iter().map(|it| it.value).collect()))
                .collect::<SmallVec<[(Atom, SmallVec<[i32; 2]>); 1]>>();
            let mut counters = counters;
            counters.sort_by(|one, other| one.0.cmp(&other.0));
            self.record(
                element,
                PseudoElement::Marker,
                CounterSnapshot {
                    counters,
                    quote_depth: self.quote_depth,
                },
                matters,
            );
        }

        self.visit_pseudo_element(element, PseudoElement::Before, level + 1);
        for child in node.flat_tree_children() {
            self.visit(child, level + 1);
        }
        self.visit_pseudo_element(element, PseudoElement::After, level + 1);
        self.leave(level);
    }

    fn visit_pseudo_element(
        &mut self,
        element: ServoLayoutElement<'_>,
        pseudo_element: PseudoElement,
        level: u32,
    ) {
        let Some(pseudo) = element.with_pseudo(pseudo_element) else {
            return;
        };
        let style = pseudo.style(&self.context.style_context);
        if style.ineffective_content_property() || style.get_box().display.is_none() {
            return;
        }
        self.apply_style(&style, style.get_box().display.is_list_item(), level);
        if !content_uses_counters(&style) {
            return;
        }
        let Content::Items(items) = &style.get_counters().content else {
            return;
        };

        let mut snapshot = CounterSnapshot {
            quote_depth: self.quote_depth,
            ..Default::default()
        };
        for item in items.items.iter() {
            match item {
                ContentItem::Counter(name, _) | ContentItem::Counters(name, _, _) => {
                    // <https://drafts.csswg.org/css-lists-3/#counter-functions>: usar un contador
                    // que no existe lo crea con valor 0.
                    if self.stacks.get(&name.0).is_none_or(|stack| stack.is_empty()) {
                        self.create(&name.0, 0, false, level);
                    }
                    let values = self.stacks[&name.0].iter().map(|it| it.value).collect();
                    snapshot.counters.push((name.0.clone(), values));
                },
                ContentItem::OpenQuote | ContentItem::NoOpenQuote => self.quote_depth += 1,
                ContentItem::CloseQuote | ContentItem::NoCloseQuote => {
                    self.quote_depth = self.quote_depth.saturating_sub(1)
                },
                ContentItem::String(_) | ContentItem::Image(_) => {},
            }
        }
        self.record(element, pseudo_element, snapshot, true);
    }

    /// Las listas empiezan su propia numeración, aunque la página use `counter-reset` para otra
    /// cosa en el mismo elemento.
    fn reset_for_list(
        &mut self,
        element: ServoLayoutElement<'_>,
        style: &ComputedValues,
        level: u32,
    ) {
        let name = element.local_name();
        let is_ordered = *name == local_name!("ol");
        if !is_ordered &&
            *name != local_name!("ul") &&
            *name != local_name!("menu") &&
            *name != local_name!("dir")
        {
            return;
        }
        let list_item = self.list_item.clone();
        if style
            .get_counters()
            .counter_reset
            .iter()
            .any(|pair| pair.name.0 == list_item)
        {
            return;
        }
        let reversed =
            is_ordered && element.attribute(&ns!(), &local_name!("reversed")).is_some();
        let start = is_ordered
            .then(|| element.attribute_as_str(&ns!(), &local_name!("start")))
            .flatten()
            .and_then(parse_integer);
        let value = if reversed {
            start
                .unwrap_or_else(|| {
                    element
                        .as_node()
                        .flat_tree_children()
                        .filter_map(|child| child.as_element())
                        .filter(|child| *child.local_name() == local_name!("li"))
                        .count() as i32
                })
                .saturating_add(1)
        } else {
            start.unwrap_or(1).saturating_sub(1)
        };
        self.create(&list_item, value, reversed, level);
    }

    /// <https://drafts.csswg.org/css-lists-3/#creating-counters>
    fn apply_style(&mut self, style: &ComputedValues, is_list_item: bool, level: u32) {
        let counters = style.get_counters();
        for pair in counters.counter_reset.iter() {
            let value = if pair.is_reversed && pair.value == i32::MIN {
                0
            } else {
                pair.value
            };
            self.create(&pair.name.0, value, pair.is_reversed, level);
        }

        let mut increments_list_item = false;
        for pair in counters.counter_increment.iter() {
            increments_list_item |= pair.name.0 == self.list_item;
            self.increment(&pair.name.0, pair.value, level);
        }
        if is_list_item && !increments_list_item {
            let name = self.list_item.clone();
            let reversed = self
                .stacks
                .get(&name)
                .and_then(|stack| stack.last())
                .is_some_and(|instance| instance.reversed);
            self.increment(&name, if reversed { -1 } else { 1 }, level);
        }

        for pair in counters.counter_set.iter() {
            self.set(&pair.name.0, pair.value, level);
        }
    }

    fn create(&mut self, name: &Atom, value: i32, reversed: bool, level: u32) {
        let stack = self.stacks.entry(name.clone()).or_default();
        let instance = Instance {
            level,
            value,
            reversed,
        };
        // Uno creado por un hermano anterior, o por este mismo elemento, se sustituye.
        match stack.last_mut() {
            Some(last) if last.level == level => *last = instance,
            _ => {
                stack.push(instance);
                self.created.push((level, name.clone()));
            },
        }
    }

    fn increment(&mut self, name: &Atom, amount: i32, level: u32) {
        match self.stacks.get_mut(name).and_then(|stack| stack.last_mut()) {
            Some(instance) => instance.value = instance.value.saturating_add(amount),
            None => self.create(name, amount, false, level),
        }
    }

    fn set(&mut self, name: &Atom, value: i32, level: u32) {
        match self.stacks.get_mut(name).and_then(|stack| stack.last_mut()) {
            Some(instance) => instance.value = value,
            None => self.create(name, value, false, level),
        }
    }

    /// Al salir de un elemento dejan de existir los contadores que crearon sus hijos.
    fn leave(&mut self, level: u32) {
        while self
            .created
            .last()
            .is_some_and(|(created_level, _)| *created_level > level)
        {
            let Some((_, name)) = self.created.pop() else {
                break;
            };
            if let Some(stack) = self.stacks.get_mut(&name) {
                stack.pop();
            }
        }
    }

    fn record(
        &mut self,
        element: ServoLayoutElement<'_>,
        pseudo_element: PseudoElement,
        snapshot: CounterSnapshot,
        matters: bool,
    ) {
        let key = (
            element.as_node().opaque(),
            PseudoElementChain::unnested(pseudo_element),
        );
        if matters && self.previous.0.get(&key) != Some(&snapshot) {
            mark_for_rebuild(element);
            self.changed = true;
        }
        self.map.0.insert(key, snapshot);
    }
}

fn mark_for_rebuild(element: ServoLayoutElement<'_>) {
    element
        .element_data_mut()
        .damage
        .insert(RestyleDamage::reconstruct());
    mark_ancestors(element);
}

/// Deja señalado el camino desde la raíz para que el recorrido siguiente llegue al elemento.
#[expect(unsafe_code)]
pub(crate) fn mark_ancestors(element: ServoLayoutElement<'_>) {
    let mut ancestor = unsafe { element.dangerous_style_element() }.traversal_parent();
    while let Some(parent) = ancestor {
        unsafe { parent.set_dirty_descendants() };
        ancestor = parent.traversal_parent();
    }
}
