/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;

use dom_struct::dom_struct;
use euclid::Vector2D;
use js::context::JSContext;
use js::jsapi::Heap;
use js::jsval::{JSVal, NullValue, UndefinedValue};
use js::rust::{HandleValue, MutableHandleValue};
use net_traits::CoreResourceMsg;
use profile_traits::generic_channel;
use rustc_hash::FxHashMap;
use script_bindings::reflector::{Reflector, reflect_dom_object};
use servo_base::generic_channel::GenericSend;
use servo_base::id::HistoryStateId;
use servo_constellation_traits::{
    HistoryTraversalSource, NavigationHistoryBehavior, ScriptToConstellationMessage, SessionHistoryTraversalRequest,
    StructuredSerializedData, TraversalDirection,
};
use servo_url::ServoUrl;
use webrender_api::units::LayoutPixel;

use crate::dom::bindings::codegen::Bindings::HistoryBinding::{
    HistoryMethods, ScrollRestoration,
};
use crate::dom::bindings::codegen::Bindings::LocationBinding::Location_Binding::LocationMethods;
use crate::dom::bindings::codegen::Bindings::WindowBinding::{ScrollBehavior, WindowMethods};
use crate::dom::bindings::error::{Error, ErrorResult, Fallible};
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{AsHandleValue, Dom, DomRoot};
use crate::dom::bindings::str::{DOMString, USVString};
use crate::dom::bindings::structuredclone;
use crate::dom::eventtarget::EventTarget;
use crate::dom::popstateevent::PopStateEvent;
use crate::dom::window::Window;

enum PushOrReplace {
    Push,
    Replace,
}

/// <https://html.spec.whatwg.org/multipage/#the-history-interface>
#[dom_struct]
pub(crate) struct History {
    reflector_: Reflector,
    window: Dom<Window>,
    #[ignore_malloc_size_of = "mozjs"]
    state: Heap<JSVal>,
    #[no_trace]
    state_id: Cell<Option<HistoryStateId>>,
    /// Cambio local de Oxido: lo que piden las entradas de esta página al volver a ellas.
    /// <https://html.spec.whatwg.org/multipage/#she-scroll-restoration-mode>
    scroll_restoration: Cell<ScrollRestoration>,
    /// Cambio local de Oxido: dónde estaba la página al dejar cada entrada.
    /// <https://html.spec.whatwg.org/multipage/#she-scroll-position>
    #[no_trace]
    #[ignore_malloc_size_of = "Pequeño"]
    scroll_positions: RefCell<
        FxHashMap<Option<HistoryStateId>, (ScrollRestoration, Vector2D<f32, LayoutPixel>)>,
    >,
}

impl History {
    pub(crate) fn new_inherited(window: &Window) -> History {
        History {
            reflector_: Reflector::new(),
            window: Dom::from_ref(window),
            state: Heap::default(),
            state_id: Cell::new(None),
            scroll_restoration: Cell::new(ScrollRestoration::Auto),
            scroll_positions: RefCell::new(FxHashMap::default()),
        }
    }

    pub(crate) fn new(cx: &mut JSContext, window: &Window) -> DomRoot<History> {
        let dom_root = reflect_dom_object(cx, Box::new(History::new_inherited(window)), window);
        dom_root.state.set(NullValue());
        dom_root
    }
}

impl History {
    fn traverse_history(&self, direction: TraversalDirection) -> ErrorResult {
        if !self.window.Document().is_fully_active() {
            return Err(Error::Security(Some("Document is not fully active".into())));
        }
        let _ = self
            .window
            .as_global_scope()
            .script_to_constellation_chan()
            .send(ScriptToConstellationMessage::TraverseHistory(
                SessionHistoryTraversalRequest::new(
                    self.window.webview_id(),
                    direction,
                    HistoryTraversalSource::Script,
                ),
            ));
        Ok(())
    }

    /// <https://html.spec.whatwg.org/multipage/#history-traversal>
    /// Steps 5-16
    pub(crate) fn activate_state(
        &self,
        cx: &mut JSContext,
        state_id: Option<HistoryStateId>,
        url: ServoUrl,
    ) {
        self.save_scroll_position();

        // Steps 5
        let document = self.window.Document();
        let old_url = document.url();
        document.set_url(url.clone());

        // Step 11
        self.state_id.set(state_id);
        let scroll_position = self.scroll_positions.borrow().get(&state_id).copied();
        if let Some((scroll_restoration, _)) = scroll_position {
            self.scroll_restoration.set(scroll_restoration);
        }
        let serialized_data = match state_id {
            Some(state_id) => {
                let (tx, rx) =
                    generic_channel::channel(self.global().time_profiler_chan().clone()).unwrap();
                let _ = self
                    .window
                    .as_global_scope()
                    .resource_threads()
                    .send(CoreResourceMsg::GetHistoryState(state_id, tx));
                rx.recv().unwrap()
            },
            None => None,
        };

        match serialized_data {
            Some(data) => {
                rooted!(&in(cx) let mut state = UndefinedValue());
                let is_read = postcard::from_bytes::<StructuredSerializedData>(&data).is_ok_and(|data| {
                    let global = self.window.as_global_scope();
                    structuredclone::read(cx, global, data, state.handle_mut()).is_ok()
                });
                if !is_read {
                    warn!("Error reading structuredclone data");
                }
                self.state.set(state.get());
            },
            None => {
                self.state.set(NullValue());
            },
        }

        // Cambio local de Oxido: `popstate` avisa siempre que cambia la entrada, aunque su estado sea
        // el mismo, y después la página vuelve a donde estaba.
        // <https://html.spec.whatwg.org/multipage/#restore-persisted-state>
        document.update_document_for_history_step_application(cx, &old_url, &url);
        match scroll_position {
            _ if self.scroll_restoration.get() == ScrollRestoration::Manual => {
                document.update_target_element(cx, url.fragment());
            },
            Some((_, position)) => {
                document.update_target_element(cx, url.fragment());
                self.window
                    .scroll(cx, position.x, position.y, ScrollBehavior::Instant);
            },
            None => {
                if let Some(fragment) = url.fragment() {
                    document.scroll_to_the_fragment(cx, fragment);
                }
            },
        }
    }

    /// Cambio local de Oxido: recuerda dónde está la página, antes de pasar a otra entrada.
    /// <https://html.spec.whatwg.org/multipage/#save-persisted-state>
    pub(crate) fn save_scroll_position(&self) {
        let position = self
            .window
            .scroll_offset_query_with_external_scroll_id_no_reflow(
                self.window.pipeline_id().root_scroll_id(),
            );
        self.scroll_positions
            .borrow_mut()
            .insert(self.state_id.get(), (self.scroll_restoration.get(), position));
    }

    /// Cambio local de Oxido: la entrada que crea o sustituye un enlace a una parte de la página. Su
    /// estado es nulo.
    /// <https://html.spec.whatwg.org/multipage/#navigate-fragid>
    pub(crate) fn activate_fragment_entry(
        &self,
        url: &ServoUrl,
        history_handling: NavigationHistoryBehavior,
    ) {
        let state_id = HistoryStateId::new();
        self.state_id.set(Some(state_id));
        self.state.set(NullValue());
        self.window.send_to_constellation(match history_handling {
            NavigationHistoryBehavior::Replace => {
                ScriptToConstellationMessage::ReplaceHistoryState(state_id, url.clone())
            },
            _ => ScriptToConstellationMessage::PushHistoryState(state_id, url.clone()),
        });
    }

    /// Cambio local de Oxido.
    /// <https://html.spec.whatwg.org/multipage/#update-document-for-history-step-application>
    /// Step 6.4.3
    pub(crate) fn fire_popstate(&self, cx: &mut JSContext) {
        PopStateEvent::dispatch_jsval(
            cx,
            self.window.upcast::<EventTarget>(),
            &self.window,
            self.state.as_handle_value(),
        );
    }

    pub(crate) fn remove_states(&self, states: Vec<HistoryStateId>) {
        self.scroll_positions
            .borrow_mut()
            .retain(|id, _| id.is_none_or(|id| !states.contains(&id)));
        let _ = self
            .window
            .as_global_scope()
            .resource_threads()
            .send(CoreResourceMsg::RemoveHistoryStates(states));
    }

    /// <https://html.spec.whatwg.org/multipage/#dom-history-pushstate>
    /// <https://html.spec.whatwg.org/multipage/#dom-history-replacestate>
    fn push_or_replace_state(
        &self,
        cx: &mut JSContext,
        data: HandleValue,
        _title: DOMString,
        url: Option<USVString>,
        push_or_replace: PushOrReplace,
    ) -> ErrorResult {
        // Step 1
        let document = self.window.Document();

        // Step 2
        if !document.is_fully_active() {
            return Err(Error::Security(Some("Document is not fully active".into())));
        }

        // TODO: Step 3 Optionally abort these steps
        // https://github.com/servo/servo/issues/19159

        // Step 4. Let serializedData be StructuredSerializeForStorage(data). Rethrow any exceptions.
        let serialized_data = structuredclone::write(cx, data, None)?;
        // Cambio local de Oxido: se guarda todo, también lo que va aparte (imágenes, archivos,
        // rectángulos). Con solo los bytes de JavaScript, al volver atrás se caía la página.
        let stored_data =
            postcard::to_stdvec(&serialized_data).map_err(|_| Error::DataClone(None))?;

        // Step 5. Let newURL be document's URL.
        let new_url: ServoUrl = match url {
            // Step 6. If url is not null or the empty string, then:
            Some(urlstring) => {
                let document_url = document.url();

                // Step 6.1 Set newURL to the result of encoding-parsing a URL given url,
                // relative to the relevant settings object of history.
                let Ok(url) = ServoUrl::parse_with_base(Some(&document_url), &urlstring.0) else {
                    // Step 6.2 If newURL is failure, then throw a "SecurityError" DOMException.
                    return Err(Error::Security(Some("Invalid target URL".into())));
                };

                // Step 6.3 If document cannot have its URL rewritten to newURL,
                // then throw a "SecurityError" DOMException.
                if !Self::can_have_url_rewritten(&document_url, &url) {
                    return Err(Error::Security(Some(
                        "Document cannot have URL rewritten".into(),
                    )));
                }

                url
            },
            None => document.url(),
        };

        // Step 8
        let state_id = match push_or_replace {
            PushOrReplace::Push => {
                self.save_scroll_position();
                let state_id = HistoryStateId::new();
                self.state_id.set(Some(state_id));
                let msg = ScriptToConstellationMessage::PushHistoryState(state_id, new_url.clone());
                let _ = self
                    .window
                    .as_global_scope()
                    .script_to_constellation_chan()
                    .send(msg);
                state_id
            },
            PushOrReplace::Replace => {
                let state_id = match self.state_id.get() {
                    Some(state_id) => state_id,
                    None => {
                        let state_id = HistoryStateId::new();
                        self.state_id.set(Some(state_id));
                        state_id
                    },
                };
                let msg =
                    ScriptToConstellationMessage::ReplaceHistoryState(state_id, new_url.clone());
                let _ = self
                    .window
                    .as_global_scope()
                    .script_to_constellation_chan()
                    .send(msg);
                state_id
            },
        };

        let _ = self.window.as_global_scope().resource_threads().send(
            CoreResourceMsg::SetHistoryState(state_id, stored_data),
        );

        // TODO: Step 9 Update current entry to represent a GET request
        // https://github.com/servo/servo/issues/19156

        // Step 10
        document.set_url(new_url);

        // Step 11
        rooted!(&in(cx) let mut state = UndefinedValue());
        if structuredclone::read(
            cx,
            self.window.as_global_scope(),
            serialized_data,
            state.handle_mut(),
        )
        .is_err()
        {
            warn!("Error reading structuredclone data");
        }

        // Step 12
        self.state.set(state.get());

        // TODO: Step 13 Update Document's latest entry to current entry
        // https://github.com/servo/servo/issues/19158

        Ok(())
    }

    /// <https://html.spec.whatwg.org/multipage/#can-have-its-url-rewritten>
    /// Step 2-6
    fn can_have_url_rewritten(document_url: &ServoUrl, target_url: &ServoUrl) -> bool {
        // Step 2. If targetURL and documentURL differ in their scheme, username,
        // password, host, or port components, then return false.
        if target_url.scheme() != document_url.scheme() ||
            target_url.username() != document_url.username() ||
            target_url.password() != document_url.password() ||
            target_url.host() != document_url.host() ||
            target_url.port() != document_url.port()
        {
            return false;
        }

        // Step 3. If targetURL's scheme is an HTTP(S) scheme, then return true.
        if target_url.scheme() == "http" || target_url.scheme() == "https" {
            return true;
        }

        // Step 4. If targetURL's scheme is "file", then:
        if target_url.scheme() == "file" {
            // Step 4.1 If targetURL and documentURL differ in their path component, then return false.
            // Step 4.2 Return true.
            return target_url.path() == document_url.path();
        }

        // Step 5. If targetURL and documentURL differ in their path component
        // or query components, then return false.
        if target_url.path() != document_url.path() || target_url.query() != document_url.query() {
            return false;
        }

        // Step 6. Return true.
        true
    }
}

impl HistoryMethods<crate::DomTypeHolder> for History {
    /// <https://html.spec.whatwg.org/multipage/#dom-history-scroll-restoration>
    fn GetScrollRestoration(&self) -> Fallible<ScrollRestoration> {
        if !self.window.Document().is_fully_active() {
            return Err(Error::Security(Some("Document is not fully active".into())));
        }
        Ok(self.scroll_restoration.get())
    }

    /// <https://html.spec.whatwg.org/multipage/#dom-history-scroll-restoration>
    fn SetScrollRestoration(&self, value: ScrollRestoration) -> ErrorResult {
        if !self.window.Document().is_fully_active() {
            return Err(Error::Security(Some("Document is not fully active".into())));
        }
        self.scroll_restoration.set(value);
        Ok(())
    }

    /// <https://html.spec.whatwg.org/multipage/#dom-history-state>
    fn GetState(&self, _cx: &mut JSContext, mut retval: MutableHandleValue) -> Fallible<()> {
        if !self.window.Document().is_fully_active() {
            return Err(Error::Security(Some("Document is not fully active".into())));
        }
        retval.set(self.state.get());
        Ok(())
    }

    /// <https://html.spec.whatwg.org/multipage/#dom-history-length>
    fn GetLength(&self) -> Fallible<u32> {
        if !self.window.Document().is_fully_active() {
            return Err(Error::Security(Some("Document is not fully active".into())));
        }

        let Some((sender, recv)) =
            generic_channel::channel(self.global().time_profiler_chan().clone())
        else {
            return Err(Error::InvalidState(Some(
                "Failed to create channel to get session history length".into(),
            )));
        };

        let msg = ScriptToConstellationMessage::JointSessionHistoryLength(sender);

        self.window
            .as_global_scope()
            .script_to_constellation_chan()
            .send(msg)
            .map_err(|_| {
                Error::InvalidState(Some("Failed to send session history length request".into()))
            })?;

        recv.recv().map_err(|_| {
            Error::InvalidState(Some("Failed to receive session history length".into()))
        })
    }

    /// <https://html.spec.whatwg.org/multipage/#dom-history-go>
    fn Go(&self, cx: &mut JSContext, delta: i32) -> ErrorResult {
        let direction = match delta.cmp(&0) {
            Ordering::Greater => TraversalDirection::Forward(delta as usize),
            Ordering::Less => TraversalDirection::Back(-delta as usize),
            Ordering::Equal => return self.window.Location(cx).Reload(cx),
        };

        self.traverse_history(direction)
    }

    /// <https://html.spec.whatwg.org/multipage/#dom-history-back>
    fn Back(&self) -> ErrorResult {
        self.traverse_history(TraversalDirection::Back(1))
    }

    /// <https://html.spec.whatwg.org/multipage/#dom-history-forward>
    fn Forward(&self) -> ErrorResult {
        self.traverse_history(TraversalDirection::Forward(1))
    }

    /// <https://html.spec.whatwg.org/multipage/#dom-history-pushstate>
    fn PushState(
        &self,
        cx: &mut JSContext,
        data: HandleValue,
        title: DOMString,
        url: Option<USVString>,
    ) -> ErrorResult {
        self.push_or_replace_state(cx, data, title, url, PushOrReplace::Push)
    }

    /// <https://html.spec.whatwg.org/multipage/#dom-history-replacestate>
    fn ReplaceState(
        &self,
        cx: &mut JSContext,
        data: HandleValue,
        title: DOMString,
        url: Option<USVString>,
    ) -> ErrorResult {
        self.push_or_replace_state(cx, data, title, url, PushOrReplace::Replace)
    }
}
