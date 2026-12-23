/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://wicg.github.io/scheduling-apis/#sec-task-controller>

use dom_struct::dom_struct;
use js::context::JSContext;
use js::rust::HandleObject;
use script_bindings::reflector::reflect_dom_object_with_proto;

use crate::dom::abortcontroller::AbortController;
use crate::dom::bindings::codegen::Bindings::SchedulerBinding::TaskPriority;
use crate::dom::bindings::codegen::Bindings::TaskControllerBinding::{
    TaskControllerInit, TaskControllerMethods,
};
use crate::dom::bindings::error::ErrorResult;
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::root::DomRoot;
use crate::dom::globalscope::GlobalScope;
use crate::dom::tasksignal::TaskSignal;

/// <https://wicg.github.io/scheduling-apis/#sec-task-controller>
#[dom_struct]
pub(crate) struct TaskController {
    abortcontroller: AbortController,
}

impl TaskControllerMethods<crate::DomTypeHolder> for TaskController {
    /// <https://wicg.github.io/scheduling-apis/#dom-taskcontroller-taskcontroller>
    fn Constructor(
        cx: &mut JSContext,
        global: &GlobalScope,
        proto: Option<HandleObject>,
        init: &TaskControllerInit,
    ) -> DomRoot<TaskController> {
        let signal = TaskSignal::new(cx, global, init.priority);
        reflect_dom_object_with_proto(
            cx,
            Box::new(TaskController {
                abortcontroller: AbortController::new_inherited(signal.upcast()),
            }),
            global,
            proto,
        )
    }

    /// <https://wicg.github.io/scheduling-apis/#dom-taskcontroller-setpriority>
    fn SetPriority(&self, cx: &mut JSContext, priority: TaskPriority) -> ErrorResult {
        match self.abortcontroller.signal().downcast::<TaskSignal>() {
            Some(signal) => signal.signal_priority_change(cx, priority),
            None => Ok(()),
        }
    }
}
