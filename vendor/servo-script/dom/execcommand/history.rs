/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: deshacer y rehacer en lo que se edita con `contenteditable`.
//!
//! Mientras se ejecuta una orden de edición se apunta cada cambio del documento, con los mismos
//! avisos que reciben los `MutationObserver`. Deshacer es aplicar los contrarios, del último al
//! primero. Si la página ha tocado lo editado por su cuenta, los cambios ya no encajan: entonces no
//! se toca nada y se olvida lo guardado.

use std::cell::Cell;

use html5ever::{LocalName, Namespace, Prefix};
use js::context::JSContext;
use rustc_hash::FxHashMap;
use script_bindings::cell::DomRefCell;
use script_bindings::inheritance::Castable;
use script_bindings::root::DomRoot;
use script_bindings::str::DOMString;

use crate::dom::bindings::codegen::Bindings::CharacterDataBinding::CharacterDataMethods;
use crate::dom::bindings::codegen::Bindings::NodeBinding::NodeMethods;
use crate::dom::bindings::root::Dom;
use crate::dom::characterdata::CharacterData;
use crate::dom::element::Element;
use crate::dom::mutationobserver::Mutation;
use crate::dom::node::Node;
use crate::dom::selection::Selection;
use crate::dom::selection_range::{RootedSelectionBoundary, SelectionBoundary};

/// Cuántos pasos se recuerdan, y cuánto pueden ocupar entre todos (ver [`Change::cost`]).
const MOST_STEPS: usize = 200;
const HIGHEST_COST: usize = 50_000;

/// Los cambios seguidos del mismo tipo se deshacen juntos.
#[derive(Clone, Copy, Debug, MallocSizeOf, PartialEq)]
pub(crate) enum StepKind {
    Typing { ends_word: bool },
    DeletingBackward,
    DeletingForward,
    Other,
}

#[derive(JSTraceable, MallocSizeOf)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
enum Change {
    Text {
        node: Dom<Node>,
        old: String,
        new: String,
    },
    Attribute {
        element: Dom<Element>,
        #[no_trace]
        name: LocalName,
        #[no_trace]
        namespace: Namespace,
        old: Option<String>,
        new: Option<String>,
    },
    Children {
        parent: Dom<Node>,
        added: Vec<Dom<Node>>,
        removed: Vec<Dom<Node>>,
        previous: Option<Dom<Node>>,
        next: Option<Dom<Node>>,
    },
}

/// Lo mismo que [`Change`], pero ya con el sentido elegido y a salvo del recolector mientras se aplica.
enum RootedChange {
    Text {
        node: DomRoot<Node>,
        from: String,
        to: String,
    },
    Attribute {
        element: DomRoot<Element>,
        name: LocalName,
        namespace: Namespace,
        from: Option<String>,
        to: Option<String>,
    },
    Children {
        parent: DomRoot<Node>,
        leaving: Vec<DomRoot<Node>>,
        entering: Vec<DomRoot<Node>>,
        previous: Option<DomRoot<Node>>,
        next: Option<DomRoot<Node>>,
    },
}

#[derive(Clone, JSTraceable, MallocSizeOf, PartialEq)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
struct SavedSelection {
    anchor: SelectionBoundary,
    focus: SelectionBoundary,
}

impl SavedSelection {
    fn of(selection: &Selection) -> Option<Self> {
        let anchor = selection.composed_anchor_position()?;
        let focus = selection.composed_focus_position()?;
        Some(Self {
            anchor: SelectionBoundary::new(&anchor.container, anchor.offset),
            focus: SelectionBoundary::new(&focus.container, focus.offset),
        })
    }
}

#[derive(JSTraceable, MallocSizeOf)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
struct Step {
    host: Dom<Node>,
    changes: Vec<Change>,
    before: Option<SavedSelection>,
    after: Option<SavedSelection>,
    #[no_trace]
    kind: StepKind,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum HistoryDirection {
    Undo,
    Redo,
}

#[derive(Default, JSTraceable, MallocSizeOf)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
pub(crate) struct EditingHistory {
    undo: DomRefCell<Vec<Step>>,
    redo: DomRefCell<Vec<Step>>,
    /// Lo apuntado hasta ahora de la orden que se está ejecutando.
    current: DomRefCell<Vec<Change>>,
    selection_before: DomRefCell<Option<SavedSelection>>,
    recording: Cell<bool>,
    /// Mientras se deshace o se rehace. Devolver un nodo al documento puede ejecutar código de la
    /// página, y ese código no puede cambiar los pasos que se están recorriendo.
    applying: Cell<bool>,
}

impl EditingHistory {
    pub(crate) fn is_recording(&self) -> bool {
        self.recording.get()
    }

    /// Empieza a apuntar. Devuelve `false` si ya se estaba haciendo: una orden dentro de otra forma
    /// parte del mismo paso. Tampoco se apunta lo que haga la página mientras se deshace.
    pub(crate) fn start_recording(&self, selection: &Selection) -> bool {
        if self.applying.get() || self.recording.replace(true) {
            return false;
        }
        self.current.borrow_mut().clear();
        *self.selection_before.borrow_mut() = SavedSelection::of(selection);
        true
    }

    /// Apunta un cambio que se acaba de hacer, o que está a punto de hacerse si es de texto.
    pub(crate) fn record(&self, target: &Node, mutation: &Mutation<'_>) {
        let nodes = |list: &Option<&[&Node]>| {
            list.unwrap_or_default()
                .iter()
                .map(|node| Dom::from_ref(*node))
                .collect()
        };
        let change = match mutation {
            Mutation::CharacterData { old_value } => Change::Text {
                node: Dom::from_ref(target),
                old: String::clone(old_value),
                new: String::new(),
            },
            Mutation::Attribute {
                name,
                namespace,
                old_value,
            } => {
                let Some(element) = target.downcast::<Element>() else {
                    return;
                };
                Change::Attribute {
                    element: Dom::from_ref(element),
                    name: name.clone(),
                    namespace: namespace.clone(),
                    old: old_value.map(|value| (**value).to_owned()),
                    new: None,
                }
            },
            Mutation::ChildList {
                added,
                removed,
                prev,
                next,
            } => Change::Children {
                parent: Dom::from_ref(target),
                added: nodes(added),
                removed: nodes(removed),
                previous: prev.map(Dom::from_ref),
                next: next.map(Dom::from_ref),
            },
        };
        self.current.borrow_mut().push(change);
    }

    /// Guarda lo apuntado como un paso, o lo añade al anterior si es más de lo mismo.
    pub(crate) fn finish_recording(&self, host: &Node, selection: &Selection, kind: StepKind) {
        self.recording.set(false);
        let mut current = self.current.borrow_mut();
        fill_in_new_values(&mut current);
        let mut changes = Vec::with_capacity(current.len());
        for change in current.drain(..) {
            push_change(&mut changes, change);
        }
        changes.retain(|change| match change {
            Change::Text { old, new, .. } => old != new,
            Change::Attribute { old, new, .. } => old != new,
            Change::Children { added, removed, .. } => !added.is_empty() || !removed.is_empty(),
        });
        let before = self.selection_before.borrow_mut().take();
        if changes.is_empty() {
            return;
        }

        self.redo.borrow_mut().clear();
        let after = SavedSelection::of(selection);
        let mut undo = self.undo.borrow_mut();
        if let Some(last) = undo.last_mut() &&
            *last.host == *host &&
            last.after == before &&
            continues(last.kind, kind)
        {
            for change in changes {
                push_change(&mut last.changes, change);
            }
            last.after = after;
            last.kind = kind;
            return;
        }
        undo.push(Step {
            host: Dom::from_ref(host),
            changes,
            before,
            after,
            kind,
        });

        // El último paso se guarda siempre, ocupe lo que ocupe.
        let cost = |step: &Step| step.changes.iter().map(Change::cost).sum::<usize>();
        let mut total: usize = undo.iter().map(cost).sum();
        let mut forgotten = 0;
        while undo.len() - forgotten > MOST_STEPS ||
            (total > HIGHEST_COST && forgotten + 1 < undo.len())
        {
            total -= cost(&undo[forgotten]);
            forgotten += 1;
        }
        undo.drain(..forgotten);
    }

    fn steps(&self, direction: HistoryDirection) -> &DomRefCell<Vec<Step>> {
        match direction {
            HistoryDirection::Undo => &self.undo,
            HistoryDirection::Redo => &self.redo,
        }
    }

    /// Si hay algo que deshacer o rehacer en esa zona editable.
    pub(crate) fn can_apply(&self, host: &Node, direction: HistoryDirection) -> bool {
        self.steps(direction)
            .borrow()
            .iter()
            .any(|step| *step.host == *host)
    }

    /// Deshace o rehace el último paso de esa zona editable.
    pub(crate) fn apply(
        &self,
        cx: &mut JSContext,
        host: &Node,
        selection: &Selection,
        direction: HistoryDirection,
    ) -> bool {
        if self.recording.get() || self.applying.replace(true) {
            return false;
        }
        let applied = self.apply_last_step(cx, host, selection, direction);
        self.applying.set(false);
        applied
    }

    fn apply_last_step(
        &self,
        cx: &mut JSContext,
        host: &Node,
        selection: &Selection,
        direction: HistoryDirection,
    ) -> bool {
        let steps = self.steps(direction);
        let Some(position) = steps
            .borrow()
            .iter()
            .rposition(|step| *step.host == *host)
        else {
            return false;
        };
        let count = steps.borrow()[position].changes.len();
        let index_of = |done: usize| match direction {
            HistoryDirection::Undo => count - 1 - done,
            HistoryDirection::Redo => done,
        };

        for done in 0..count {
            let change = steps.borrow()[position].changes[index_of(done)].rooted(direction);
            if change.apply(cx) {
                continue;
            }
            // Algo no encaja: se deja todo como estaba.
            let opposite = match direction {
                HistoryDirection::Undo => HistoryDirection::Redo,
                HistoryDirection::Redo => HistoryDirection::Undo,
            };
            for applied in (0..done).rev() {
                let change = steps.borrow()[position].changes[index_of(applied)].rooted(opposite);
                change.apply(cx);
            }
            self.undo.borrow_mut().clear();
            self.redo.borrow_mut().clear();
            return false;
        }

        let (step, other) = match direction {
            HistoryDirection::Undo => (steps.borrow_mut().remove(position), &self.redo),
            HistoryDirection::Redo => (steps.borrow_mut().remove(position), &self.undo),
        };
        let wanted = match direction {
            HistoryDirection::Undo => &step.before,
            HistoryDirection::Redo => &step.after,
        }
        .as_ref()
        .map(|saved| (saved.anchor.rooted(), saved.focus.rooted()));
        let mut other = other.borrow_mut();
        other.push(step);
        // Lo que se escriba después de deshacer es otro paso.
        if let Some(step) = other.last_mut() {
            step.kind = StepKind::Other;
        }
        drop(other);

        if let Some((anchor, focus)) = wanted {
            let fits = |boundary: &RootedSelectionBoundary| {
                host.is_inclusive_ancestor_of(&boundary.container) &&
                    boundary.offset <= boundary.container.len()
            };
            if fits(&anchor) && fits(&focus) {
                selection.set_anchor_and_focus(cx, &anchor, &focus);
            }
        }
        true
    }
}

/// Si un cambio sigue al anterior sin que el usuario haya hecho otra cosa.
fn continues(last: StepKind, next: StepKind) -> bool {
    match (last, next) {
        // Cada palabra es un paso.
        (StepKind::Typing { ends_word: last }, StepKind::Typing { ends_word: next }) => {
            !last || next
        },
        (StepKind::Other, _) => false,
        _ => last == next,
    }
}

/// Los avisos solo traen el valor antiguo. El nuevo es el antiguo del cambio siguiente, y el del
/// último cambio es el que hay ahora.
fn fill_in_new_values(changes: &mut [Change]) {
    let mut texts: FxHashMap<*const Node, String> = FxHashMap::default();
    let mut attributes: FxHashMap<(*const Element, LocalName, Namespace), Option<String>> =
        FxHashMap::default();
    for change in changes.iter_mut().rev() {
        match change {
            Change::Text { node, old, new } => {
                *new = texts
                    .insert(&**node as *const Node, old.clone())
                    .unwrap_or_else(|| current_text(node));
            },
            Change::Attribute {
                element,
                name,
                namespace,
                old,
                new,
            } => {
                let key = (&**element as *const Element, name.clone(), namespace.clone());
                *new = attributes
                    .insert(key, old.clone())
                    .unwrap_or_else(|| current_attribute(element, namespace, name));
            },
            Change::Children { .. } => {},
        }
    }
}

/// Añade un cambio, junto con el último si los dos son del mismo texto.
#[cfg_attr(crown, expect(crown::unrooted_must_root))]
fn push_change(changes: &mut Vec<Change>, change: Change) {
    if let Change::Text { node, new, .. } = &change &&
        let Some(Change::Text {
            node: last_node,
            new: last_new,
            ..
        }) = changes.last_mut() &&
        *node == *last_node
    {
        last_new.clone_from(new);
        return;
    }
    changes.push(change);
}

fn current_text(node: &Node) -> String {
    node.downcast::<CharacterData>()
        .map(|data| data.data().clone())
        .unwrap_or_default()
}

fn current_attribute(element: &Element, namespace: &Namespace, name: &LocalName) -> Option<String> {
    element.with_attribute(namespace, name, |attribute| (**attribute.value()).to_owned())
}

impl Change {
    /// Lo que ocupa, en trozos de 256 bytes: de un texto se guarda entero el de antes y el de
    /// después.
    fn cost(&self) -> usize {
        match self {
            Change::Text { old, new, .. } => 1 + (old.len() + new.len()) / 256,
            Change::Attribute { .. } => 1,
            Change::Children { added, removed, .. } => 1 + (added.len() + removed.len()) / 32,
        }
    }

    fn rooted(&self, direction: HistoryDirection) -> RootedChange {
        let undoing = direction == HistoryDirection::Undo;
        let root = |list: &[Dom<Node>]| list.iter().map(|node| node.as_rooted()).collect();
        match self {
            Change::Text { node, old, new } => {
                let (from, to) = if undoing { (new, old) } else { (old, new) };
                RootedChange::Text {
                    node: node.as_rooted(),
                    from: from.clone(),
                    to: to.clone(),
                }
            },
            Change::Attribute {
                element,
                name,
                namespace,
                old,
                new,
            } => {
                let (from, to) = if undoing { (new, old) } else { (old, new) };
                RootedChange::Attribute {
                    element: element.as_rooted(),
                    name: name.clone(),
                    namespace: namespace.clone(),
                    from: from.clone(),
                    to: to.clone(),
                }
            },
            Change::Children {
                parent,
                added,
                removed,
                previous,
                next,
            } => {
                let (leaving, entering) = if undoing {
                    (added, removed)
                } else {
                    (removed, added)
                };
                RootedChange::Children {
                    parent: parent.as_rooted(),
                    leaving: root(leaving),
                    entering: root(entering),
                    previous: previous.as_ref().map(|node| node.as_rooted()),
                    next: next.as_ref().map(|node| node.as_rooted()),
                }
            },
        }
    }
}

impl RootedChange {
    /// Hace el cambio si el documento sigue como debería. Si no, no toca nada.
    fn apply(self, cx: &mut JSContext) -> bool {
        match self {
            RootedChange::Text { node, from, to } => {
                let Some(data) = node.downcast::<CharacterData>() else {
                    return false;
                };
                if *data.data() != from {
                    return false;
                }
                data.SetData(cx, DOMString::from(to));
                true
            },
            RootedChange::Attribute {
                element,
                name,
                namespace,
                from,
                to,
            } => {
                if current_attribute(&element, &namespace, &name) != from {
                    return false;
                }
                match to {
                    Some(value) => {
                        let value =
                            element.parse_attribute(&namespace, &name, DOMString::from(value));
                        element.set_attribute_with_namespace(
                            cx,
                            name.clone(),
                            value,
                            name,
                            namespace,
                            None::<Prefix>,
                        );
                    },
                    None => {
                        element.remove_attribute(cx, &namespace, &name);
                    },
                }
                true
            },
            RootedChange::Children {
                parent,
                leaving,
                entering,
                previous,
                next,
            } => {
                let is_child = |node: &DomRoot<Node>| {
                    node.GetParentNode()
                        .is_some_and(|node_parent| node_parent == parent)
                };
                // Lo que sale tiene que estar justo entre los dos vecinos.
                let mut expected = previous
                    .as_ref()
                    .map_or_else(|| parent.GetFirstChild(), |node| node.GetNextSibling());
                if previous.as_ref().is_some_and(|node| !is_child(node)) ||
                    entering.iter().any(|node| node.GetParentNode().is_some())
                {
                    return false;
                }
                for node in &leaving {
                    if expected.as_ref() != Some(node) {
                        return false;
                    }
                    expected = node.GetNextSibling();
                }
                if expected != next {
                    return false;
                }
                for node in &leaving {
                    node.remove_self(cx);
                }
                for node in &entering {
                    if parent.InsertBefore(cx, node, next.as_deref()).is_err() {
                        return false;
                    }
                }
                true
            },
        }
    }
}
