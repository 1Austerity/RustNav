/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/encrypted-media/#mediakeystatusmap-interface>.

use std::ptr;

use dom_struct::dom_struct;
use js::context::JSContext;
use js::jsapi::JSObject;
use js::typedarray::{ArrayBufferU8, HeapArrayBuffer};
use medios::claves::EstadoClave;
use script_bindings::buffer_source::{create_buffer_source, get_buffer_source_slice};
use script_bindings::cell::DomRefCell;
use script_bindings::iterable::Iterable;
use script_bindings::reflector::{Reflector, reflect_dom_object};
use script_bindings::trace::RootedTraceableBox;

use crate::dom::bindings::codegen::Bindings::MediaKeyStatusMapBinding::{
    MediaKeyStatus, MediaKeyStatusMapMethods,
};
use crate::dom::bindings::codegen::UnionTypes::{
    ArrayBufferViewOrArrayBuffer, MediaKeyStatusOrUndefined,
};
use crate::dom::bindings::root::DomRoot;
use crate::dom::globalscope::GlobalScope;

#[dom_struct]
pub(crate) struct MediaKeyStatusMap {
    reflector_: Reflector,
    #[ignore_malloc_size_of = "Muy pequeño"]
    #[no_trace]
    claves: DomRefCell<Vec<(Vec<u8>, EstadoClave)>>,
}

/// Un `ArrayBuffer` nuevo con esos bytes.
fn como_buffer(
    cx: &mut JSContext,
    datos: &[u8],
) -> RootedTraceableBox<HeapArrayBuffer> {
    rooted!(&in(cx) let mut buffer = ptr::null_mut::<JSObject>());
    create_buffer_source::<ArrayBufferU8>(cx, datos, buffer.handle_mut())
        .expect("No queda memoria para un ArrayBuffer")
}

fn estado(estado: EstadoClave) -> MediaKeyStatus {
    match estado {
        EstadoClave::Utilizable => MediaKeyStatus::Usable,
        EstadoClave::Caducada => MediaKeyStatus::Expired,
        EstadoClave::Liberada => MediaKeyStatus::Released,
        EstadoClave::SalidaRestringida => MediaKeyStatus::Output_restricted,
        EstadoClave::SalidaReducida => MediaKeyStatus::Output_downscaled,
        EstadoClave::Pendiente => MediaKeyStatus::Status_pending,
        EstadoClave::Fallo => MediaKeyStatus::Internal_error,
    }
}

impl MediaKeyStatusMap {
    pub(crate) fn new(cx: &mut JSContext, global: &GlobalScope) -> DomRoot<MediaKeyStatusMap> {
        let mapa = MediaKeyStatusMap {
            reflector_: Reflector::new(),
            claves: Default::default(),
        };
        reflect_dom_object(cx, Box::new(mapa), global)
    }

    /// Devuelve si ha cambiado algo.
    pub(crate) fn poner(&self, mut claves: Vec<(Vec<u8>, EstadoClave)>) -> bool {
        claves.sort_by(|(una, _), (otra, _)| una.cmp(otra));
        let cambia = *self.claves.borrow() != claves;
        *self.claves.borrow_mut() = claves;
        cambia
    }

    fn buscar(&self, cx: &JSContext, nombre: &ArrayBufferViewOrArrayBuffer) -> Option<EstadoClave> {
        let nombre = get_buffer_source_slice(nombre, cx.no_gc());
        self.claves
            .borrow()
            .iter()
            .find_map(|(clave, estado)| (clave == nombre).then_some(*estado))
    }
}

impl MediaKeyStatusMapMethods<crate::DomTypeHolder> for MediaKeyStatusMap {
    /// <https://w3c.github.io/encrypted-media/#dom-mediakeystatusmap-size>
    fn Size(&self) -> u32 {
        self.claves.borrow().len() as u32
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeystatusmap-has>
    fn Has(&self, cx: &mut JSContext, nombre: ArrayBufferViewOrArrayBuffer) -> bool {
        self.buscar(cx, &nombre).is_some()
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeystatusmap-get>
    fn Get(
        &self,
        cx: &mut JSContext,
        nombre: ArrayBufferViewOrArrayBuffer,
    ) -> MediaKeyStatusOrUndefined {
        match self.buscar(cx, &nombre) {
            Some(encontrada) => MediaKeyStatusOrUndefined::MediaKeyStatus(estado(encontrada)),
            None => MediaKeyStatusOrUndefined::Undefined(()),
        }
    }
}

impl Iterable for MediaKeyStatusMap {
    type Key = RootedTraceableBox<HeapArrayBuffer>;
    type Value = MediaKeyStatus;

    fn get_iterable_length(&self, _: &mut JSContext) -> u32 {
        self.Size()
    }

    fn get_value_at_index(&self, _: &mut JSContext, indice: u32) -> MediaKeyStatus {
        estado(self.claves.borrow()[indice as usize].1)
    }

    fn get_key_at_index(&self, cx: &mut JSContext, indice: u32) -> Self::Key {
        let nombre = self.claves.borrow()[indice as usize].0.clone();
        como_buffer(cx, &nombre)
    }
}
