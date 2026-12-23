/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/encrypted-media/#mediakeys-interface>.

use std::path::PathBuf;
use std::sync::Arc;

use dom_struct::dom_struct;
use js::context::JSContext;
use js::realm::CurrentRealm;
use medios::claves::{Claves, Hilo};
use script_bindings::buffer_source::get_buffer_source_slice;
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::{Reflector, reflect_dom_object};

use crate::dom::RootedPromise;
use crate::dom::bindings::codegen::Bindings::MediaKeysBinding::{
    MediaKeySessionType, MediaKeysMethods,
};
use crate::dom::bindings::codegen::UnionTypes::ArrayBufferViewOrArrayBuffer;
use crate::dom::bindings::error::{Error, Fallible};
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::globalscope::GlobalScope;
use crate::dom::mediakeysession::MediaKeySession;
use crate::dom::mediakeysystemaccess::en_segundo_plano;
use crate::dom::promise::Promise;

/// Lo que hay que soltar cuando la página ya no usa las claves.
pub(crate) struct Llavero {
    pub(crate) claves: Option<Claves>,
    borrar: Option<PathBuf>,
}

impl Drop for Llavero {
    fn drop(&mut self) {
        self.claves = None;
        if let Some(carpeta) = &self.borrar {
            let _ = std::fs::remove_dir_all(carpeta);
        }
    }
}

#[dom_struct]
pub(crate) struct MediaKeys {
    reflector_: Reflector,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    llavero: Arc<Llavero>,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    hilo: Hilo,
    /// Las sesiones abiertas siguen vivas aunque la página no guarde ninguna referencia.
    sesiones: DomRefCell<Vec<Dom<MediaKeySession>>>,
}

impl MediaKeys {
    pub(crate) fn new(
        cx: &mut JSContext,
        global: &GlobalScope,
        claves: Claves,
        hilo: Hilo,
        borrar: Option<PathBuf>,
    ) -> DomRoot<MediaKeys> {
        let claves = MediaKeys {
            reflector_: Reflector::new(),
            llavero: Arc::new(Llavero {
                claves: Some(claves),
                borrar,
            }),
            hilo,
            sesiones: Default::default(),
        };
        reflect_dom_object(cx, Box::new(claves), global)
    }

    pub(crate) fn claves(&self) -> Option<&Claves> {
        self.llavero.claves.as_ref()
    }

    pub(crate) fn olvidar(&self, sesion: &MediaKeySession) {
        self.sesiones.borrow_mut().retain(|una| &**una != sesion);
    }
}

impl MediaKeysMethods<crate::DomTypeHolder> for MediaKeys {
    /// <https://w3c.github.io/encrypted-media/#dom-mediakeys-createsession>
    fn CreateSession(
        &self,
        cx: &mut JSContext,
        tipo: MediaKeySessionType,
    ) -> Fallible<DomRoot<MediaKeySession>> {
        if tipo != MediaKeySessionType::Temporary {
            return Err(Error::NotSupported(None));
        }
        let sesion =
            MediaKeySession::new(cx, &self.global(), self, self.llavero.clone(), &self.hilo);
        self.sesiones.borrow_mut().push(Dom::from_ref(&sesion));
        Ok(sesion)
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeys-setservercertificate>
    fn SetServerCertificate(
        &self,
        cx: &mut CurrentRealm,
        certificado: ArrayBufferViewOrArrayBuffer,
    ) -> RootedPromise {
        let promesa = Promise::new_in_realm(cx);
        let datos = get_buffer_source_slice(&certificado, cx.no_gc()).to_vec();
        if datos.is_empty() {
            promesa.reject_error(cx, Error::Type(c"The certificate is empty".to_owned()));
            return promesa;
        }
        let llavero = self.llavero.clone();
        en_segundo_plano(
            &self.global(),
            &self.hilo,
            &promesa,
            // PlayReady no usa certificados de servidor: se contesta que no hace falta.
            move || {
                llavero
                    .claves
                    .as_ref()
                    .is_some_and(|claves| claves.certificado(&datos).is_ok())
            },
            |cx, promesa, puesto| promesa.resolve_native(cx, &puesto),
        );
        promesa
    }
}
