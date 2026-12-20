/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/media-source/#mediasource>.
//!
//! La página descarga el vídeo a trozos y se los da al reproductor. El estado que ve la
//! página se lleva aquí; el trabajo lo hace la pieza de Windows (`medios::Fuente`).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use dom_struct::dom_struct;
use js::context::JSContext;
use js::rust::HandleObject;
use medios::{Fuente, OyenteFuente};
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::reflect_dom_object_with_proto;
use stylo_atoms::Atom;

use crate::dom::bindings::codegen::Bindings::MediaSourceBinding::{
    EndOfStreamError, MediaSourceMethods, MediaSourceReadyState,
};
use crate::dom::bindings::error::{Error, ErrorResult, Fallible};
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::num::Finite;
use crate::dom::bindings::refcounted::Trusted;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::bindings::str::DOMString;
use crate::dom::eventtarget::EventTarget;
use crate::dom::html::htmlmediaelement::{HTMLMediaElement, MediaElementWeakRef};
use crate::dom::sourcebuffer::SourceBuffer;
use crate::dom::sourcebufferlist::SourceBufferList;
use crate::dom::timeranges::TimeRangesContainer;
use crate::dom::window::Window;
use crate::tasks::task_source::SendableTaskSource;

/// Recibe los avisos de Windows, que llegan desde otros hilos. La referencia a la página
/// solo se guarda mientras se espera a que la fuente se abra.
struct Avisos {
    destino: Mutex<Option<Trusted<MediaSource>>>,
    tareas: Mutex<SendableTaskSource>,
}

impl Avisos {
    fn soltar(&self) -> Option<Trusted<MediaSource>> {
        self.destino
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

impl OyenteFuente for Avisos {
    fn abierta(&self) {
        let Some(fuente) = self.soltar() else {
            return;
        };
        self.tareas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .queue(task!(fuente_abierta: move |cx| {
                let fuente = fuente.root();
                if fuente.interna().is_some() &&
                    fuente.estado.get() == MediaSourceReadyState::Closed
                {
                    fuente.estado.set(MediaSourceReadyState::Open);
                    fuente.upcast::<EventTarget>().fire_event(cx, Atom::from("sourceopen"));
                }
            }));
    }

    fn terminada(&self) {}

    fn cerrada(&self) {
        self.soltar();
    }
}

#[dom_struct]
pub(crate) struct MediaSource {
    eventtarget: EventTarget,
    estado: Cell<MediaSourceReadyState>,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    interna: DomRefCell<Option<Rc<Fuente>>>,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    avisos: DomRefCell<Option<Arc<Avisos>>>,
    fragmentos: Dom<SourceBufferList>,
    activos: Dom<SourceBufferList>,
    elemento: DomRefCell<Option<MediaElementWeakRef>>,
    /// <https://w3c.github.io/media-source/#live-seekable-range>
    directo: Cell<Option<(f64, f64)>>,
}

impl MediaSource {
    fn new_inherited(fragmentos: &SourceBufferList, activos: &SourceBufferList) -> MediaSource {
        MediaSource {
            eventtarget: EventTarget::new_inherited(),
            estado: Cell::new(MediaSourceReadyState::Closed),
            interna: DomRefCell::new(None),
            avisos: DomRefCell::new(None),
            fragmentos: Dom::from_ref(fragmentos),
            activos: Dom::from_ref(activos),
            elemento: DomRefCell::new(None),
            directo: Cell::new(None),
        }
    }

    pub(crate) fn interna(&self) -> Option<Rc<Fuente>> {
        self.interna.borrow().clone()
    }

    pub(crate) fn elemento(&self) -> Option<DomRoot<HTMLMediaElement>> {
        self.elemento.borrow().as_ref()?.root()
    }

    pub(crate) fn abierta(&self) -> bool {
        self.estado.get() == MediaSourceReadyState::Open
    }

    fn avisar(&self, suceso: &str) {
        self.global()
            .task_manager()
            .media_element_task_source()
            .queue_simple_event(self.upcast(), Atom::from(suceso));
    }

    /// Lo conecta al reproductor de un `<video>` o `<audio>`.
    /// <https://w3c.github.io/media-source/#mediasource-attach>
    pub(crate) fn conectar(&self, elemento: &HTMLMediaElement, reproductor: usize) -> bool {
        if self.interna.borrow().is_some() {
            return false;
        }
        let avisos = Arc::new(Avisos {
            destino: Mutex::new(Some(Trusted::new(self))),
            tareas: Mutex::new(
                self.global()
                    .task_manager()
                    .media_element_task_source()
                    .to_sendable(),
            ),
        });
        let interna = match Fuente::nueva(avisos.clone()) {
            Ok(interna) => Rc::new(interna),
            Err(error) => {
                warn!("No se ha podido crear la fuente de vídeo: {error}");
                avisos.soltar();
                return false;
            },
        };
        *self.interna.borrow_mut() = Some(interna.clone());
        *self.elemento.borrow_mut() = Some(MediaElementWeakRef::new(elemento));
        if !medios::conectar(reproductor, &interna) {
            avisos.soltar();
            *self.interna.borrow_mut() = None;
            return false;
        }
        *self.avisos.borrow_mut() = Some(avisos);
        true
    }

    /// <https://w3c.github.io/media-source/#mediasource-detach>
    pub(crate) fn desconectar(&self) {
        if let Some(avisos) = self.avisos.borrow_mut().take() {
            avisos.soltar();
        }
        *self.elemento.borrow_mut() = None;
        self.directo.set(None);
        for fragmentos in self.fragmentos.todos() {
            fragmentos.quitar();
            self.fragmentos.quitar(&fragmentos);
            self.activos.quitar(&fragmentos);
        }
        *self.interna.borrow_mut() = None;
        if self.estado.replace(MediaSourceReadyState::Closed) != MediaSourceReadyState::Closed {
            self.avisar("sourceclose");
        }
    }

    /// Dar más datos a una fuente ya terminada la vuelve a abrir.
    pub(crate) fn reabrir(&self) {
        if self.estado.get() == MediaSourceReadyState::Ended {
            self.estado.set(MediaSourceReadyState::Open);
            self.avisar("sourceopen");
        }
    }

    /// <https://w3c.github.io/media-source/#end-of-stream-algorithm>
    pub(crate) fn terminar(&self, fallo: Option<EndOfStreamError>) {
        let Some(interna) = self.interna() else {
            return;
        };
        self.estado.set(MediaSourceReadyState::Ended);
        self.avisar("sourceended");
        let fallo = fallo.map(|fallo| fallo == EndOfStreamError::Network);
        if let Err(error) = interna.terminar(fallo) {
            warn!("No se ha podido terminar la fuente de vídeo: {error}");
        }
    }

    /// Adónde se puede saltar, según lo que ya está descargado.
    /// <https://w3c.github.io/media-source/#htmlmediaelement-extensions>
    pub(crate) fn saltable(&self, guardado: &TimeRangesContainer) -> TimeRangesContainer {
        let mut saltable = TimeRangesContainer::default();
        let duracion = self.Duration();
        let tramo = if duracion.is_nan() {
            None
        } else if duracion.is_finite() {
            Some((0., duracion))
        } else {
            let extremos = guardado
                .len()
                .checked_sub(1)
                .and_then(|ultimo| Some((guardado.start(0).ok()?, guardado.end(ultimo).ok()?)));
            match (self.directo.get(), extremos) {
                (Some((desde, hasta)), Some((a, b))) => Some((desde.min(a), hasta.max(b))),
                (Some(directo), None) => Some(directo),
                (None, Some((_, b))) => Some((0., b)),
                (None, None) => None,
            }
        };
        if let Some((desde, hasta)) = tramo {
            let _ = saltable.add(desde, hasta);
        }
        saltable
    }

    fn ocupada(&self) -> bool {
        self.fragmentos.todos().iter().any(|f| f.ocupado())
    }

    /// La fuente, si está abierta y sin nada a medias.
    fn lista(&self) -> Fallible<Rc<Fuente>> {
        if !self.abierta() || self.ocupada() {
            return Err(Error::InvalidState(None));
        }
        self.interna().ok_or(Error::InvalidState(None))
    }
}

impl MediaSourceMethods<crate::DomTypeHolder> for MediaSource {
    /// <https://w3c.github.io/media-source/#dom-mediasource-constructor>
    fn Constructor(
        cx: &mut JSContext,
        window: &Window,
        proto: Option<HandleObject>,
    ) -> Fallible<DomRoot<MediaSource>> {
        let fragmentos = SourceBufferList::new(cx, window);
        let activos = SourceBufferList::new(cx, window);
        Ok(reflect_dom_object_with_proto(
            cx,
            Box::new(MediaSource::new_inherited(&fragmentos, &activos)),
            window,
            proto,
        ))
    }

    /// <https://w3c.github.io/media-source/#dom-mediasource-sourcebuffers>
    fn SourceBuffers(&self) -> DomRoot<SourceBufferList> {
        DomRoot::from_ref(&*self.fragmentos)
    }

    /// <https://w3c.github.io/media-source/#dom-mediasource-activesourcebuffers>
    fn ActiveSourceBuffers(&self) -> DomRoot<SourceBufferList> {
        DomRoot::from_ref(&*self.activos)
    }

    /// <https://w3c.github.io/media-source/#dom-mediasource-readystate>
    fn ReadyState(&self) -> MediaSourceReadyState {
        self.estado.get()
    }

    /// <https://w3c.github.io/media-source/#dom-mediasource-duration>
    fn Duration(&self) -> f64 {
        match self.interna() {
            Some(interna) if self.estado.get() != MediaSourceReadyState::Closed => {
                interna.duracion()
            },
            _ => f64::NAN,
        }
    }

    /// <https://w3c.github.io/media-source/#dom-mediasource-duration>
    fn SetDuration(&self, duracion: f64) -> ErrorResult {
        if duracion.is_nan() || duracion < 0. {
            return Err(Error::Type(
                c"The duration must not be negative or NaN".to_owned(),
            ));
        }
        let interna = self.lista()?;
        if interna.duracion() == duracion {
            return Ok(());
        }
        interna
            .poner_duracion(duracion)
            .map_err(|_| Error::InvalidState(None))
    }

    event_handler!(sourceopen, GetOnsourceopen, SetOnsourceopen);
    event_handler!(sourceended, GetOnsourceended, SetOnsourceended);
    event_handler!(sourceclose, GetOnsourceclose, SetOnsourceclose);

    /// <https://w3c.github.io/media-source/#dom-mediasource-canconstructindedicatedworker>
    fn CanConstructInDedicatedWorker(_: &Window) -> bool {
        false
    }

    /// <https://w3c.github.io/media-source/#dom-mediasource-addsourcebuffer>
    fn AddSourceBuffer(
        &self,
        cx: &mut JSContext,
        tipo: DOMString,
    ) -> Fallible<DomRoot<SourceBuffer>> {
        let tipo = tipo.str().to_string();
        if tipo.is_empty() {
            return Err(Error::Type(c"The type must not be empty".to_owned()));
        }
        if !medios::admite_fragmentos(&tipo) {
            return Err(Error::NotSupported(None));
        }
        let (true, Some(interna)) = (self.abierta(), self.interna()) else {
            return Err(Error::InvalidState(None));
        };
        let fragmentos = SourceBuffer::nuevo(cx, self, &interna, &tipo)?;
        self.fragmentos.anadir(&fragmentos);
        self.activos.anadir(&fragmentos);
        Ok(fragmentos)
    }

    /// <https://w3c.github.io/media-source/#dom-mediasource-removesourcebuffer>
    fn RemoveSourceBuffer(&self, fragmentos: &SourceBuffer) -> ErrorResult {
        if !self.fragmentos.quitar(fragmentos) {
            return Err(Error::NotFound(None));
        }
        self.activos.quitar(fragmentos);
        if let Some(interna) = self.interna() {
            fragmentos.quitar_de(&interna);
        }
        fragmentos.quitar();
        Ok(())
    }

    /// <https://w3c.github.io/media-source/#dom-mediasource-endofstream>
    fn EndOfStream(&self, fallo: Option<EndOfStreamError>) -> ErrorResult {
        self.lista()?;
        self.terminar(fallo);
        Ok(())
    }

    /// <https://w3c.github.io/media-source/#dom-mediasource-setliveseekablerange>
    fn SetLiveSeekableRange(&self, desde: Finite<f64>, hasta: Finite<f64>) -> ErrorResult {
        let (true, Some(interna)) = (self.abierta(), self.interna()) else {
            return Err(Error::InvalidState(None));
        };
        if *desde < 0. || *desde > *hasta {
            return Err(Error::Type(c"The range is not valid".to_owned()));
        }
        if let Err(error) = interna.poner_directo(Some((*desde, *hasta))) {
            warn!("No se ha podido fijar el tramo del directo: {error}");
        }
        self.directo.set(Some((*desde, *hasta)));
        Ok(())
    }

    /// <https://w3c.github.io/media-source/#dom-mediasource-clearliveseekablerange>
    fn ClearLiveSeekableRange(&self) -> ErrorResult {
        let (true, Some(interna)) = (self.abierta(), self.interna()) else {
            return Err(Error::InvalidState(None));
        };
        let _ = interna.poner_directo(None);
        self.directo.set(None);
        Ok(())
    }

    /// <https://w3c.github.io/media-source/#dom-mediasource-istypesupported>
    fn IsTypeSupported(_: &Window, tipo: DOMString) -> bool {
        medios::admite_fragmentos(&tipo.str())
    }
}
