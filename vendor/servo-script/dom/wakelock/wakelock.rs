/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use dom_struct::dom_struct;
use embedder_traits::{AllowOrDeny, EmbedderMsg};
use js::context::JSContext;
use js::realm::CurrentRealm;
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::{Reflector, reflect_dom_object};
use servo_constellation_traits::ScriptToConstellationMessage;

use crate::conversions::Convert;
use crate::dom::bindings::codegen::Bindings::DocumentBinding::{
    DocumentMethods, DocumentVisibilityState,
};
use crate::dom::bindings::codegen::Bindings::PermissionStatusBinding::PermissionName;
use crate::dom::bindings::codegen::Bindings::WakeLockBinding::{
    WakeLockMethods, WakeLockSentinelMethods, WakeLockType,
};
use crate::dom::bindings::codegen::Bindings::WindowBinding::WindowMethods;
use crate::dom::bindings::error::Error;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::document::Document;
use crate::dom::globalscope::GlobalScope;
use crate::dom::promise::{Promise, RootedPromise};
use crate::dom::wakelock::wakelocksentinel::WakeLockSentinel;
use crate::routed_promise::{RoutedPromiseListener, callback_promise};

/// <https://w3c.github.io/screen-wake-lock/#the-wakelock-interface>
#[dom_struct]
pub(crate) struct WakeLock {
    reflector_: Reflector,
    /// <https://w3c.github.io/screen-wake-lock/#dfn-activelocks>
    /// Cambio local de Oxido: para soltarlos al ocultar la página y avisar a quien los tiene.
    active_locks: DomRefCell<Vec<Dom<WakeLockSentinel>>>,
}

impl WakeLock {
    pub(crate) fn new_inherited() -> Self {
        Self {
            reflector_: Reflector::new(),
            active_locks: Default::default(),
        }
    }

    pub(crate) fn new(cx: &mut js::context::JSContext, global: &GlobalScope) -> DomRoot<Self> {
        reflect_dom_object(cx, Box::new(Self::new_inherited()), global)
    }

    /// Steps 1-3 of <https://w3c.github.io/screen-wake-lock/#the-request-method>, which step 8
    /// checks again once the permission is known.
    fn check_document(document: &Document) -> Result<(), Error> {
        let reason = if !document.allowed_to_use_feature(PermissionName::Screen_wake_lock) {
            "The requesting page is not fully active."
        } else if document.VisibilityState() == DocumentVisibilityState::Hidden {
            "The requesting page is not visible."
        } else {
            return Ok(());
        };
        Err(Error::NotAllowed(Some(format!(
            "Failed to execute 'request' on 'WakeLock': {reason}"
        ))))
    }

    fn acquire(&self, sentinel: &WakeLockSentinel) {
        if self.active_locks.borrow().is_empty() {
            self.global().as_window().send_to_constellation(
                ScriptToConstellationMessage::AcquireWakeLock(sentinel.Type().convert()),
            );
        }
        self.active_locks.borrow_mut().push(Dom::from_ref(sentinel));
    }

    /// Steps 1-3 of <https://w3c.github.io/screen-wake-lock/#release-wake-lock>
    pub(crate) fn release(&self, sentinel: &WakeLockSentinel) {
        self.active_locks.borrow_mut().retain(|lock| &**lock != sentinel);
        if self.active_locks.borrow().is_empty() {
            self.global().as_window().send_to_constellation(
                ScriptToConstellationMessage::ReleaseWakeLock(sentinel.Type().convert()),
            );
        }
    }

    /// <https://w3c.github.io/screen-wake-lock/#handling-document-loss-of-visibility>
    /// <https://w3c.github.io/screen-wake-lock/#handling-document-loss-of-full-activity>
    pub(crate) fn release_all(&self, cx: &mut JSContext) {
        let locks: Vec<_> = self.active_locks.borrow().iter().map(|lock| lock.as_rooted()).collect();
        for lock in locks {
            lock.release_wake_lock(cx);
        }
    }
}

impl WakeLockMethods<crate::DomTypeHolder> for WakeLock {
    /// <https://w3c.github.io/screen-wake-lock/#the-request-method>
    fn Request(&self, cx: &mut CurrentRealm, type_: WakeLockType) -> RootedPromise {
        let global = GlobalScope::from_current_realm(cx);
        let promise = Promise::new_in_realm(cx);

        // Step 1. Let document be this's relevant global object's associated Document.
        let document = global.as_window().Document();

        // Steps 2-3. If document is not allowed to use the feature, is not fully active or is
        // hidden, reject with NotAllowedError.
        if let Err(error) = Self::check_document(&document) {
            promise.reject_error(cx, error);
            return promise;
        }

        // Step 4. Obtain permission for "screen-wake-lock".
        // <https://w3c.github.io/screen-wake-lock/#dfn-obtain-permission>
        let Some(webview_id) = global.webview_id() else {
            promise.reject_error(
                cx,
                Error::NotAllowed(Some("Unable to obtain WakeLock permission.".to_string())),
            );
            return promise;
        };

        let task_manager = global.task_manager();
        let task_source = task_manager.dom_manipulation_task_source();
        let callback = callback_promise(&promise, self, task_source);
        global.send_to_embedder(EmbedderMsg::RequestPermission(
            webview_id,
            embedder_traits::PermissionFeature::ScreenWakeLock(type_.convert()),
            callback,
        ));

        promise
    }
}

impl RoutedPromiseListener<crate::DomTypeHolder, AllowOrDeny> for WakeLock {
    /// <https://w3c.github.io/screen-wake-lock/#the-request-method>
    fn handle_response(&self, cx: &mut JSContext, response: AllowOrDeny, promise: &RootedPromise) {
        match response {
            // Step 7a. If permission is denied, reject with NotAllowedError.
            AllowOrDeny::Deny => {
                promise.reject_error(
                    cx,
                    Error::NotAllowed(Some(
                        "Failed to execute 'request' on 'WakeLock': Permission denied.".to_string(),
                    )),
                );
            },
            // Step 7b-7c. Acquire the lock and resolve with a WakeLockSentinel.
            AllowOrDeny::Allow => {
                let global = self.global();
                if let Err(error) = Self::check_document(&global.as_window().Document()) {
                    promise.reject_error(cx, error);
                    return;
                }
                let sentinel = WakeLockSentinel::new(cx, &global, self, WakeLockType::Screen);
                self.acquire(&sentinel);
                promise.resolve_native(cx, &sentinel);
            },
        }
    }
}

impl Convert<embedder_traits::WakeLockType> for WakeLockType {
    fn convert(self) -> embedder_traits::WakeLockType {
        match self {
            WakeLockType::Screen => embedder_traits::WakeLockType::Screen,
        }
    }
}
