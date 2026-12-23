/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/encrypted-media/#mediakeymessageevent>.

use std::cell::Cell;
use std::ptr;

use dom_struct::dom_struct;
use js::context::JSContext;
use js::jsapi::{Heap, JSObject};
use js::rust::HandleObject;
use js::typedarray::{ArrayBuffer, ArrayBufferU8, HeapArrayBuffer, TypedArray};
use script_bindings::buffer_source::create_buffer_source;
use script_bindings::reflector::reflect_dom_object_with_proto;
use script_bindings::trace::RootedTraceableBox;
use stylo_atoms::Atom;

use crate::dom::bindings::codegen::Bindings::EventBinding::EventMethods;
use crate::dom::bindings::codegen::Bindings::MediaKeyMessageEventBinding::{
    MediaKeyMessageEventInit, MediaKeyMessageEventMethods, MediaKeyMessageType,
};
use crate::dom::bindings::error::Fallible;
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::root::DomRoot;
use crate::dom::bindings::str::DOMString;
use crate::dom::event::Event;
use crate::dom::globalscope::GlobalScope;
use crate::dom::window::Window;

#[expect(unsafe_code)]
pub(crate) fn objeto(buffer: &ArrayBuffer) -> *mut JSObject {
    // SAFETY: el objeto sigue vivo porque quien llama tiene el `ArrayBuffer` sujeto.
    unsafe { *buffer.underlying_object() }
}

#[dom_struct]
pub(crate) struct MediaKeyMessageEvent {
    event: Event,
    tipo: Cell<MediaKeyMessageType>,
    #[ignore_malloc_size_of = "mozjs"]
    mensaje: Heap<*mut JSObject>,
}

impl MediaKeyMessageEvent {
    fn crear(
        cx: &mut JSContext,
        global: &GlobalScope,
        proto: Option<HandleObject>,
        tipo: MediaKeyMessageType,
    ) -> DomRoot<MediaKeyMessageEvent> {
        let suceso = MediaKeyMessageEvent {
            event: Event::new_inherited(),
            tipo: Cell::new(tipo),
            mensaje: Heap::default(),
        };
        reflect_dom_object_with_proto(cx, Box::new(suceso), global, proto)
    }

    pub(crate) fn new(
        cx: &mut JSContext,
        global: &GlobalScope,
        tipo: MediaKeyMessageType,
        mensaje: &[u8],
    ) -> DomRoot<MediaKeyMessageEvent> {
        let suceso = Self::crear(cx, global, None, tipo);
        suceso
            .upcast::<Event>()
            .init_event(Atom::from("message"), false, false);
        rooted!(&in(cx) let mut buffer = ptr::null_mut::<JSObject>());
        create_buffer_source::<ArrayBufferU8>(cx, mensaje, buffer.handle_mut())
            .expect("No queda memoria para un ArrayBuffer");
        suceso.mensaje.set(buffer.get());
        suceso
    }
}

impl MediaKeyMessageEventMethods<crate::DomTypeHolder> for MediaKeyMessageEvent {
    /// <https://w3c.github.io/encrypted-media/#dom-mediakeymessageevent-constructor>
    fn Constructor(
        cx: &mut JSContext,
        window: &Window,
        proto: Option<HandleObject>,
        nombre: DOMString,
        init: &MediaKeyMessageEventInit,
    ) -> Fallible<DomRoot<MediaKeyMessageEvent>> {
        let suceso = Self::crear(cx, window.upcast(), proto, init.messageType);
        let base = suceso.upcast::<Event>();
        base.init_event(Atom::from(nombre), init.parent.bubbles, init.parent.cancelable);
        base.set_composed(init.parent.composed);
        suceso.mensaje.set(objeto(&init.message));
        Ok(suceso)
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeymessageevent-messagetype>
    fn MessageType(&self) -> MediaKeyMessageType {
        self.tipo.get()
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeymessageevent-message>
    fn Message(&self) -> RootedTraceableBox<HeapArrayBuffer> {
        TypedArray::from(self.mensaje.get())
            .map(RootedTraceableBox::new)
            .expect("El mensaje se pone al crear el suceso")
    }

    /// <https://dom.spec.whatwg.org/#dom-event-istrusted>
    fn IsTrusted(&self) -> bool {
        self.event.IsTrusted()
    }
}
