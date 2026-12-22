/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/requestidlecallback/>.

use std::time::{Duration, Instant};

use dom_struct::dom_struct;
use js::context::JSContext;
use script_bindings::reflector::{Reflector, reflect_dom_object};

use crate::dom::bindings::callback::{ExceptionHandling, TracedCallback};
use crate::dom::bindings::codegen::Bindings::IdleDeadlineBinding::{
    IdleDeadlineMethods, IdleRequestCallback,
};
use crate::dom::bindings::codegen::Bindings::SchedulerBinding::TaskPriority;
use crate::dom::bindings::num::Finite;
use crate::dom::bindings::root::DomRoot;
use crate::dom::globalscope::GlobalScope;
use crate::dom::schedulingstate::SchedulingState;

/// Lo que se espera antes de dar por ocioso el hilo. Lo que ya estuviera en la cola pasa antes.
pub(crate) const IDLE_DELAY: Duration = Duration::from_millis(4);
/// El tiempo que se ofrece a cada llamada, algo menos que un fotograma.
const IDLE_PERIOD: Duration = Duration::from_millis(12);
/// Con más retraso que este (lo que dan de sí los temporizadores del sistema), el hilo no estaba
/// ocioso: tenía otras cosas que hacer.
const BUSY_DELAY: Duration = Duration::from_millis(25);
/// Las veces seguidas que hay que encontrar el hilo sin retraso después de haberlo visto ocupado.
const CHECKS_AFTER_BUSY: u8 = 3;
/// Lo más que se espera a que el hilo esté ocioso, aunque la página no haya puesto límite.
const MAX_WAIT: Duration = Duration::from_secs(1);

#[dom_struct]
pub(crate) struct IdleDeadline {
    reflector_: Reflector,
    deadline: Instant,
    did_timeout: bool,
}

impl IdleDeadline {
    fn new(cx: &mut JSContext, global: &GlobalScope, did_timeout: bool) -> DomRoot<IdleDeadline> {
        let period = if did_timeout {
            Duration::ZERO
        } else {
            IDLE_PERIOD
        };
        reflect_dom_object(
            cx,
            Box::new(IdleDeadline {
                reflector_: Reflector::new(),
                deadline: Instant::now() + period,
                did_timeout,
            }),
            global,
        )
    }
}

impl IdleDeadlineMethods<crate::DomTypeHolder> for IdleDeadline {
    /// <https://w3c.github.io/requestidlecallback/#the-timeremaining-method>
    fn TimeRemaining(&self) -> Finite<f64> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        Finite::wrap(remaining.as_secs_f64() * 1000.)
    }

    /// <https://w3c.github.io/requestidlecallback/#the-didtimeout-attribute>
    fn DidTimeout(&self) -> bool {
        self.did_timeout
    }
}

/// Una llamada pendiente de `requestIdleCallback`.
#[derive(JSTraceable, MallocSizeOf)]
pub(crate) struct IdleCallback {
    callback: TracedCallback<IdleRequestCallback>,
    requested_at: Instant,
    /// Lo que la página está dispuesta a esperar.
    timeout: Option<Duration>,
    did_timeout: bool,
    /// Si encontró el hilo ocupado, cuántas veces más ha de encontrarlo sin retraso para darlo
    /// por ocioso.
    checks_left: u8,
}

impl IdleCallback {
    pub(crate) fn new(
        callback: TracedCallback<IdleRequestCallback>,
        requested_at: Instant,
        timeout: Option<u32>,
    ) -> Self {
        Self {
            callback,
            requested_at,
            timeout: timeout
                .filter(|timeout| *timeout > 0)
                .map(|timeout| Duration::from_millis(timeout.into())),
            did_timeout: false,
            checks_left: 0,
        }
    }

    pub(crate) fn did_timeout(&self) -> bool {
        self.did_timeout
    }

    /// Le toca, con `delay` de retraso. Dice si tiene que esperar a que el hilo esté ocioso.
    /// `has_more_work`: hay temporizadores que tocan ya. Solo cuenta si el hilo venía ocupado, y
    /// unas pocas veces; si no, un temporizador muy seguido y ligero retrasaría la llamada.
    pub(crate) fn must_wait(&mut self, now: Instant, delay: Duration, has_more_work: bool) -> bool {
        self.checks_left = if delay >= BUSY_DELAY {
            CHECKS_AFTER_BUSY
        } else if has_more_work {
            self.checks_left.saturating_sub(1)
        } else {
            0
        };
        if self.checks_left == 0 {
            return false;
        }
        let waited = now.saturating_duration_since(self.requested_at);
        self.did_timeout = self.timeout.is_some_and(|timeout| waited >= timeout);
        !self.did_timeout && waited < MAX_WAIT
    }

    pub(crate) fn invoke(self, cx: &mut JSContext, global: &GlobalScope) {
        let deadline = IdleDeadline::new(cx, global, self.did_timeout);
        // <https://wicg.github.io/scheduling-apis/#sec-patches-invoke-idle-callbacks>
        let scheduler = global.ensure_scheduler(cx);
        let state = SchedulingState::new(cx, &scheduler, None, TaskPriority::Background, None);
        let _scope = SchedulingState::enter(Some(&state));
        let _ = self
            .callback
            .Call__(cx, &deadline, ExceptionHandling::Report);
    }
}
