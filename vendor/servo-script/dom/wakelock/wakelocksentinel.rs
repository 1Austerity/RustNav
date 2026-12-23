/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::cell::Cell;

use dom_struct::dom_struct;
use js::context::JSContext;
use js::realm::CurrentRealm;
use script_bindings::reflector::reflect_dom_object;
use stylo_atoms::Atom;

use crate::dom::bindings::codegen::Bindings::WakeLockBinding::{
    WakeLockSentinelMethods, WakeLockType,
};
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::eventtarget::EventTarget;
use crate::dom::globalscope::GlobalScope;
use crate::dom::promise::{Promise, RootedPromise};
use crate::dom::wakelock::WakeLock;

/// <https://w3c.github.io/screen-wake-lock/#the-wakelocksentinel-interface>
#[dom_struct]
pub(crate) struct WakeLockSentinel {
    eventtarget: EventTarget,
    // Cambio local de Oxido: `release()` y su aviso, que faltaban.
    wake_lock: Dom<WakeLock>,
    released: Cell<bool>,
    type_: WakeLockType,
}

impl WakeLockSentinel {
    fn new_inherited(wake_lock: &WakeLock, type_: WakeLockType) -> Self {
        Self {
            eventtarget: EventTarget::new_inherited(),
            wake_lock: Dom::from_ref(wake_lock),
            released: Cell::new(false),
            type_,
        }
    }

    pub(crate) fn new(
        cx: &mut js::context::JSContext,
        global: &GlobalScope,
        wake_lock: &WakeLock,
        type_: WakeLockType,
    ) -> DomRoot<Self> {
        reflect_dom_object(cx, Box::new(Self::new_inherited(wake_lock, type_)), global)
    }

    /// <https://w3c.github.io/screen-wake-lock/#release-wake-lock>
    pub(crate) fn release_wake_lock(&self, cx: &mut JSContext) {
        if self.released.replace(true) {
            return;
        }
        self.wake_lock.release(self);
        self.upcast::<EventTarget>().fire_event(cx, Atom::from("release"));
    }
}

impl WakeLockSentinelMethods<crate::DomTypeHolder> for WakeLockSentinel {
    /// <https://w3c.github.io/screen-wake-lock/#dom-wakelocksentinel-released>
    fn Released(&self) -> bool {
        self.released.get()
    }

    /// <https://w3c.github.io/screen-wake-lock/#dom-wakelocksentinel-type>
    fn Type(&self) -> WakeLockType {
        self.type_
    }

    /// <https://w3c.github.io/screen-wake-lock/#the-release-method>
    fn Release(&self, cx: &mut CurrentRealm) -> RootedPromise {
        self.release_wake_lock(cx);
        let promise = Promise::new_in_realm(cx);
        promise.resolve_native(cx, &());
        promise
    }

    // <https://w3c.github.io/screen-wake-lock/#the-onrelease-attribute>
    event_handler!(release, GetOnrelease, SetOnrelease);
}
