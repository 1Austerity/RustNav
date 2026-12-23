/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://html.spec.whatwg.org/multipage/#printing>
//!
//! The document that is printed is laid out as if the usable part of the sheet were its window, with
//! the `print` medium, and layout decides where each sheet starts. From that moment until the end it
//! stays frozen (no timers, animation frames or new display lists), so that every sheet that the
//! embedder captures belongs to the same layout. Pages see `beforeprint`, `afterprint` and the
//! changes of their media queries, but no `resize` nor `scroll` events.

use std::cell::Cell;

use app_units::Au;
use embedder_traits::{EmbedderMsg, PrintCommand, PrintLayout, PrintSettings, ViewportDetails};
use euclid::Size2D;
use js::context::{JSContext, NoGC};
use layout_api::{ReflowGoal, RestyleReason};
use malloc_size_of_derive::MallocSizeOf;
use script_bindings::codegen::GenericBindings::DocumentBinding::{
    DocumentMethods, DocumentReadyState,
};
use script_bindings::codegen::GenericBindings::HTMLImageElementBinding::HTMLImageElementMethods;
use script_bindings::codegen::GenericBindings::WindowBinding::WindowMethods;
use script_bindings::inheritance::Castable;
use stylo_atoms::Atom;
use webrender_api::units::LayoutVector2D;

use crate::dom::eventtarget::EventTarget;
use crate::dom::html::htmlimageelement::HTMLImageElement;
use crate::dom::iterators::ShadowIncluding;
use crate::dom::node::Node;
use crate::dom::window::Window;
use crate::realms::enter_auto_realm;

/// The state of a [`Window`] that is being printed.
#[derive(Clone, Copy, MallocSizeOf)]
struct Printing {
    /// Whether this is the document that fills the sheets, and not one of its frames.
    is_root: bool,
    /// What to go back to at the end.
    screen_viewport: ViewportDetails,
    screen_scroll_offset: (f32, f32),
    /// Whether images, fonts and frames that are still loading are waited for.
    waits: bool,
    /// Whether there has been a layout for paper with the last settings.
    laid_out: bool,
    /// Whether the embedder has the layout already, so nothing can change.
    frozen: bool,
    timers_suspended: bool,
}

/// What a [`Window`] remembers about printing.
#[derive(Default, MallocSizeOf)]
pub(crate) struct PrintingState {
    current: Cell<Option<Printing>>,
    /// The page has asked to be printed and the embedder has not finished with it.
    requested: Cell<bool>,
    /// The page has closed its window while it was being printed.
    must_close: Cell<bool>,
    /// What the page had scrolled, until there is a layout for the screen again.
    scroll_offset_after: Cell<Option<(f32, f32)>>,
}

impl Window {
    /// <https://html.spec.whatwg.org/multipage/#printing-steps>
    pub(crate) fn request_printing(&self) {
        // > If the active sandboxing flag set of document has the sandboxed modals flag set, then
        // > return.
        if self.cannot_show_simple_dialogs() || self.printing_state().requested.replace(true) {
            return;
        }
        // The events are fired when the user has chosen a printer, because until then the page
        // stays as it is. The document can wait: see `Window::Close`.
        self.send_to_embedder(EmbedderMsg::PrintRequested(
            self.webview_id(),
            self.pipeline_id(),
        ));
    }

    pub(crate) fn is_printing(&self) -> bool {
        self.printing_state().current.get().is_some()
    }

    /// Whether the embedder is capturing the sheets of this document.
    pub(crate) fn is_frozen_for_printing(&self) -> bool {
        self.printing_state().current.get().is_some_and(|printing| printing.frozen)
    }

    /// Whether this document is being printed and what it has not loaded yet does not matter.
    pub(crate) fn has_stopped_waiting_for_printing(&self) -> bool {
        self.printing_state()
            .current
            .get()
            .is_some_and(|printing| printing.frozen || !printing.waits && printing.laid_out)
    }

    /// Whether a window that was asked to close must wait, because its contents are being printed.
    pub(crate) fn close_after_printing(&self) -> bool {
        let must_wait = self.printing_state().requested.get() || self.is_printing();
        self.printing_state().must_close.set(must_wait);
        must_wait
    }

    pub(crate) fn handle_print_command(
        &self,
        cx: &mut JSContext,
        command: PrintCommand,
        is_root: bool,
    ) {
        let mut realm = enter_auto_realm(cx, self);
        let cx = &mut realm.current_realm();
        match command {
            PrintCommand::Prepare(settings) => self.prepare_to_print(cx, settings, is_root),
            PrintCommand::StopWaiting => self.update_printing(|printing| printing.waits = false),
            PrintCommand::ShowPosition(position) => {
                if is_root && self.is_frozen_for_printing() {
                    // Layout is not told, so it keeps the position that the page knows.
                    self.show_scroll_offset(LayoutVector2D::new(0., position));
                }
            },
            PrintCommand::Finish => self.finish_printing(cx),
        }
    }

    fn show_scroll_offset(&self, offset: LayoutVector2D) {
        self.paint_api().scroll_node_by_delta(
            self.webview_id(),
            self.pipeline_id().into(),
            offset,
            self.pipeline_id().root_scroll_id(),
        );
    }

    fn update_printing(&self, update: impl FnOnce(&mut Printing)) {
        if let Some(mut printing) = self.printing_state().current.get() {
            update(&mut printing);
            self.printing_state().current.set(Some(printing));
        }
    }

    fn fire_print_event(&self, cx: &mut JSContext, name: &str) {
        self.upcast::<EventTarget>()
            .fire_event(cx, Atom::from(name));
    }

    fn prepare_to_print(&self, cx: &mut JSContext, settings: PrintSettings, is_root: bool) {
        let document = self.Document();
        if !self.is_printing() {
            self.fire_print_event(cx, "beforeprint");
            document.load_lazy_elements(cx);
            let scroll_offset = self.scroll_offset(cx);
            self.printing_state().current.set(Some(Printing {
                is_root,
                screen_viewport: self.viewport_details(),
                screen_scroll_offset: (scroll_offset.x, scroll_offset.y),
                waits: true,
                laid_out: false,
                frozen: false,
                timers_suspended: false,
            }));
        }
        self.update_printing(|printing| {
            printing.laid_out = false;
            printing.frozen = false;
        });
        self.layout_mut().set_printing(Some(settings.backgrounds));
        if is_root {
            self.set_viewport_details(settings.viewport);
        }
        self.note_change_of_medium();
    }

    fn note_change_of_medium(&self) {
        self.Document()
            .add_restyle_reason(RestyleReason::ViewportChanged);
        self.set_pending_media_query_evaluation();
    }

    fn finish_printing(&self, cx: &mut JSContext) {
        let was_requested = self.printing_state().requested.replace(false);
        match self.printing_state().current.take() {
            Some(printing) => {
                if printing.timers_suspended {
                    self.as_global_scope().resume();
                }
                self.layout_mut().set_printing(None);
                if printing.is_root {
                    self.set_viewport_details(printing.screen_viewport);
                    self.printing_state().scroll_offset_after
                        .set(Some(printing.screen_scroll_offset));
                }
                self.note_change_of_medium();
                self.fire_print_event(cx, "afterprint");
            },
            // The user did not want to. Pages wait for these events to clean up.
            None if was_requested => {
                self.fire_print_event(cx, "beforeprint");
                self.fire_print_event(cx, "afterprint");
            },
            None => {},
        }
        if self.printing_state().must_close.take() {
            self.Close(cx);
        }
    }

    /// Whether the layout for paper can be given to the embedder as soon as it is up to date.
    pub(crate) fn can_finish_print_layout(&self, no_gc: &NoGC) -> bool {
        let Some(printing) = self.printing_state().current.get() else {
            return false;
        };
        if !printing.is_root || printing.frozen || !printing.laid_out {
            return false;
        }
        if !printing.waits {
            return true;
        }
        let document = self.Document();
        document.ReadyState() == DocumentReadyState::Complete &&
            document.render_blocking_element_count() == 0 &&
            self.font_context().web_fonts_still_loading() == 0 &&
            !self.has_pending_layout_images() &&
            document
                .upcast::<Node>()
                .traverse_preorder_unrooted(no_gc, ShadowIncluding::Yes)
                .all(|node| {
                    node.downcast::<HTMLImageElement>()
                        .is_none_or(|image| image.Complete())
                })
    }

    /// The last step of "update the rendering" for a document that is being printed or that has
    /// just been.
    pub(crate) fn update_printing_after_layout(&self, cx: &mut JSContext) {
        if let Some((x, y)) = self.printing_state().scroll_offset_after.take() {
            let offset = LayoutVector2D::new(x, y);
            let _ = self.reflow(
                cx,
                ReflowGoal::UpdateScrollNode(self.pipeline_id().root_scroll_id(), offset),
            );
            // Layout does not know that the sheets were shown, so it may see nothing to change.
            self.show_scroll_offset(offset);
        }

        self.update_printing(|printing| printing.laid_out = true);
        if !self.can_finish_print_layout(cx.no_gc()) {
            return;
        }
        let viewport = self.viewport_details().size;
        let (content, sheets) = self
            .layout()
            .sheets_for_printing(Au::from_f32_px(viewport.height));
        self.update_printing(|printing| {
            printing.frozen = true;
            if !printing.timers_suspended {
                printing.timers_suspended = true;
                self.as_global_scope().suspend();
            }
        });
        self.send_to_embedder(EmbedderMsg::PrintLayoutReady(
            self.webview_id(),
            PrintLayout {
                viewport,
                content: Size2D::new(content.width.to_f32_px(), content.height.to_f32_px()),
                sheets: sheets.into_iter().map(Au::to_f32_px).collect(),
            },
        ));
    }
}
