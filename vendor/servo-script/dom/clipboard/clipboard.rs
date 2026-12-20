/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::str::FromStr;

use data_url::mime::Mime;
use dom_struct::dom_struct;
use embedder_traits::EmbedderMsg;
use js::context::JSContext;
use js::realm::CurrentRealm;
use js::rust::HandleValue as SafeHandleValue;
use script_bindings::reflector::reflect_dom_object;
use servo_constellation_traits::BlobImpl;

use super::clipboarditem::{ClipboardItem, Representation};
use crate::dom::bindings::codegen::Bindings::ClipboardBinding::{
    ClipboardMethods, PresentationStyle,
};
use crate::dom::bindings::conversions::{
    ConversionResult, FromJSValConvertible, StringificationBehavior,
};
use crate::dom::bindings::error::Error;
use crate::dom::bindings::refcounted::TrustedPromise;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::DomRoot;
use crate::dom::bindings::str::DOMString;
use crate::dom::blob::Blob;
use crate::dom::eventtarget::EventTarget;
use crate::dom::globalscope::GlobalScope;
use crate::dom::promise::{Promise, RootedPromise, TracedPromise};
use crate::dom::promisenativehandler::{Callback, PromiseNativeHandler};
use crate::dom::window::Window;
use crate::realms::enter_auto_realm;
use crate::routed_promise::{RoutedPromiseListener, callback_promise};

/// The fulfillment handler for the reacting to representationDataPromise part of
/// <https://w3c.github.io/clipboard-apis/#dom-clipboard-readtext>.
#[derive(Clone, JSTraceable, MallocSizeOf)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
struct RepresentationDataPromiseFulfillmentHandler {
    promise: TracedPromise,
}

impl js::gc::Rootable for RepresentationDataPromiseFulfillmentHandler {}

impl Callback for RepresentationDataPromiseFulfillmentHandler {
    /// The fulfillment case of Step 3.4.1.1.4.3 of
    /// <https://w3c.github.io/clipboard-apis/#dom-clipboard-readtext>.
    fn callback(&self, cx: &mut CurrentRealm, v: SafeHandleValue) {
        // If v is a DOMString, then follow the below steps:
        // Resolve p with v.
        // Return p.
        self.promise.resolve(cx, v);

        // NOTE: Since we ask text from arboard, v can't be a Blob
        // If v is a Blob, then follow the below steps:
        // Let string be the result of UTF-8 decoding v’s underlying byte sequence.
        // Resolve p with string.
        // Return p.
    }
}

/// The rejection handler for the reacting to representationDataPromise part of
/// <https://w3c.github.io/clipboard-apis/#dom-clipboard-readtext>.
#[derive(Clone, JSTraceable, MallocSizeOf)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
struct RepresentationDataPromiseRejectionHandler {
    promise: TracedPromise,
}

impl js::gc::Rootable for RepresentationDataPromiseRejectionHandler {}

impl Callback for RepresentationDataPromiseRejectionHandler {
    /// The rejection case of Step 3.4.1.1.4.3 of
    /// <https://w3c.github.io/clipboard-apis/#dom-clipboard-readtext>.
    fn callback(&self, cx: &mut CurrentRealm, _v: SafeHandleValue) {
        // Reject p with "NotFoundError" DOMException in realm.
        // Return p.
        self.promise.reject_error(cx, Error::NotFound(None));
    }
}

/// Cambio local de Oxido: leer el portapapeles exige preguntar a la persona, y el motor no tiene
/// ese permiso. Hasta entonces se niega: suele llevar contraseñas y códigos.
const READ_ALLOWED: bool = false;

/// Cambio local de Oxido: escribe el texto de un `ClipboardItem` cuando está listo.
#[derive(Clone, JSTraceable, MallocSizeOf)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
struct WriteItemHandler {
    promise: TracedPromise,
    fulfilled: bool,
}

impl js::gc::Rootable for WriteItemHandler {}

impl Callback for WriteItemHandler {
    fn callback(&self, cx: &mut CurrentRealm, v: SafeHandleValue) {
        let text = if !self.fulfilled {
            None
        } else if v.get().is_string() {
            match DOMString::from_jsval(cx, v, StringificationBehavior::Default) {
                Ok(ConversionResult::Success(text)) => Some(String::from(text)),
                _ => None,
            }
        } else {
            DomRoot::<Blob>::from_jsval(cx, v, ())
                .ok()
                .and_then(|result| result.get_success_value().cloned())
                .and_then(|blob| blob.get_bytes().ok())
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        };
        let Some(text) = text else {
            self.promise.reject_error(cx, Error::NotAllowed(None));
            return;
        };
        let global = self.promise.global();
        let window = global.as_window();
        window.send_to_embedder(EmbedderMsg::SetClipboardText(window.webview_id(), text));
        self.promise.resolve_native(cx, &());
    }
}

#[dom_struct]
pub(crate) struct Clipboard {
    event_target: EventTarget,
}

impl Clipboard {
    fn new_inherited() -> Clipboard {
        Clipboard {
            event_target: EventTarget::new_inherited(),
        }
    }

    pub(crate) fn new(cx: &mut JSContext, global: &GlobalScope) -> DomRoot<Clipboard> {
        reflect_dom_object(cx, Box::new(Clipboard::new_inherited()), global)
    }
}

impl ClipboardMethods<crate::DomTypeHolder> for Clipboard {
    /// <https://w3c.github.io/clipboard-apis/#dom-clipboard-readtext>
    fn ReadText(&self, realm: &mut CurrentRealm) -> RootedPromise {
        // Step 1 Let realm be this's relevant realm.
        let global = self.global();

        // Step 2 Let p be a new promise in realm.
        let p = Promise::new_in_realm(realm);

        // Step 3 Run the following steps in parallel:

        // Step 3.1 Let r be the result of running check clipboard read permission.
        // Step 3.2 If r is false, then:
        // Step 3.2.1 Queue a global task on the permission task source, given realm’s global object,
        // to reject p with "NotAllowedError" DOMException in realm.
        // Step 3.2.2 Abort these steps.
        if !READ_ALLOWED {
            p.reject_error(realm, Error::NotAllowed(None));
            return p;
        }

        // Step 3.3 Let data be a copy of the system clipboard data.
        let window = global.as_window();
        let callback = callback_promise(&p, self, global.task_manager().clipboard_task_source());
        window.send_to_embedder(EmbedderMsg::GetClipboardText(window.webview_id(), callback));

        // Step 3.4 Queue a global task on the clipboard task source,
        // given realm’s global object, to perform the below steps:
        // NOTE: We queue the task inside route_promise and perform the steps inside handle_response

        p
    }

    /// <https://w3c.github.io/clipboard-apis/#dom-clipboard-write>
    ///
    /// Cambio local de Oxido: solo se guarda el texto; si no hay, se rechaza, como manda la norma
    /// con los tipos que no se admiten.
    fn Write(&self, realm: &mut CurrentRealm, data: Vec<DomRoot<ClipboardItem>>) -> RootedPromise {
        let global = self.global();
        let p = Promise::new_in_realm(realm);
        let text = match &*data {
            [item] if global.as_window().has_transient_activation() => item.data(realm, "text", "plain"),
            _ => None,
        };
        let Some(text) = text else {
            p.reject_error(realm, Error::NotAllowed(None));
            return p;
        };
        rooted!(&in(realm) let mut fulfilled = Some(WriteItemHandler {
            promise: p.to_traced(),
            fulfilled: true,
        }));
        rooted!(&in(realm) let mut rejected = Some(WriteItemHandler {
            promise: p.to_traced(),
            fulfilled: false,
        }));
        let handler = PromiseNativeHandler::new(
            realm,
            &global,
            fulfilled.take().map(|handler| Box::new(handler) as Box<dyn Callback>),
            rejected.take().map(|handler| Box::new(handler) as Box<dyn Callback>),
        );
        text.append_native_handler(realm, &handler);
        p
    }

    /// <https://w3c.github.io/clipboard-apis/#dom-clipboard-writetext>
    fn WriteText(&self, realm: &mut CurrentRealm, data: DOMString) -> RootedPromise {
        // Step 1 Let realm be this's relevant realm.
        let global = self.global();
        // Step 2 Let p be a new promise in realm.
        let p = Promise::new_in_realm(realm);

        // Step 3 Run the following steps in parallel:

        // Step 3.1 Let r be the result of running check clipboard write permission.
        // Step 3.2 If r is false, then:
        // Step 3.2.1 Queue a global task on the permission task source, given realm’s global object,
        // to reject p with "NotAllowedError" DOMException in realm.
        // Step 3.2.2 Abort these steps.
        // Cambio local de Oxido: solo tras una pulsación, o cualquier página cambiaría lo copiado.
        if !global.as_window().has_transient_activation() {
            p.reject_error(realm, Error::NotAllowed(None));
            return p;
        }

        let trusted_promise = TrustedPromise::from(&p);
        let bytes = Vec::from(data);

        // Step 3.3 Queue a global task on the clipboard task source,
        // given realm’s global object, to perform the below steps:
        global.task_manager().clipboard_task_source().queue(
            task!(write_to_system_clipboard: move |cx| {
                let promise = trusted_promise.root(cx);
                let global = promise.global();

                // Step 3.3.1 Let itemList be an empty sequence<Blob>.
                let mut item_list = Vec::new();

                // Step 3.3.2 Let textBlob be a new Blob created with: type attribute set to "text/plain;charset=utf-8",
                // and its underlying byte sequence set to the UTF-8 encoding of data.
                let text_blob = Blob::new(
                    cx,
                    &global,
                    BlobImpl::new_from_bytes(bytes, "text/plain;charset=utf-8".into()),
                );

                // Step 3.3.3 Add textBlob to itemList.
                item_list.push(text_blob);

                // Step 3.3.4 Let option be set to "unspecified".
                let option = PresentationStyle::Unspecified;

                // Step 3.3.5 Write blobs and option to the clipboard with itemList and option.
                write_blobs_and_option_to_the_clipboard(global.as_window(), item_list, option);

                // Step 3.3.6 Resolve p.
                promise.resolve_native(cx, &());
            }),
        );

        // Step 3.4 Return p.
        p
    }
}

impl RoutedPromiseListener<crate::DomTypeHolder, Result<String, String>> for Clipboard {
    fn handle_response(
        &self,
        cx: &mut js::context::JSContext,
        response: Result<String, String>,
        promise: &RootedPromise,
    ) {
        let global = self.global();
        let text = response.unwrap_or_default();

        // Step 3.4.1 For each systemClipboardItem in data:
        // Step 3.4.1.1 For each systemClipboardRepresentation in systemClipboardItem:
        // TODO: Arboard provide the first item that has a String representation

        // Step 3.4.1.1.1 Let mimeType be the result of running the
        // well-known mime type from os specific format algorithm given systemClipboardRepresentation’s name.
        // Note: This is done by arboard, so we just convert the format to a MIME
        let mime_type = Mime::from_str("text/plain").unwrap();

        // Step 3.4.1.1.2 If mimeType is null, continue this loop.
        // Note: Since the previous step is infallible, we don't need to handle this case

        // Step 3.4.1.1.3 Let representation be a new representation.
        rooted!(&in(cx) let representation = Representation {
            mime_type,
            is_custom: false,
            data: Promise::new_resolved(cx, &global, DOMString::from(text)).to_traced(),
        });

        // Step 3.4.1.1.4 If representation’s MIME type essence is "text/plain", then:

        // Step 3.4.1.1.4.1 Set representation’s MIME type to mimeType.
        // Note: Done when creating a new representation

        // Step 3.4.1.1.4.2 Let representationDataPromise be the representation’s data.
        // Step 3.4.1.1.4.3 React to representationDataPromise:
        rooted!(&in(cx) let mut fulfillment_handler = Some(RepresentationDataPromiseFulfillmentHandler {
            promise: promise.to_traced(),
        }));
        rooted!(&in(cx) let mut rejection_handler = Some(RepresentationDataPromiseRejectionHandler {
            promise: promise.to_traced(),
        }));
        let handler = PromiseNativeHandler::new(
            cx,
            &global,
            fulfillment_handler
                .take()
                .map(|handler| Box::new(handler) as Box<dyn Callback>),
            rejection_handler
                .take()
                .map(|handler| Box::new(handler) as Box<dyn Callback>),
        );
        let mut realm = enter_auto_realm(cx, &*global);
        let cx = &mut realm.current_realm();
        representation.data.append_native_handler(cx, &handler);

        // Step 3.4.2 Reject p with "NotFoundError" DOMException in realm.
        // Step 3.4.3 Return p.
        // NOTE: We follow the same behaviour of Gecko by doing nothing if no text is available instead of rejecting p
    }
}

/// <https://w3c.github.io/clipboard-apis/#write-blobs-and-option-to-the-clipboard>
fn write_blobs_and_option_to_the_clipboard(
    window: &Window,
    items: Vec<DomRoot<Blob>>,
    _presentation_style: PresentationStyle,
) {
    // TODO Step 1 Let webCustomFormats be a sequence<Blob>.

    // Step 2 For each item in items:
    for item in items {
        // TODO support more formats than just text/plain
        // Step 2.1 Let formatString be the result of running os specific well-known format given item’s type.

        // Step 2.2 If formatString is empty then follow the below steps:

        // Step 2.2.1 Let webCustomFormatString be the item’s type.
        // Step 2.2.2 Let webCustomFormat be an empty type.
        // Step 2.2.3 If webCustomFormatString starts with "web " prefix,
        // then remove the "web " prefix and store the remaining string in webMimeTypeString.
        // Step 2.2.4 Let webMimeType be the result of parsing a MIME type given webMimeTypeString.
        // Step 2.2.5 If webMimeType is failure, then abort all steps.
        // Step 2.2.6 Let webCustomFormat’s type's essence equal to webMimeType.
        // Step 2.2.7 Set item’s type to webCustomFormat.
        // Step 2.2.8 Append webCustomFormat to webCustomFormats.

        // Step 2.3 Let payload be the result of UTF-8 decoding item’s underlying byte sequence.
        // Step 2.4 Insert payload and presentationStyle into the system clipboard
        // using formatString as the native clipboard format.
        window.send_to_embedder(EmbedderMsg::SetClipboardText(
            window.webview_id(),
            String::from_utf8(
                item.get_bytes()
                    .expect("No bytes found for Blob created by caller"),
            )
            .expect("DOMString contained invalid bytes"),
        ));
    }

    // TODO Step 3 Write web custom formats given webCustomFormats.
    // Needs support to arbitrary formats inside arboard
}
