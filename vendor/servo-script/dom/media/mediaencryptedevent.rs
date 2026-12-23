/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/encrypted-media/#mediaencryptedevent>.

use std::ptr;

use dom_struct::dom_struct;
use js::context::JSContext;
use js::jsapi::{Heap, JSObject};
use js::rust::HandleObject;
use js::typedarray::{ArrayBufferU8, HeapArrayBuffer, TypedArray};
use script_bindings::buffer_source::create_buffer_source;
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::reflect_dom_object_with_proto;
use script_bindings::trace::RootedTraceableBox;
use stylo_atoms::Atom;

use crate::dom::bindings::codegen::Bindings::EventBinding::EventMethods;
use crate::dom::bindings::codegen::Bindings::MediaEncryptedEventBinding::{
    MediaEncryptedEventInit, MediaEncryptedEventMethods,
};
use crate::dom::bindings::error::Fallible;
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::root::DomRoot;
use crate::dom::bindings::str::DOMString;
use crate::dom::event::Event;
use crate::dom::globalscope::GlobalScope;
use crate::dom::mediakeymessageevent::objeto;
use crate::dom::window::Window;

#[dom_struct]
pub(crate) struct MediaEncryptedEvent {
    event: Event,
    tipo: DomRefCell<String>,
    #[ignore_malloc_size_of = "mozjs"]
    datos: Heap<*mut JSObject>,
}

impl MediaEncryptedEvent {
    fn crear(
        cx: &mut JSContext,
        global: &GlobalScope,
        proto: Option<HandleObject>,
        tipo: String,
    ) -> DomRoot<MediaEncryptedEvent> {
        let suceso = MediaEncryptedEvent {
            event: Event::new_inherited(),
            tipo: DomRefCell::new(tipo),
            datos: Heap::default(),
        };
        reflect_dom_object_with_proto(cx, Box::new(suceso), global, proto)
    }

    /// `None` si el vídeo es de otra web y no ha dado permiso para leerlo.
    pub(crate) fn new(
        cx: &mut JSContext,
        global: &GlobalScope,
        tipo: String,
        datos: Option<&[u8]>,
    ) -> DomRoot<MediaEncryptedEvent> {
        let suceso = Self::crear(cx, global, None, tipo);
        suceso
            .upcast::<Event>()
            .init_event(Atom::from("encrypted"), false, false);
        if let Some(datos) = datos {
            rooted!(&in(cx) let mut buffer = ptr::null_mut::<JSObject>());
            create_buffer_source::<ArrayBufferU8>(cx, datos, buffer.handle_mut())
                .expect("No queda memoria para un ArrayBuffer");
            suceso.datos.set(buffer.get());
        }
        suceso
    }
}

impl MediaEncryptedEventMethods<crate::DomTypeHolder> for MediaEncryptedEvent {
    /// <https://w3c.github.io/encrypted-media/#dom-mediaencryptedevent-constructor>
    fn Constructor(
        cx: &mut JSContext,
        window: &Window,
        proto: Option<HandleObject>,
        nombre: DOMString,
        init: &MediaEncryptedEventInit,
    ) -> Fallible<DomRoot<MediaEncryptedEvent>> {
        let suceso = Self::crear(cx, window.upcast(), proto, init.initDataType.to_string());
        let base = suceso.upcast::<Event>();
        base.init_event(Atom::from(nombre), init.parent.bubbles, init.parent.cancelable);
        base.set_composed(init.parent.composed);
        if let Some(datos) = &init.initData {
            suceso.datos.set(objeto(datos));
        }
        Ok(suceso)
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediaencryptedevent-initdatatype>
    fn InitDataType(&self) -> DOMString {
        self.tipo.borrow().as_str().into()
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediaencryptedevent-initdata>
    fn GetInitData(&self) -> Option<RootedTraceableBox<HeapArrayBuffer>> {
        let datos = self.datos.get();
        if datos.is_null() {
            return None;
        }
        TypedArray::from(datos).map(RootedTraceableBox::new).ok()
    }

    /// <https://dom.spec.whatwg.org/#dom-event-istrusted>
    fn IsTrusted(&self) -> bool {
        self.event.IsTrusted()
    }
}
