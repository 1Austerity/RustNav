/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: qué elementos hay que volver a calcular por `:has()` y por
//! `:nth-child(… of …)` cuando cambia otra parte del documento.
//!
//! El motor de estilos ya sabe comparar esos selectores y tiene las tablas que dicen qué clases,
//! atributos y estados les afectan. Aquí se consultan, como hace Firefox en su parte de C++.

use std::cell::{Cell, RefCell};

use layout_api::{
    DangerousStyleElement, LayoutElement, LayoutNode, StructureChange, TrustedNodeAddress,
};
use script::layout_dom::{ServoDangerousStyleElement, ServoLayoutNode};
use selectors::Element;
use selectors::matching::{ElementSelectorFlags, QuirksMode};
use style::dom::TElement;
use style::invalidation::element::element_wrapper::{ElementSnapshot, ElementWrapper, Snapshots};
use style::invalidation::element::invalidation_map::TSStateForInvalidation;
use style::invalidation::element::invalidator::{InvalidationResult, SiblingTraversalMap};
use style::invalidation::element::relative_selector::{
    DomMutationOperation, RelativeSelectorInvalidator,
};
use style::invalidation::element::restyle_hints::RestyleHint;
use style::selector_parser::SnapshotMap;
use style::stylist::Stylist;
use stylo_dom::ElementState;

type StyleElement<'dom> = ServoDangerousStyleElement<'dom>;

thread_local! {
    /// El motor de estilos avisa con una función sin contexto, así que los avisos se dejan aquí.
    static MARKED_ANY: Cell<bool> = const { Cell::new(false) };
    static TO_RESTYLE: RefCell<Vec<(TrustedNodeAddress, RestyleHint)>> =
        const { RefCell::new(Vec::new()) };
}

/// A qué elemento hay que volver a calcularle el estilo, y cuánto de su contenido.
fn target_of<'dom>(
    element: StyleElement<'dom>,
    result: &InvalidationResult,
) -> Option<(StyleElement<'dom>, RestyleHint)> {
    if result.has_invalidated_siblings() {
        let target = element.traversal_parent().unwrap_or(element);
        Some((target, RestyleHint::restyle_subtree()))
    } else if result.has_invalidated_descendants() {
        Some((element, RestyleHint::restyle_subtree()))
    } else if result.has_invalidated_self() {
        Some((
            element,
            RestyleHint::RESTYLE_SELF | RestyleHint::RESTYLE_PSEUDOS,
        ))
    } else {
        None
    }
}

/// Deja marcado el elemento para el cálculo de estilos que está a punto de empezar.
fn mark(element: StyleElement<'_>, hint: RestyleHint) {
    let Some(mut data) = element.mutate_data() else {
        return;
    };
    data.hint.insert(hint);
    drop(data);
    let mut ancestor = element.traversal_parent();
    while let Some(parent) = ancestor {
        unsafe { parent.set_dirty_descendants() };
        ancestor = parent.traversal_parent();
    }
    MARKED_ANY.set(true);
}

fn mark_invalidated(element: StyleElement<'_>, result: &InvalidationResult) {
    if let Some((target, hint)) = target_of(element, result) {
        mark(target, hint);
    }
}

fn collect_invalidated(element: StyleElement<'_>, result: &InvalidationResult) {
    if let Some((target, hint)) = target_of(element, result) {
        let address = target.layout_element().as_node().trusted_address();
        TO_RESTYLE.with_borrow_mut(|list| list.push((address, hint)));
    }
}

/// Marca lo que depende de los atributos y estados que han cambiado desde la última vez.
/// Devuelve si ha marcado algo.
pub(crate) fn invalidate_for_snapshots<'dom>(
    stylist: &Stylist,
    snapshot_map: &SnapshotMap,
    elements: impl Iterator<Item = StyleElement<'dom>>,
) -> bool {
    MARKED_ANY.set(false);
    let snapshots = Snapshots::new(snapshot_map);
    for element in elements {
        if !element.has_snapshot() {
            continue;
        }
        if let Some(parent) = element.traversal_parent() &&
            parent.has_selector_flags(ElementSelectorFlags::HAS_SLOW_SELECTOR_NTH_OF)
        {
            for child in parent.traversal_children() {
                if let Some(child) = style::dom::TNode::as_element(&child) {
                    mark(child, RestyleHint::RESTYLE_SELF | RestyleHint::RESTYLE_PSEUDOS);
                }
            }
        }
        if element.relative_selector_search_direction().is_empty() {
            continue;
        }
        invalidate_for_snapshot(stylist, &snapshots, element);
    }
    MARKED_ANY.get()
}

fn invalidate_for_snapshot<'dom>(
    stylist: &Stylist,
    snapshots: &Snapshots<'_>,
    element: StyleElement<'dom>,
) {
    let wrapper = ElementWrapper::new(element, snapshots);
    let Some(snapshot) = wrapper.snapshot() else {
        return;
    };
    let state_changes = wrapper.state_changes();
    let mut changed_classes = Vec::new();
    if snapshot.class_changed && snapshot.has_attrs() {
        let mut old_classes = Vec::new();
        snapshot.each_class(|class| old_classes.push(class.clone()));
        let mut new_classes = Vec::new();
        element.each_class(|class| new_classes.push(class.clone()));
        changed_classes.extend(
            old_classes
                .iter()
                .filter(|class| !new_classes.contains(class))
                .cloned(),
        );
        changed_classes.extend(
            new_classes
                .iter()
                .filter(|class| !old_classes.contains(class))
                .cloned(),
        );
    }

    RelativeSelectorInvalidator {
        element,
        quirks_mode: stylist.quirks_mode(),
        snapshots: Some(snapshots),
        invalidated: mark_invalidated,
        sibling_traversal_map: SiblingTraversalMap::default(),
    }
    .invalidate_relative_selectors_for_this(
        stylist,
        |element, scope, data, quirks_mode: QuirksMode, collector| {
            let map = data.relative_selector_invalidation_map();
            if snapshot.id_changed && snapshot.has_attrs() {
                for id in [snapshot.id_attr(), element.id()].into_iter().flatten() {
                    for dependency in map.id_to_selector.get(id, quirks_mode).into_iter().flatten() {
                        collector.add_dependency(dependency, *element, scope);
                    }
                }
            }
            for class in &changed_classes {
                for dependency in map
                    .class_to_selector
                    .get(class, quirks_mode)
                    .into_iter()
                    .flatten()
                {
                    collector.add_dependency(dependency, *element, scope);
                }
            }
            for attribute in &snapshot.changed_attrs {
                for dependency in map
                    .other_attribute_affecting_selectors
                    .get(attribute)
                    .into_iter()
                    .flatten()
                {
                    collector.add_dependency(dependency, *element, scope);
                }
            }
            if !state_changes.is_empty() {
                map.state_affecting_selectors.lookup_with_additional(
                    *element,
                    quirks_mode,
                    None,
                    &[],
                    state_changes,
                    |dependency| {
                        if dependency.state.intersects(state_changes) {
                            collector.add_dependency(&dependency.dep, *element, scope);
                        }
                        true
                    },
                );
            }
        },
    );
}

/// Lo que depende de un elemento recién añadido, o que está a punto de quitarse, y de lo que
/// tiene dentro.
pub(crate) fn invalidations_for_mutation(
    stylist: &Stylist,
    node: TrustedNodeAddress,
    inserted: bool,
) -> Vec<(TrustedNodeAddress, RestyleHint)> {
    let Some(element) = unsafe { ServoLayoutNode::new(&node) }.as_element() else {
        return Vec::new();
    };
    let element = unsafe { element.dangerous_style_element() };
    let previous = element.prev_sibling_element();
    let next = element.next_sibling_element();

    // El camino de búsqueda de los selectores se hereda de lo que lo rodea.
    let mut search_path = ElementSelectorFlags::empty();
    if let Some(parent) = element.parent_element() {
        search_path |= parent.relative_selector_search_direction();
        if parent.has_selector_flags(ElementSelectorFlags::ANCHORS_RELATIVE_SELECTOR) ||
            parent.has_selector_flags(ElementSelectorFlags::ANCHORS_RELATIVE_SELECTOR_NON_SUBJECT)
        {
            search_path |= ElementSelectorFlags::RELATIVE_SELECTOR_SEARCH_DIRECTION_ANCESTOR;
        }
    }
    for sibling in [previous, next].into_iter().flatten() {
        search_path |= sibling.relative_selector_search_direction();
        if sibling.has_selector_flags(ElementSelectorFlags::ANCHORS_RELATIVE_SELECTOR) ||
            sibling.has_selector_flags(ElementSelectorFlags::ANCHORS_RELATIVE_SELECTOR_NON_SUBJECT)
        {
            search_path |= ElementSelectorFlags::RELATIVE_SELECTOR_SEARCH_DIRECTION_SIBLING;
        }
    }
    if search_path.is_empty() {
        return Vec::new();
    }

    let invalidator = |element, map| RelativeSelectorInvalidator {
        element,
        quirks_mode: stylist.quirks_mode(),
        snapshots: None,
        invalidated: collect_invalidated,
        sibling_traversal_map: map,
    };
    let operation = match (inserted, next.is_some()) {
        (true, true) => DomMutationOperation::Insert,
        (true, false) => DomMutationOperation::Append,
        (false, _) => DomMutationOperation::Remove,
    };
    invalidator(element, SiblingTraversalMap::default())
        .invalidate_relative_selectors_for_dom_mutation(
            true, /* subtree */
            stylist,
            search_path,
            operation,
        );
    // Dos hermanos que pasan a estar juntos, o que dejan de estarlo.
    if let (Some(previous), Some(next)) = (previous, next) {
        for (sibling, map, operation) in [
            (
                previous,
                SiblingTraversalMap::new(previous, previous.prev_sibling_element(), Some(next)),
                DomMutationOperation::SideEffectPrevSibling,
            ),
            (
                next,
                SiblingTraversalMap::new(next, Some(previous), next.next_sibling_element()),
                DomMutationOperation::SideEffectNextSibling,
            ),
        ] {
            invalidator(sibling, map).invalidate_relative_selectors_for_dom_mutation(
                false, /* subtree */
                stylist,
                ElementSelectorFlags::empty(),
                operation,
            );
        }
    }
    TO_RESTYLE.take()
}

/// Lo que depende de que un elemento esté vacío, o de su posición, cuando acaba de cambiar.
pub(crate) fn invalidations_for_structure_change(
    stylist: &Stylist,
    node: TrustedNodeAddress,
    change: StructureChange,
) -> Vec<(TrustedNodeAddress, RestyleHint)> {
    let Some(element) = unsafe { ServoLayoutNode::new(&node) }.as_element() else {
        return Vec::new();
    };
    let states = match change {
        StructureChange::Emptiness => TSStateForInvalidation::EMPTY,
        StructureChange::Position => {
            TSStateForInvalidation::NTH |
                TSStateForInvalidation::NTH_EDGE_FIRST |
                TSStateForInvalidation::NTH_EDGE_LAST
        },
    };
    RelativeSelectorInvalidator {
        element: unsafe { element.dangerous_style_element() },
        quirks_mode: stylist.quirks_mode(),
        snapshots: None,
        invalidated: collect_invalidated,
        sibling_traversal_map: SiblingTraversalMap::default(),
    }
    .invalidate_relative_selectors_for_this(
        stylist,
        |element, scope, data, quirks_mode: QuirksMode, collector| {
            data.relative_invalidation_map_attributes()
                .ts_state_to_selector
                .lookup_with_additional(
                    *element,
                    quirks_mode,
                    None,
                    &[],
                    ElementState::empty(),
                    |dependency| {
                        if dependency.state.intersects(states) {
                            collector.add_dependency(&dependency.dep, *element, scope);
                        }
                        true
                    },
                );
        },
    );
    TO_RESTYLE.take()
}
