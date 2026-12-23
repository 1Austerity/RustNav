/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: la prioridad y la señal que hereda lo que sigue a una tarea.

use std::cell::Cell;
use std::marker::PhantomData;
use std::ptr;

use dom_struct::dom_struct;
use js::context::JSContext;
use script_bindings::reflector::{Reflector, reflect_dom_object};

use crate::dom::abortsignal::AbortSignal;
use crate::dom::bindings::codegen::Bindings::SchedulerBinding::TaskPriority;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::scheduler::Scheduler;
use crate::dom::tasksignal::TaskSignal;

/// <https://wicg.github.io/scheduling-apis/#scheduling-state>
///
/// Lo que `scheduler.yield()` hereda de la tarea en la que está, también a través de promesas.
#[dom_struct]
pub(crate) struct SchedulingState {
    reflector_: Reflector,
    /// El estado solo vale para los `yield()` del mismo `scheduler`.
    scheduler: Dom<Scheduler>,
    /// <https://wicg.github.io/scheduling-apis/#scheduling-state-abort-source>
    abort_source: Option<Dom<AbortSignal>>,
    /// <https://wicg.github.io/scheduling-apis/#scheduling-state-priority-source>
    priority: TaskPriority,
    priority_source: Option<Dom<TaskSignal>>,
}

thread_local! {
    /// El estado de lo que se está ejecutando en este hilo. Lo mantiene vivo quien tiene el
    /// [`SchedulingStateScope`].
    static CURRENT: Cell<*const SchedulingState> = const { Cell::new(ptr::null()) };
}

impl SchedulingState {
    pub(crate) fn new(
        cx: &mut JSContext,
        scheduler: &Scheduler,
        abort_source: Option<&AbortSignal>,
        priority: TaskPriority,
        priority_source: Option<&TaskSignal>,
    ) -> DomRoot<SchedulingState> {
        reflect_dom_object(
            cx,
            Box::new(SchedulingState {
                reflector_: Reflector::new(),
                scheduler: Dom::from_ref(scheduler),
                abort_source: abort_source.map(Dom::from_ref),
                priority,
                priority_source: priority_source.map(Dom::from_ref),
            }),
            &*scheduler.global(),
        )
    }

    /// El estado de lo que se está ejecutando ahora en este hilo.
    #[expect(unsafe_code)]
    pub(crate) fn current() -> Option<DomRoot<SchedulingState>> {
        let current = CURRENT.get();
        if current.is_null() {
            return None;
        }
        // SAFETY: solo lo pone `enter`, y el `SchedulingStateScope` que devuelve no puede vivir más
        // que la raíz de la que sale, y al acabar vuelve a poner el anterior.
        Some(DomRoot::from_ref(unsafe { &*current }))
    }

    /// Hace que `state` sea el estado actual mientras viva lo que devuelve.
    pub(crate) fn enter(state: Option<&SchedulingState>) -> SchedulingStateScope<'_> {
        SchedulingStateScope {
            previous: CURRENT.replace(state.map_or(ptr::null(), ptr::from_ref)),
            state: PhantomData,
        }
    }

    pub(crate) fn belongs_to(&self, scheduler: &Scheduler) -> bool {
        ptr::eq(&*self.scheduler, scheduler)
    }

    pub(crate) fn abort_source(&self) -> Option<&AbortSignal> {
        self.abort_source.as_deref()
    }

    pub(crate) fn priority(&self) -> TaskPriority {
        self.priority
    }

    pub(crate) fn priority_source(&self) -> Option<&TaskSignal> {
        self.priority_source.as_deref()
    }
}

#[must_use]
pub(crate) struct SchedulingStateScope<'state> {
    previous: *const SchedulingState,
    state: PhantomData<&'state SchedulingState>,
}

impl Drop for SchedulingStateScope<'_> {
    fn drop(&mut self) {
        CURRENT.set(self.previous);
    }
}
