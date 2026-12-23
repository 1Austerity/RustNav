/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://wicg.github.io/scheduling-apis/#sec-task-signal>

use std::cell::Cell;
use std::rc::Rc;

use dom_struct::dom_struct;
use indexmap::IndexSet;
use js::context::JSContext;
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::reflect_weak_referenceable_dom_object_with_proto;
use script_bindings::weakref::WeakRef;
use stylo_atoms::Atom;

use crate::dom::abortsignal::AbortSignal;
use crate::dom::bindings::codegen::Bindings::SchedulerBinding::TaskPriority;
use crate::dom::bindings::codegen::Bindings::TaskSignalBinding::{
    TaskSignalAnyInit, TaskSignalMethods,
};
use crate::dom::bindings::codegen::UnionTypes::TaskPriorityOrTaskSignal;
use crate::dom::bindings::error::{Error, ErrorResult};
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::DomRoot;
use crate::dom::event::Event;
use crate::dom::eventtarget::EventTarget;
use crate::dom::globalscope::GlobalScope;
use crate::dom::taskprioritychangeevent::TaskPriorityChangeEvent;

/// <https://wicg.github.io/scheduling-apis/#sec-task-signal>
#[dom_struct]
pub(crate) struct TaskSignal {
    abortsignal: AbortSignal,

    /// <https://wicg.github.io/scheduling-apis/#tasksignal-priority>
    priority: Cell<TaskPriority>,

    /// <https://wicg.github.io/scheduling-apis/#tasksignal-priority-changing>
    priority_changing: Cell<bool>,

    /// <https://wicg.github.io/scheduling-apis/#tasksignal-dependent>
    priority_dependent: Cell<bool>,

    /// <https://wicg.github.io/scheduling-apis/#tasksignal-source-signal>
    priority_source: DomRefCell<Option<WeakRef<TaskSignal>>>,

    /// <https://wicg.github.io/scheduling-apis/#tasksignal-dependent-signals>
    #[no_trace]
    priority_dependents: DomRefCell<IndexSet<WeakRef<TaskSignal>>>,
}

impl TaskSignal {
    pub(crate) fn new(
        cx: &mut JSContext,
        global: &GlobalScope,
        priority: TaskPriority,
    ) -> DomRoot<TaskSignal> {
        reflect_weak_referenceable_dom_object_with_proto(
            cx,
            Rc::new(TaskSignal {
                abortsignal: AbortSignal::new_inherited(),
                priority: Cell::new(priority),
                priority_changing: Default::default(),
                priority_dependent: Default::default(),
                priority_source: Default::default(),
                priority_dependents: Default::default(),
            }),
            global,
            None,
        )
    }

    pub(crate) fn priority(&self) -> TaskPriority {
        self.priority.get()
    }

    fn source(&self) -> Option<DomRoot<TaskSignal>> {
        self.priority_source.borrow().as_ref()?.root()
    }

    /// <https://wicg.github.io/scheduling-apis/#tasksignal-has-fixed-priority>
    pub(crate) fn has_fixed_priority(&self) -> bool {
        self.priority_dependent.get() && self.source().is_none()
    }

    /// <https://wicg.github.io/scheduling-apis/#sec-task-signal-garbage-collection>
    pub(crate) fn must_keep_alive_for_priority(&self) -> bool {
        self.source().is_some() &&
            self.upcast::<EventTarget>()
                .has_listeners_for(&Atom::from("prioritychange"))
    }

    /// <https://wicg.github.io/scheduling-apis/#tasksignal-signal-priority-change>
    pub(crate) fn signal_priority_change(
        &self,
        cx: &mut JSContext,
        priority: TaskPriority,
    ) -> ErrorResult {
        // Step 1
        if self.priority_changing.get() {
            return Err(Error::NotAllowed(None));
        }
        // Step 2
        if self.priority.get() == priority {
            return Ok(());
        }
        // Step 3
        self.priority_changing.set(true);
        // Steps 4-5
        let previous_priority = self.priority.replace(priority);
        // Step 6: las colas leen la prioridad de aquí, así que ya la tienen.
        // Step 7
        let event = TaskPriorityChangeEvent::new(
            cx,
            &self.global(),
            None,
            Atom::from("prioritychange"),
            false,
            false,
            previous_priority,
        );
        event.upcast::<Event>().fire(cx, self.upcast());
        // Step 8
        let dependents: Vec<_> = {
            let mut dependents = self.priority_dependents.borrow_mut();
            dependents.retain(|signal| signal.is_alive());
            dependents.iter().filter_map(WeakRef::root).collect()
        };
        for dependent in dependents {
            let _ = dependent.signal_priority_change(cx, priority);
        }
        // Step 9
        self.priority_changing.set(false);
        Ok(())
    }
}

impl TaskSignalMethods<crate::DomTypeHolder> for TaskSignal {
    /// <https://wicg.github.io/scheduling-apis/#create-a-dependent-task-signal>
    fn Any(
        cx: &mut JSContext,
        global: &GlobalScope,
        signals: Vec<DomRoot<AbortSignal>>,
        init: &TaskSignalAnyInit,
    ) -> DomRoot<TaskSignal> {
        // Steps 3-4
        let (priority, source) = match &init.priority {
            TaskPriorityOrTaskSignal::TaskPriority(priority) => (*priority, None),
            TaskPriorityOrTaskSignal::TaskSignal(signal) => (
                signal.priority(),
                match signal.priority_dependent.get() {
                    true => signal.source(),
                    false => Some(DomRoot::from_ref(&**signal)),
                },
            ),
        };
        // Steps 1-2
        let result = TaskSignal::new(cx, global, priority);
        result.priority_dependent.set(true);
        if let Some(source) = source {
            *result.priority_source.borrow_mut() = Some(WeakRef::new(&*source));
            source
                .priority_dependents
                .borrow_mut()
                .insert(WeakRef::new(&*result));
        }
        result
            .upcast::<AbortSignal>()
            .make_dependent_on(cx, signals, global);
        result
    }

    /// <https://wicg.github.io/scheduling-apis/#dom-tasksignal-priority>
    fn Priority(&self) -> TaskPriority {
        self.priority.get()
    }

    // <https://wicg.github.io/scheduling-apis/#dom-tasksignal-onprioritychange>
    event_handler!(prioritychange, GetOnprioritychange, SetOnprioritychange);
}
