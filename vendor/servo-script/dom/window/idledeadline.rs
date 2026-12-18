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
use crate::dom::bindings::num::Finite;
use crate::dom::bindings::root::DomRoot;
use crate::dom::globalscope::GlobalScope;

/// Lo que se espera antes de dar por ocioso el hilo. Lo que ya estuviera en la cola pasa antes.
pub(crate) const IDLE_DELAY: Duration = Duration::from_millis(4);
/// El tiempo que se ofrece a cada llamada, algo menos que un fotograma.
const IDLE_PERIOD: Duration = Duration::from_millis(12);

#[dom_struct]
pub(crate) struct IdleDeadline {
    reflector_: Reflector,
    deadline: Instant,
}

impl IdleDeadline {
    fn new(cx: &mut JSContext, global: &GlobalScope) -> DomRoot<IdleDeadline> {
        reflect_dom_object(
            cx,
            Box::new(IdleDeadline {
                reflector_: Reflector::new(),
                deadline: Instant::now() + IDLE_PERIOD,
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
        false
    }
}

/// Una llamada pendiente de `requestIdleCallback`.
#[derive(JSTraceable, MallocSizeOf)]
pub(crate) struct IdleCallback {
    pub(crate) callback: TracedCallback<IdleRequestCallback>,
}

impl IdleCallback {
    pub(crate) fn invoke(self, cx: &mut JSContext, global: &GlobalScope) {
        let deadline = IdleDeadline::new(cx, global);
        let _ = self
            .callback
            .Call__(cx, &deadline, ExceptionHandling::Report);
    }
}
