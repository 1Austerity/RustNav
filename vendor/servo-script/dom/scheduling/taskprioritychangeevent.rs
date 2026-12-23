/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://wicg.github.io/scheduling-apis/#sec-task-priority-change-event>

use dom_struct::dom_struct;
use js::context::JSContext;
use js::rust::HandleObject;
use script_bindings::reflector::reflect_dom_object_with_proto;
use stylo_atoms::Atom;

use crate::dom::bindings::codegen::Bindings::EventBinding::EventMethods;
use crate::dom::bindings::codegen::Bindings::SchedulerBinding::TaskPriority;
use crate::dom::bindings::codegen::Bindings::TaskPriorityChangeEventBinding::{
    TaskPriorityChangeEventInit, TaskPriorityChangeEventMethods,
};
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::root::DomRoot;
use crate::dom::bindings::str::DOMString;
use crate::dom::event::Event;
use crate::dom::globalscope::GlobalScope;

/// <https://wicg.github.io/scheduling-apis/#sec-task-priority-change-event>
#[dom_struct]
pub(crate) struct TaskPriorityChangeEvent {
    event: Event,
    previous_priority: TaskPriority,
}

impl TaskPriorityChangeEvent {
    pub(crate) fn new(
        cx: &mut JSContext,
        global: &GlobalScope,
        proto: Option<HandleObject>,
        type_: Atom,
        bubbles: bool,
        cancelable: bool,
        previous_priority: TaskPriority,
    ) -> DomRoot<TaskPriorityChangeEvent> {
        let event = reflect_dom_object_with_proto(
            cx,
            Box::new(TaskPriorityChangeEvent {
                event: Event::new_inherited(),
                previous_priority,
            }),
            global,
            proto,
        );
        event
            .upcast::<Event>()
            .init_event(type_, bubbles, cancelable);
        event
    }
}

impl TaskPriorityChangeEventMethods<crate::DomTypeHolder> for TaskPriorityChangeEvent {
    /// <https://wicg.github.io/scheduling-apis/#dom-taskprioritychangeevent-taskprioritychangeevent>
    fn Constructor(
        cx: &mut JSContext,
        global: &GlobalScope,
        proto: Option<HandleObject>,
        type_: DOMString,
        init: &TaskPriorityChangeEventInit,
    ) -> DomRoot<TaskPriorityChangeEvent> {
        Self::new(
            cx,
            global,
            proto,
            Atom::from(type_),
            init.parent.bubbles,
            init.parent.cancelable,
            init.previousPriority,
        )
    }

    /// <https://wicg.github.io/scheduling-apis/#dom-taskprioritychangeevent-previouspriority>
    fn PreviousPriority(&self) -> TaskPriority {
        self.previous_priority
    }

    /// <https://dom.spec.whatwg.org/#dom-event-istrusted>
    fn IsTrusted(&self) -> bool {
        self.event.IsTrusted()
    }
}
