/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: pantalla completa en marcos de otro sitio.
//!
//! Un documento no puede tocar el elemento `<iframe>` que lo contiene si es de otro sitio,
//! porque vive en otro hilo o en otro proceso. Los portales de juegos van siempre así. Los dos
//! lados se avisan a través de Constellation.
//!
//! Aquí se guarda también dónde está cada marco, para colocar en la ventana el vídeo protegido
//! que haya dentro. Eso solo sirve si todas las páginas están en el mismo proceso, igual que el
//! resto del vídeo protegido.

use std::sync::LazyLock;

use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use script_traits::FrameFullscreenChange;
use servo_base::id::{BrowsingContextId, PipelineId};
use servo_constellation_traits::{FrameFullscreenRequest, ScriptToConstellationMessage};
use style::Atom;

use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::root::DomRoot;
use crate::dom::document::document::{Document, LocalDescendantNavigablesIterator};
use crate::dom::element::element::Element;
use crate::dom::html::embedded_content::htmliframeelement::HTMLIFrameElement;
use crate::dom::node::{Node, NodeTraits};
use crate::event_loop::script_thread::ScriptThread;
use crate::realms::enter_auto_realm;
use crate::tasks::task_source::SendableTaskSource;
use js::context::JSContext;

struct Frame {
    parent: PipelineId,
    /// `None` si el marco está directamente en la página principal.
    parent_context: Option<BrowsingContextId>,
    parent_tasks: SendableTaskSource,
    /// Esquina del contenido en la ventana de la página contenedora, en píxeles de la pantalla.
    corner: Option<(f32, f32)>,
}

static FRAMES: LazyLock<Mutex<FxHashMap<BrowsingContextId, Frame>>> = LazyLock::new(Default::default);

/// Apunta de quién es un marco nuevo.
pub(crate) fn register(iframe: &HTMLIFrameElement) {
    let Some(context) = iframe.browsing_context_id() else {
        return;
    };
    let document = iframe.owner_document();
    let window = document.window();
    let mut frames = FRAMES.lock();
    // Las páginas que se cierran no quitan sus marcos uno a uno.
    frames.retain(|_, frame| !frame.parent_tasks.canceller.cancelled());
    frames.insert(
        context,
        Frame {
            parent: document.pipeline_id(),
            parent_context: (!window.is_top_level())
                .then(|| window.window_proxy().browsing_context_id()),
            parent_tasks: document
                .owner_global()
                .task_manager()
                .dom_manipulation_task_source()
                .to_sendable(),
            corner: None,
        },
    );
}

/// Apunta dónde están los marcos de `document`, recién colocados.
pub(crate) fn place_children(cx: &mut JSContext, document: &Document) {
    let iframes: Vec<_> = document
        .iframes()
        .iter()
        .map(|iframe| DomRoot::from_ref(&*iframe))
        .collect();
    let scale = document.window().device_pixel_ratio().get();
    for iframe in iframes {
        let Some(context) = iframe.browsing_context_id() else {
            continue;
        };
        let corner = iframe.upcast::<Node>().content_box(cx).map(|content| {
            (
                content.origin.x.to_f32_px() * scale,
                content.origin.y.to_f32_px() * scale,
            )
        });
        if let Some(frame) = FRAMES.lock().get_mut(&context) {
            frame.corner = corner;
        }
    }
}

/// Dónde empieza `document` dentro de la página principal, en píxeles de la pantalla.
pub(crate) fn corner_of(document: &Document) -> Option<(f32, f32)> {
    let window = document.window();
    let (mut x, mut y) = (0., 0.);
    let mut context = (!window.is_top_level()).then(|| window.window_proxy().browsing_context_id());
    let frames = FRAMES.lock();
    while let Some(inner) = context {
        let frame = frames.get(&inner)?;
        let Some(corner) = frame.corner else {
            // Una página quieta no lo ha dicho aún: se le pregunta, y vale para la próxima vez.
            let parent = frame.parent;
            frame.parent_tasks.queue(task!(place_the_frames: move |cx| {
                if let Some(document) = ScriptThread::find_document(parent) {
                    place_children(cx, &document);
                }
            }));
            return None;
        };
        x += corner.0;
        y += corner.1;
        context = frame.parent_context;
    }
    Some((x, y))
}

pub(crate) fn unregister(context: BrowsingContextId) {
    FRAMES.lock().remove(&context);
}

/// Si la página que contiene a `document` es de otro sitio.
fn has_cross_origin_container(document: &Document) -> bool {
    let window = document.window();
    !window.is_top_level() && window.window_proxy().frame_element().is_none()
}

fn request(document: &Document, request: FrameFullscreenRequest) {
    document
        .window()
        .send_to_constellation(ScriptToConstellationMessage::FrameFullscreen(request));
}

/// Un documento del otro lado de un marco ha entrado o salido de la pantalla completa.
pub(crate) fn handle_change(
    cx: &mut JSContext,
    document: &Document,
    change: FrameFullscreenChange,
) {
    match change {
        FrameFullscreenChange::EnterContainer(context, contents) => {
            if let Some(iframe) = document
                .iframes()
                .element(context)
                .filter(|_| document.overlay_handler().is_allowed_to_use_fullscreen())
            {
                iframe.replace_fullscreen_contents(Some(contents));
                enter_with_containers(cx, DomRoot::upcast(iframe), false);
            }
        },
        FrameFullscreenChange::ExitContainer(context) => {
            let Some(iframe) = document.iframes().element(context) else {
                return;
            };
            // Ya está saliendo por su cuenta; no hace falta que se lo devuelvan.
            iframe.replace_fullscreen_contents(None);
            if !iframe.iframe_fullscreen_flag() &&
                document.overlay_handler().fullscreen_element() == Some(DomRoot::upcast(iframe))
            {
                let mut realm = enter_auto_realm(cx, document);
                document.overlay_handler().exit_fullscreen(&mut realm);
            }
        },
        FrameFullscreenChange::ExitContents => unfullscreen_with_descendants(cx, document),
    }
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

    if let Some(document) = outermost &&
        has_cross_origin_container(&document)
    {
        request(&document, FrameFullscreenRequest::EnterContainer);
    }
}

/// `document` deja la pantalla completa: si lo contiene una página de otro sitio, también ella.
pub(crate) fn exit_container(document: &Document) {
    if has_cross_origin_container(document) {
        request(document, FrameFullscreenRequest::ExitContainer);
    }
}

/// Un marco deja la pantalla completa: también lo que haya dentro, si es de otro sitio.
pub(crate) fn exit_contents(iframe: &HTMLIFrameElement) {
    if let Some(contents) = iframe.replace_fullscreen_contents(None) {
        request(
            &iframe.owner_document(),
            FrameFullscreenRequest::ExitContents(contents),
        );
    }
}

fn unfullscreen_with_descendants(cx: &mut JSContext, document: &Document) {
    let mut documents = vec![DomRoot::from_ref(document)];
    documents.extend(LocalDescendantNavigablesIterator::new(document));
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
}
