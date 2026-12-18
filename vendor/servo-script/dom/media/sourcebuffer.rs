/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/media-source/#sourcebuffer>.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use dom_struct::dom_struct;
use js::context::JSContext;
use medios::{Fragmentos, Fuente, OyenteFragmentos};
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::reflect_dom_object;
use stylo_atoms::Atom;

use crate::dom::bindings::buffer_source::get_buffer_source_slice;
use crate::dom::bindings::codegen::Bindings::HTMLMediaElementBinding::HTMLMediaElementMethods;
use crate::dom::bindings::codegen::Bindings::MediaSourceBinding::EndOfStreamError;
use crate::dom::bindings::codegen::Bindings::SourceBufferBinding::{
    AppendMode, SourceBufferMethods,
};
use crate::dom::bindings::codegen::UnionTypes::ArrayBufferViewOrArrayBuffer;
use crate::dom::bindings::error::{Error, ErrorResult, Fallible};
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::num::Finite;
use crate::dom::bindings::refcounted::Trusted;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::eventtarget::EventTarget;
use crate::dom::mediasource::MediaSource;
use crate::dom::timeranges::{TimeRanges, TimeRangesContainer};
use crate::tasks::task_source::SendableTaskSource;

/// Memoria que puede ocupar lo guardado, aproximadamente la de otros navegadores.
const TOPE_VIDEO: f64 = 150. * 1024. * 1024.;
const TOPE_SONIDO: f64 = 12. * 1024. * 1024.;
/// Segundos ya vistos que se conservan al hacer sitio.
const YA_VISTO: f64 = 20.;

struct Avisos {
    /// Quién espera a que Windows acabe. Vacío si no hay nada a medias.
    destino: Mutex<Option<Trusted<SourceBuffer>>>,
    tareas: Mutex<SendableTaskSource>,
}

impl Avisos {
    fn poner(&self, destino: Option<Trusted<SourceBuffer>>) -> Option<Trusted<SourceBuffer>> {
        std::mem::replace(
            &mut *self.destino.lock().unwrap_or_else(PoisonError::into_inner),
            destino,
        )
    }
}

impl OyenteFragmentos for Avisos {
    fn listo(&self, bien: bool) {
        let Some(fragmentos) = self.poner(None) else {
            return;
        };
        self.tareas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .queue(task!(fragmento_listo: move |cx| {
                fragmentos.root().acabar(cx, bien);
            }));
    }
}

#[dom_struct]
pub(crate) struct SourceBuffer {
    eventtarget: EventTarget,
    fuente: Dom<MediaSource>,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    interno: DomRefCell<Option<Rc<Fragmentos>>>,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    avisos: Arc<Avisos>,
    modo: Cell<AppendMode>,
    actualizando: Cell<bool>,
    desfase: Cell<f64>,
    ventana_desde: Cell<f64>,
    ventana_hasta: Cell<f64>,
    tope: f64,
    /// Bytes recibidos y segundos que han ocupado: con eso se estima la memoria en uso.
    recibido: Cell<f64>,
    segundos: Cell<f64>,
    segundos_antes: Cell<f64>,
    /// Trozo que espera a que se haga sitio.
    pendiente: DomRefCell<Option<Vec<u8>>>,
}

impl SourceBuffer {
    fn new_inherited(
        fuente: &MediaSource,
        interno: Fragmentos,
        avisos: Arc<Avisos>,
        tipo: &str,
    ) -> SourceBuffer {
        let sonido = tipo.trim_start().to_ascii_lowercase().starts_with("audio/");
        // Estos formatos no llevan tiempos: se colocan uno detrás de otro.
        let seguidos = tipo.contains("audio/mpeg") || tipo.contains("audio/aac");
        SourceBuffer {
            eventtarget: EventTarget::new_inherited(),
            fuente: Dom::from_ref(fuente),
            interno: DomRefCell::new(Some(Rc::new(interno))),
            avisos,
            modo: Cell::new(if seguidos {
                AppendMode::Sequence
            } else {
                AppendMode::Segments
            }),
            actualizando: Cell::new(false),
            desfase: Cell::new(0.),
            ventana_desde: Cell::new(0.),
            ventana_hasta: Cell::new(f64::INFINITY),
            tope: if sonido { TOPE_SONIDO } else { TOPE_VIDEO },
            recibido: Cell::new(0.),
            segundos: Cell::new(0.),
            segundos_antes: Cell::new(0.),
            pendiente: DomRefCell::new(None),
        }
    }

    pub(crate) fn nuevo(
        cx: &mut JSContext,
        fuente: &MediaSource,
        interna: &Fuente,
        tipo: &str,
    ) -> Fallible<DomRoot<SourceBuffer>> {
        let global = fuente.global();
        let avisos = Arc::new(Avisos {
            destino: Mutex::new(None),
            tareas: Mutex::new(
                global
                    .task_manager()
                    .media_element_task_source()
                    .to_sendable(),
            ),
        });
        let interno = interna.anadir(tipo, avisos.clone()).map_err(|error| {
            warn!("No se ha podido añadir {tipo}: {error}");
            Self::sin_sitio()
        })?;
        Ok(reflect_dom_object(
            cx,
            Box::new(SourceBuffer::new_inherited(fuente, interno, avisos, tipo)),
            global.as_window(),
        ))
    }

    fn sin_sitio() -> Error {
        Error::QuotaExceeded {
            quota: None,
            requested: None,
        }
    }

    pub(crate) fn ocupado(&self) -> bool {
        self.actualizando.get()
    }

    /// Deja de formar parte de la fuente.
    pub(crate) fn quitar(&self) {
        self.avisos.poner(None);
        *self.pendiente.borrow_mut() = None;
        *self.interno.borrow_mut() = None;
        if self.actualizando.replace(false) {
            self.avisar("abort");
            self.avisar("updateend");
        }
    }

    pub(crate) fn quitar_de(&self, interna: &Fuente) {
        if let Some(interno) = &*self.interno.borrow() {
            let _ = interna.quitar(interno);
        }
    }

    fn avisar(&self, suceso: &str) {
        self.global()
            .task_manager()
            .media_element_task_source()
            .queue_simple_event(self.upcast(), Atom::from(suceso));
    }

    /// La pieza de Windows, si sigue en la fuente.
    fn interno(&self) -> Fallible<Rc<Fragmentos>> {
        self.interno
            .borrow()
            .clone()
            .ok_or(Error::InvalidState(None))
    }

    /// Lo mismo, si además no hay nada a medias.
    fn libre(&self) -> Fallible<Rc<Fragmentos>> {
        let interno = self.interno()?;
        if self.actualizando.get() {
            return Err(Error::InvalidState(None));
        }
        Ok(interno)
    }

    fn guardado(interno: &Fragmentos) -> f64 {
        interno
            .guardado()
            .iter()
            .map(|(desde, hasta)| hasta - desde)
            .sum()
    }

    fn dar(&self, interno: &Fragmentos, datos: &[u8]) -> bool {
        self.segundos_antes.set(Self::guardado(interno));
        self.recibido.set(self.recibido.get() + datos.len() as f64);
        self.avisos.poner(Some(Trusted::new(self)));
        if let Err(error) = interno.anadir(datos) {
            warn!("Windows no ha aceptado un fragmento: {error}");
            self.avisos.poner(None);
            return false;
        }
        true
    }

    /// Windows ha terminado con lo último que se le pidió.
    fn acabar(&self, cx: &mut JSContext, bien: bool) {
        if !self.actualizando.get() {
            return;
        }
        let Ok(interno) = self.interno() else {
            return;
        };
        let pendiente = self.pendiente.borrow_mut().take();
        if let Some(datos) = pendiente {
            if !self.dar(&interno, &datos) {
                self.fallar(cx);
            }
            return;
        }
        let nuevos = Self::guardado(&interno) - self.segundos_antes.get();
        self.segundos.set(self.segundos.get() + nuevos.max(0.));
        if !bien {
            self.fallar(cx);
            return;
        }
        self.actualizando.set(false);
        let destino = self.upcast::<EventTarget>();
        destino.fire_event(cx, Atom::from("update"));
        destino.fire_event(cx, Atom::from("updateend"));
    }

    /// <https://w3c.github.io/media-source/#sourcebuffer-append-error>
    fn fallar(&self, cx: &mut JSContext) {
        self.actualizando.set(false);
        let destino = self.upcast::<EventTarget>();
        destino.fire_event(cx, atom!("error"));
        destino.fire_event(cx, Atom::from("updateend"));
        if self.fuente.abierta() {
            self.fuente.terminar(Some(EndOfStreamError::Decode));
        }
    }

    /// Hasta dónde borrar para que quepa algo más. `Err` si no hay de dónde quitar.
    fn hacer_sitio(&self, interno: &Fragmentos, nuevo: usize) -> Fallible<Option<f64>> {
        if self.segundos.get() <= 0. {
            return Ok(None);
        }
        let por_segundo = self.recibido.get() / self.segundos.get();
        let sobra = Self::guardado(interno) * por_segundo + nuevo as f64 - self.tope;
        if sobra <= 0. {
            return Ok(None);
        }
        let ahora = self.fuente.elemento().map_or(0., |e| *e.CurrentTime());
        match interno.guardado().first() {
            Some((desde, _)) if desde + 1. < ahora - YA_VISTO => Ok(Some(ahora - YA_VISTO)),
            _ => Err(Self::sin_sitio()),
        }
    }

    fn poner_ventana(&self, interno: &Fragmentos, desde: f64, hasta: f64) -> ErrorResult {
        self.ventana_desde.set(desde);
        self.ventana_hasta.set(hasta);
        interno
            .poner_ventana(desde, hasta)
            .map_err(|_| Error::InvalidState(None))
    }
}

impl SourceBufferMethods<crate::DomTypeHolder> for SourceBuffer {
    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-mode>
    fn Mode(&self) -> AppendMode {
        self.modo.get()
    }

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-mode>
    fn SetMode(&self, modo: AppendMode) -> ErrorResult {
        let interno = self.libre()?;
        self.fuente.reabrir();
        if modo == self.modo.get() {
            return Ok(());
        }
        interno
            .poner_secuencia(modo == AppendMode::Sequence)
            .map_err(|_| Error::InvalidState(None))?;
        self.modo.set(modo);
        Ok(())
    }

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-updating>
    fn Updating(&self) -> bool {
        self.actualizando.get()
    }

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-buffered>
    fn GetBuffered(&self, cx: &mut JSContext) -> Fallible<DomRoot<TimeRanges>> {
        let mut tramos = TimeRangesContainer::default();
        for (desde, hasta) in self.interno()?.guardado() {
            let _ = tramos.add(desde, hasta);
        }
        Ok(TimeRanges::new(cx, self.global().as_window(), tramos))
    }

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-timestampoffset>
    fn TimestampOffset(&self) -> Finite<f64> {
        Finite::wrap(self.desfase.get())
    }

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-timestampoffset>
    fn SetTimestampOffset(&self, desfase: Finite<f64>) -> ErrorResult {
        let interno = self.libre()?;
        self.fuente.reabrir();
        interno
            .poner_desfase(*desfase)
            .map_err(|_| Error::InvalidState(None))?;
        self.desfase.set(*desfase);
        Ok(())
    }

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-appendwindowstart>
    fn AppendWindowStart(&self) -> Finite<f64> {
        Finite::wrap(self.ventana_desde.get())
    }

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-appendwindowstart>
    fn SetAppendWindowStart(&self, desde: Finite<f64>) -> ErrorResult {
        let interno = self.libre()?;
        if *desde < 0. || *desde >= self.ventana_hasta.get() {
            return Err(Error::Type(c"The append window is not valid".to_owned()));
        }
        self.poner_ventana(&interno, *desde, self.ventana_hasta.get())
    }

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-appendwindowend>
    fn AppendWindowEnd(&self) -> f64 {
        self.ventana_hasta.get()
    }

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-appendwindowend>
    fn SetAppendWindowEnd(&self, hasta: f64) -> ErrorResult {
        let interno = self.libre()?;
        if hasta.is_nan() || hasta <= self.ventana_desde.get() {
            return Err(Error::Type(c"The append window is not valid".to_owned()));
        }
        self.poner_ventana(&interno, self.ventana_desde.get(), hasta)
    }

    event_handler!(updatestart, GetOnupdatestart, SetOnupdatestart);
    event_handler!(update, GetOnupdate, SetOnupdate);
    event_handler!(updateend, GetOnupdateend, SetOnupdateend);
    event_handler!(error, GetOnerror, SetOnerror);
    event_handler!(abort, GetOnabort, SetOnabort);

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-appendbuffer>
    fn AppendBuffer(&self, cx: &mut JSContext, datos: ArrayBufferViewOrArrayBuffer) -> ErrorResult {
        let interno = self.libre()?;
        self.fuente.reabrir();
        let datos = get_buffer_source_slice(&datos, cx.no_gc());
        let sitio = self.hacer_sitio(&interno, datos.len())?;
        self.actualizando.set(true);
        self.avisar("updatestart");
        if datos.is_empty() {
            let este = Trusted::new(self);
            self.global()
                .task_manager()
                .media_element_task_source()
                .queue(task!(fragmento_vacio: move |cx| {
                    este.root().acabar(cx, true);
                }));
            return Ok(());
        }
        if let Some(hasta) = sitio {
            *self.pendiente.borrow_mut() = Some(datos.to_vec());
            self.avisos.poner(Some(Trusted::new(self)));
            if interno.borrar(0., hasta).is_ok() {
                return Ok(());
            }
            self.avisos.poner(None);
            *self.pendiente.borrow_mut() = None;
        }
        if !self.dar(&interno, datos) {
            self.actualizando.set(false);
            return Err(Self::sin_sitio());
        }
        Ok(())
    }

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-abort>
    fn Abort(&self) -> ErrorResult {
        let interno = self.interno()?;
        if !self.fuente.abierta() {
            return Err(Error::InvalidState(None));
        }
        self.avisos.poner(None);
        *self.pendiente.borrow_mut() = None;
        if let Err(error) = interno.abortar() {
            debug!("No se ha podido cancelar el fragmento: {error}");
        }
        if self.actualizando.replace(false) {
            self.avisar("abort");
            self.avisar("updateend");
        }
        if self.ventana_desde.get() != 0. || self.ventana_hasta.get().is_finite() {
            self.poner_ventana(&interno, 0., f64::INFINITY)?;
        }
        Ok(())
    }

    /// <https://w3c.github.io/media-source/#dom-sourcebuffer-remove>
    fn Remove(&self, desde: Finite<f64>, hasta: f64) -> ErrorResult {
        let interno = self.libre()?;
        if *desde < 0. || hasta.is_nan() || hasta <= *desde {
            return Err(Error::Type(c"The range is not valid".to_owned()));
        }
        self.fuente.reabrir();
        self.actualizando.set(true);
        self.avisar("updatestart");
        // Borrar no cuenta como segundos nuevos.
        self.segundos_antes.set(f64::MAX);
        self.avisos.poner(Some(Trusted::new(self)));
        if let Err(error) = interno.borrar(*desde, hasta.min(1e7)) {
            debug!("No se ha podido borrar: {error}");
            self.avisos.poner(None);
            self.actualizando.set(false);
            self.avisar("update");
            self.avisar("updateend");
        }
        Ok(())
    }
}
