/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/encrypted-media/#mediakeysession-interface>.
//!
//! Una petición de clave. PlayReady escribe un mensaje, la página lo lleva a su servidor y
//! devuelve la respuesta con `update()`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use dom_struct::dom_struct;
use js::context::JSContext;
use js::realm::CurrentRealm;
use medios::claves::{EstadoClave, Hilo, Motivo, OyenteClaves, Sesion};
use script_bindings::buffer_source::get_buffer_source_slice;
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::reflect_weak_referenceable_dom_object;
use script_bindings::weakref::WeakRef;
use stylo_atoms::Atom;

use crate::dom::bindings::codegen::Bindings::MediaKeyMessageEventBinding::MediaKeyMessageType;
use crate::dom::bindings::codegen::Bindings::MediaKeySessionBinding::{
    MediaKeySessionClosedReason, MediaKeySessionMethods,
};
use crate::dom::bindings::codegen::UnionTypes::ArrayBufferViewOrArrayBuffer;
use crate::dom::bindings::error::Error;
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::refcounted::Trusted;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::bindings::str::DOMString;
use crate::dom::event::Event;
use crate::dom::eventtarget::EventTarget;
use crate::dom::globalscope::GlobalScope;
use crate::dom::mediakeymessageevent::MediaKeyMessageEvent;
use crate::dom::mediakeys::{Llavero, MediaKeys};
use crate::dom::mediakeystatusmap::MediaKeyStatusMap;
use crate::dom::mediakeysystemaccess::en_segundo_plano;
use crate::dom::promise::{Promise, RootedPromise, TracedPromise};
use crate::tasks::task_source::SendableTaskSource;

/// La sesión de la página, vista desde los hilos de Windows. No la mantiene viva.
struct Destino(WeakRef<MediaKeySession>);

// SAFETY: solo se mira dentro de tareas, que corren en el hilo de la página, y la suelta la
// propia sesión: los demás hilos solo guardan un `Weak`.
#[expect(unsafe_code)]
unsafe impl Send for Destino {}

/// Recibe los avisos de Windows, que llegan desde otros hilos.
struct Avisos {
    destino: std::sync::Weak<Mutex<Destino>>,
    tareas: Mutex<SendableTaskSource>,
    /// Los mensajes no salen hasta que la página sabe que su petición ha ido bien.
    retenidos: Mutex<Option<Vec<(Motivo, Vec<u8>)>>>,
}

impl Avisos {
    fn avisar(&self, hacer: impl FnOnce(&mut JSContext, &MediaKeySession) + Send + 'static) {
        let destino = self.destino.clone();
        self.tareas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .queue(task!(aviso_de_claves: move |cx| {
                let Some(destino) = destino.upgrade() else {
                    return;
                };
                let sesion = destino.lock().unwrap_or_else(PoisonError::into_inner).0.root();
                if let Some(sesion) = sesion.filter(|sesion| !sesion.cerrada.get()) {
                    hacer(cx, &sesion);
                }
            }));
    }

    fn enviar(&self, motivo: Motivo, datos: Vec<u8>) {
        self.avisar(move |cx, sesion| sesion.mensaje(cx, motivo, &datos));
    }

    fn soltar(&self) {
        let retenidos = self
            .retenidos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        for (motivo, datos) in retenidos.into_iter().flatten() {
            self.enviar(motivo, datos);
        }
    }
}

impl OyenteClaves for Avisos {
    fn mensaje(&self, motivo: Motivo, datos: Vec<u8>) {
        if let Some(retenidos) = &mut *self
            .retenidos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
        {
            retenidos.push((motivo, datos));
            return;
        }
        self.enviar(motivo, datos);
    }

    fn estados(&self) {
        self.avisar(|_, sesion| sesion.mirar_estados());
    }
}

#[dom_struct]
pub(crate) struct MediaKeySession {
    eventtarget: EventTarget,
    claves: Dom<MediaKeys>,
    estados: Dom<MediaKeyStatusMap>,
    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysession-closed>
    fin: TracedPromise,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    llavero: Arc<Llavero>,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    hilo: Hilo,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    destino: DomRefCell<Option<Arc<Mutex<Destino>>>>,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    interna: DomRefCell<Option<Arc<Sesion>>>,
    nombre: DomRefCell<String>,
    caducidad: Cell<f64>,
    estrenada: Cell<bool>,
    lista: Cell<bool>,
    cerrando: Cell<bool>,
    cerrada: Cell<bool>,
}

impl MediaKeySession {
    pub(crate) fn new(
        cx: &mut JSContext,
        global: &GlobalScope,
        claves: &MediaKeys,
        llavero: Arc<Llavero>,
        hilo: &Hilo,
    ) -> DomRoot<MediaKeySession> {
        let estados = MediaKeyStatusMap::new(cx, global);
        let fin = Promise::new(cx, global);
        let sesion = MediaKeySession {
            eventtarget: EventTarget::new_inherited(),
            claves: Dom::from_ref(claves),
            estados: Dom::from_ref(&estados),
            fin: fin.to_traced(),
            llavero,
            hilo: hilo.clone(),
            destino: DomRefCell::new(None),
            interna: DomRefCell::new(None),
            nombre: DomRefCell::default(),
            caducidad: Cell::new(f64::NAN),
            estrenada: Cell::new(false),
            lista: Cell::new(false),
            cerrando: Cell::new(false),
            cerrada: Cell::new(false),
        };
        let sesion = reflect_weak_referenceable_dom_object(cx, Rc::new(sesion), global);
        *sesion.destino.borrow_mut() =
            Some(Arc::new(Mutex::new(Destino(WeakRef::new(&*sesion)))));
        sesion
    }

    /// <https://w3c.github.io/encrypted-media/#queue-message>
    fn mensaje(&self, cx: &mut JSContext, motivo: Motivo, datos: &[u8]) {
        let tipo = match motivo {
            Motivo::Peticion => MediaKeyMessageType::License_request,
            Motivo::Renovacion => MediaKeyMessageType::License_renewal,
            Motivo::Liberacion => MediaKeyMessageType::License_release,
            Motivo::Individualizacion => MediaKeyMessageType::Individualization_request,
        };
        let suceso = MediaKeyMessageEvent::new(cx, &self.global(), tipo, datos);
        suceso.upcast::<Event>().fire(cx, self.upcast());
    }

    /// Pregunta a Windows por las claves, sin parar la página.
    fn mirar_estados(&self) {
        let Some(interna) = self.interna.borrow().clone() else {
            return;
        };
        let este = Trusted::new(self);
        let tareas = self
            .global()
            .task_manager()
            .media_element_task_source()
            .to_sendable();
        self.hilo.hacer(move || {
            let estados = interna.estados();
            let caducidad = interna.caducidad();
            tareas.queue(task!(estado_de_las_claves: move |cx| {
                este.root().actualizar_estados(cx, estados, caducidad);
            }));
        });
    }

    /// <https://w3c.github.io/encrypted-media/#update-key-statuses>
    fn actualizar_estados(
        &self,
        cx: &mut JSContext,
        estados: Vec<(Vec<u8>, EstadoClave)>,
        caducidad: f64,
    ) {
        if self.cerrada.get() {
            return;
        }
        self.caducidad.set(caducidad);
        if self.estados.poner(estados) {
            self.upcast::<EventTarget>()
                .fire_event(cx, Atom::from("keystatuseschange"));
        }
    }

    /// <https://w3c.github.io/encrypted-media/#session-closed>
    fn terminar(&self, cx: &mut JSContext, motivo: MediaKeySessionClosedReason) {
        if self.cerrada.replace(true) {
            return;
        }
        *self.interna.borrow_mut() = None;
        *self.destino.borrow_mut() = None;
        self.caducidad.set(f64::NAN);
        if self.estados.poner(Vec::new()) {
            self.upcast::<EventTarget>()
                .fire_event(cx, Atom::from("keystatuseschange"));
        }
        self.claves.olvidar(self);
        self.fin.root(cx).resolve_native(cx, &motivo);
    }

    fn no_vale() -> Error {
        Error::InvalidState(Some("The session cannot do that now".to_owned()))
    }
}

impl MediaKeySessionMethods<crate::DomTypeHolder> for MediaKeySession {
    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysession-sessionid>
    fn SessionId(&self) -> DOMString {
        self.nombre.borrow().as_str().into()
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysession-expiration>
    fn Expiration(&self) -> f64 {
        self.caducidad.get()
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysession-closed>
    fn Closed(&self, cx: &mut JSContext) -> RootedPromise {
        self.fin.root(cx)
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysession-keystatuses>
    fn KeyStatuses(&self) -> DomRoot<MediaKeyStatusMap> {
        self.estados.as_rooted()
    }

    event_handler!(
        keystatuseschange,
        GetOnkeystatuseschange,
        SetOnkeystatuseschange
    );
    event_handler!(message, GetOnmessage, SetOnmessage);

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysession-generaterequest>
    fn GenerateRequest(
        &self,
        cx: &mut CurrentRealm,
        tipo: DOMString,
        datos: ArrayBufferViewOrArrayBuffer,
    ) -> RootedPromise {
        let promesa = Promise::new_in_realm(cx);
        // Pasos 1 a 3.
        if self.cerrando.get() || self.cerrada.get() || self.estrenada.replace(true) {
            promesa.reject_error(cx, Self::no_vale());
            return promesa;
        }
        // Pasos 4 a 6.
        let datos = get_buffer_source_slice(&datos, cx.no_gc()).to_vec();
        if tipo.is_empty() || datos.is_empty() {
            promesa.reject_error(cx, Error::Type(c"Empty initialization data".to_owned()));
            return promesa;
        }
        if &*tipo.str() != "cenc" {
            promesa.reject_error(cx, Error::NotSupported(None));
            return promesa;
        }
        // Paso 10.
        let global = self.global();
        let avisos = Arc::new(Avisos {
            destino: self
                .destino
                .borrow()
                .as_ref()
                .map(Arc::downgrade)
                .unwrap_or_default(),
            tareas: Mutex::new(
                global
                    .task_manager()
                    .media_element_task_source()
                    .to_sendable(),
            ),
            retenidos: Mutex::new(Some(Vec::new())),
        });
        let llavero = self.llavero.clone();
        let oyente = avisos.clone();
        let este = Trusted::new(self);
        en_segundo_plano(
            &global,
            &self.hilo,
            &promesa,
            move || {
                let sesion = llavero.claves.as_ref()?.sesion(oyente);
                let pedida = sesion.and_then(|sesion| {
                    sesion.pedir("cenc", &datos)?;
                    Ok(sesion)
                });
                match pedida {
                    Ok(sesion) => Some((sesion.nombre(), Arc::new(sesion))),
                    Err(error) => {
                        warn!("PlayReady no ha aceptado los datos del vídeo: {error}");
                        None
                    },
                }
            },
            move |cx, promesa, pedida| {
                let sesion = este.root();
                let Some((nombre, interna)) = pedida else {
                    promesa.reject_error(
                        cx,
                        Error::Type(c"The initialization data is not valid".to_owned()),
                    );
                    return;
                };
                if sesion.cerrada.get() {
                    promesa.reject_error(cx, Self::no_vale());
                    return;
                }
                *sesion.nombre.borrow_mut() = nombre;
                *sesion.interna.borrow_mut() = Some(interna);
                sesion.lista.set(true);
                promesa.resolve_native(cx, &());
                avisos.soltar();
            },
        );
        promesa
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysession-load>
    fn Load(&self, cx: &mut CurrentRealm, _: DOMString) -> RootedPromise {
        let promesa = Promise::new_in_realm(cx);
        let error = if self.cerrando.get() || self.cerrada.get() || self.estrenada.replace(true) {
            Self::no_vale()
        } else {
            Error::Type(c"Temporary sessions cannot be loaded".to_owned())
        };
        promesa.reject_error(cx, error);
        promesa
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysession-update>
    fn Update(
        &self,
        cx: &mut CurrentRealm,
        respuesta: ArrayBufferViewOrArrayBuffer,
    ) -> RootedPromise {
        let promesa = Promise::new_in_realm(cx);
        let interna = self.interna.borrow().clone();
        let Some(interna) = interna.filter(|_| self.lista.get() && !self.cerrando.get()) else {
            promesa.reject_error(cx, Self::no_vale());
            return promesa;
        };
        let datos = get_buffer_source_slice(&respuesta, cx.no_gc()).to_vec();
        if datos.is_empty() {
            promesa.reject_error(cx, Error::Type(c"The response is empty".to_owned()));
            return promesa;
        }
        en_segundo_plano(
            &self.global(),
            &self.hilo,
            &promesa,
            move || interna.actualizar(&datos),
            |cx, promesa, aceptada| match aceptada {
                Ok(()) => promesa.resolve_native(cx, &()),
                Err(error) => {
                    warn!("PlayReady ha rechazado la licencia: {error}");
                    promesa.reject_error(
                        cx,
                        Error::Type(c"The license is not valid".to_owned()),
                    );
                },
            },
        );
        promesa
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysession-close>
    fn Close(&self, cx: &mut CurrentRealm) -> RootedPromise {
        let promesa = Promise::new_in_realm(cx);
        if self.cerrando.get() || self.cerrada.get() {
            promesa.resolve_native(cx, &());
            return promesa;
        }
        let interna = self.interna.borrow().clone();
        let Some(interna) = interna.filter(|_| self.lista.get()) else {
            promesa.reject_error(cx, Self::no_vale());
            return promesa;
        };
        self.cerrando.set(true);
        let este = Trusted::new(self);
        en_segundo_plano(
            &self.global(),
            &self.hilo,
            &promesa,
            move || {
                if let Err(error) = interna.cerrar() {
                    debug!("La sesión ya estaba cerrada: {error}");
                }
            },
            move |cx, promesa, ()| {
                promesa.resolve_native(cx, &());
                este.root()
                    .terminar(cx, MediaKeySessionClosedReason::Closed_by_application);
            },
        );
        promesa
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysession-remove>
    fn Remove(&self, cx: &mut CurrentRealm) -> RootedPromise {
        let promesa = Promise::new_in_realm(cx);
        let error = if self.lista.get() && !self.cerrando.get() && !self.cerrada.get() {
            Error::NotSupported(None)
        } else {
            Self::no_vale()
        };
        promesa.reject_error(cx, error);
        promesa
    }
}
