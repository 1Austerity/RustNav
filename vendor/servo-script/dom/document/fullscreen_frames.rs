/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: pantalla completa en marcos de otro sitio.
//!
//! Un documento no puede tocar el elemento `<iframe>` que lo contiene si es de otro sitio,
//! porque vive en otro hilo. Los portales de juegos van siempre así. Aquí se guarda lo que
//! la página concede a cada marco y cómo avisar al hilo de cada lado.

use std::sync::LazyLock;

use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use servo_base::id::{BrowsingContextId, PipelineId};
use servo_url::{ImmutableOrigin, ServoUrl};
use style::Atom;

use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::root::DomRoot;
use crate::dom::document::document::{Document, LocalDescendantNavigablesIterator};
use crate::dom::element::element::Element;
use crate::dom::html::embedded_content::htmliframeelement::HTMLIFrameElement;
use crate::dom::node::NodeTraits;
use crate::event_loop::script_thread::ScriptThread;
use crate::realms::enter_auto_realm;
use crate::tasks::task_source::SendableTaskSource;
use js::context::JSContext;

/// A quién se concede la pantalla completa dentro de un marco.
/// <https://w3c.github.io/webappsec-permissions-policy/#iframe-allow-attribute>
#[derive(Default)]
struct Allowlist {
    everyone: bool,
    /// Se concedió a lo que indica `src`. Cuenta para los marcos aislados, cuyo origen es opaco.
    src: bool,
    origins: Vec<ImmutableOrigin>,
}

impl Allowlist {
    fn new(
        allow: Option<&str>,
        allowfullscreen: bool,
        parent: &ImmutableOrigin,
        src: &ImmutableOrigin,
    ) -> Self {
        let directive = allow.into_iter().flat_map(|allow| allow.split(';')).find_map(|directive| {
            let mut tokens = directive.split_ascii_whitespace();
            tokens
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case("fullscreen"))
                .then(|| tokens.collect::<Vec<_>>())
        });
        let mut list = Self::default();
        // Lo que diga `allow` manda sobre `allowfullscreen`.
        let Some(tokens) = directive else {
            list.everyone = allowfullscreen;
            list.origins.push(parent.clone());
            return list;
        };
        if tokens.is_empty() {
            list.src = true;
        }
        for token in tokens {
            if token == "*" {
                list.everyone = true;
            } else if token.eq_ignore_ascii_case("'src'") {
                list.src = true;
            } else if token.eq_ignore_ascii_case("'self'") {
                list.origins.push(parent.clone());
            } else if let Ok(url) = ServoUrl::parse(token) {
                list.origins.push(url.origin());
            }
        }
        if list.src {
            list.origins.push(src.clone());
        }
        list
    }

    fn allows(&self, origin: &ImmutableOrigin) -> bool {
        self.everyone || self.origins.contains(origin) || (self.src && !origin.is_tuple())
    }
}

struct Frame {
    allowlist: Allowlist,
    parent: PipelineId,
    parent_origin: ImmutableOrigin,
    /// `None` si el marco está directamente en la página principal.
    parent_context: Option<BrowsingContextId>,
    parent_tasks: SendableTaskSource,
    /// El documento de otro sitio que está a pantalla completa dentro del marco.
    fullscreen_child: Option<(PipelineId, SendableTaskSource)>,
}

static FRAMES: LazyLock<Mutex<FxHashMap<BrowsingContextId, Frame>>> = LazyLock::new(Default::default);

fn tasks_of(document: &Document) -> SendableTaskSource {
    document
        .owner_global()
        .task_manager()
        .dom_manipulation_task_source()
        .to_sendable()
}

/// Apunta, o pone al día, lo que la página concede a uno de sus marcos.
pub(crate) fn register(iframe: &HTMLIFrameElement) {
    let Some(context) = iframe.browsing_context_id() else {
        return;
    };
    let document = iframe.owner_document();
    let window = document.window();
    let element = iframe.upcast::<Element>();
    let attribute = |name: &str| {
        let name = html5ever::LocalName::from(name);
        element
            .has_attribute(&name)
            .then(|| element.get_string_attribute(&name).to_string())
    };
    let parent_origin = document.origin().immutable().clone();
    let src_origin = attribute("src")
        .filter(|_| attribute("srcdoc").is_none())
        .and_then(|src| document.encoding_parse_a_url(&src).ok())
        .filter(|url| url.scheme() != "about")
        .map_or_else(|| parent_origin.clone(), |url| url.origin());
    let allowlist = Allowlist::new(
        attribute("allow").as_deref(),
        attribute("allowfullscreen").is_some(),
        &parent_origin,
        &src_origin,
    );
    let mut frames = FRAMES.lock();
    // Las páginas que se cierran no quitan sus marcos uno a uno.
    frames.retain(|_, frame| !frame.parent_tasks.canceller.cancelled());
    let fullscreen_child = frames
        .remove(&context)
        .and_then(|frame| frame.fullscreen_child);
    frames.insert(
        context,
        Frame {
            allowlist,
            parent: document.pipeline_id(),
            parent_origin,
            parent_context: (!window.is_top_level())
                .then(|| window.window_proxy().browsing_context_id()),
            parent_tasks: tasks_of(&document),
            fullscreen_child,
        },
    );
}

pub(crate) fn unregister(context: BrowsingContextId) {
    FRAMES.lock().remove(&context);
}

/// El documento de un marco solo puede si se lo conceden todas las páginas que lo contienen.
pub(crate) fn is_allowed(document: &Document) -> bool {
    let frames = FRAMES.lock();
    let mut context = document.window().window_proxy().browsing_context_id();
    let mut origin = document.origin().immutable().clone();
    for _ in 0..frames.len() {
        let Some(frame) = frames.get(&context) else {
            return false;
        };
        if !frame.allowlist.allows(&origin) {
            return false;
        }
        let Some(parent) = frame.parent_context else {
            return true;
        };
        context = parent;
        origin = frame.parent_origin.clone();
    }
    false
}

/// El marco que contiene a `document`, si es de una página de otro sitio.
fn cross_origin_container(document: &Document) -> Option<BrowsingContextId> {
    let window = document.window();
    if window.is_top_level() {
        return None;
    }
    let window_proxy = window.window_proxy();
    window_proxy
        .frame_element()
        .is_none()
        .then(|| window_proxy.browsing_context_id())
}

/// Pasos 11 a 13 de <https://fullscreen.spec.whatwg.org/#dom-element-requestfullscreen>, que
/// siguen en el hilo de la página contenedora cuando es de otro sitio.
pub(crate) fn enter_with_containers(
    cx: &mut JSContext,
    first: DomRoot<Element>,
    requested_by_first: bool,
) {
    let mut elements = vec![first];
    while let Some(container) = elements.last().and_then(|last| {
        last.owner_document()
            .window()
            .window_proxy()
            .frame_element()
            .map(DomRoot::from_ref)
    }) {
        elements.push(container);
    }
    let outermost = elements.last().map(|element| element.owner_document());

    for (index, element) in elements.into_iter().enumerate() {
        let document = element.owner_document();
        if document.overlay_handler().fullscreen_element().as_ref() == Some(&element) {
            continue;
        }
        if index == 0 &&
            requested_by_first &&
            let Some(iframe) = element.downcast::<HTMLIFrameElement>()
        {
            iframe.set_iframe_fullscreen_flag(true);
        }
        document
            .overlay_handler()
            .fullscreen_an_element(cx, &element);
        document
            .overlay_handler()
            .append_to_list_of_pending_fullscreen_events(
                cx.no_gc(),
                Atom::from("fullscreenchange"),
                &element,
            );
    }

    let Some(document) = outermost else {
        return;
    };
    let Some(context) = cross_origin_container(&document) else {
        return;
    };
    let child = (document.pipeline_id(), tasks_of(&document));
    if let Some(frame) = FRAMES.lock().get_mut(&context) {
        frame.fullscreen_child = Some(child);
        let parent = frame.parent;
        frame
            .parent_tasks
            .queue(task!(fullscreen_the_container: move |cx| {
                let Some(iframe) = ScriptThread::find_document(parent)
                    .filter(|document| document.overlay_handler().is_allowed_to_use_fullscreen())
                    .and_then(|document| document.iframes().element(context))
                else {
                    return;
                };
                enter_with_containers(cx, DomRoot::upcast(iframe), false);
            }));
    }
}

/// `document` deja la pantalla completa: si lo contiene una página de otro sitio, también ella.
pub(crate) fn exit_container(document: &Document) {
    let Some(context) = cross_origin_container(document) else {
        return;
    };
    if let Some(frame) = FRAMES.lock().get_mut(&context) {
        // Ya está saliendo por su cuenta; no hace falta que se lo devuelvan.
        frame.fullscreen_child = None;
        let parent = frame.parent;
        frame
            .parent_tasks
            .queue(task!(unfullscreen_the_container: move |cx| {
                let Some(document) = ScriptThread::find_document(parent) else {
                    return;
                };
                let is_shown = document
                    .iframes()
                    .element(context)
                    .filter(|iframe| !iframe.iframe_fullscreen_flag())
                    .is_some_and(|iframe| {
                        document.overlay_handler().fullscreen_element() ==
                            Some(DomRoot::upcast(iframe))
                    });
                if is_shown {
                    let mut realm = enter_auto_realm(cx, &*document);
                    document.overlay_handler().exit_fullscreen(&mut realm);
                }
            }));
    }
}

/// Un marco deja la pantalla completa: también lo que haya dentro, si es de otro sitio.
pub(crate) fn exit_contents(iframe: &HTMLIFrameElement) {
    let Some(context) = iframe.browsing_context_id() else {
        return;
    };
    let child = FRAMES
        .lock()
        .get_mut(&context)
        .and_then(|frame| frame.fullscreen_child.take());
    let Some((pipeline_id, tasks)) = child else {
        return;
    };
    tasks.queue(task!(unfullscreen_the_contents: move |cx| {
        let Some(document) = ScriptThread::find_document(pipeline_id) else {
            return;
        };
        let mut documents = vec![document.clone()];
        documents.extend(LocalDescendantNavigablesIterator::new(&document));
        for document in documents {
            let Some(element) = document.overlay_handler().fullscreen_element() else {
                continue;
            };
            document
                .overlay_handler()
                .append_to_list_of_pending_fullscreen_events(
                    cx.no_gc(),
                    Atom::from("fullscreenchange"),
                    &element,
                );
            document.overlay_handler().unfullscreen_a_document(cx.no_gc());
        }
    }));
}
