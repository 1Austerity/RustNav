//! Un reproductor: envuelve `IMFMediaEngine`, el `<video>` que trae Windows.
//!
//! El sonido sale directamente por Windows. Los fotogramas los recoge un hilo propio y
//! los entrega ya en memoria para que el motor de la página los dibuje.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, RECT};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{BOOL, BSTR, Error, IUnknown, Interface, OutRef, Ref, Result, implement};

use crate::claves::{Claves, OyenteCifrado};
use crate::flujo::{Datos, Flujo, extension};
use crate::fuente::{Fuente, Medidas};
use crate::grafica::Grafica;
use crate::protegido::{HUECO, Manilla, Sitio};
use crate::{Libre, fabrica};

/// Tamaño máximo con el que se recogen los fotogramas. El original se sigue
/// descodificando entero; solo se reduce la copia que se dibuja.
pub const LADO_MAYOR: u32 = 1920;
/// Cada cuánto se informa de por dónde va.
/// Lo que se espera al primer fotograma antes de dar el vídeo por listo sin él.
const ESPERA_FOTOGRAMA: Duration = Duration::from_millis(500);
const CADA_POSICION: Duration = Duration::from_millis(100);

pub struct Fotograma {
    pub ancho: u32,
    pub alto: u32,
    /// BGRA, sin relleno entre filas.
    pub datos: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pista {
    /// Segundos; infinito si es una emisión en directo.
    pub duracion: f64,
    /// Ancho y alto, si tiene imagen.
    pub video: Option<(u32, u32)>,
    pub audio: bool,
}

/// Lo que el reproductor cuenta a quien lo usa. Se llama desde hilos de Windows.
pub trait Oyente: Send + Sync {
    fn pista(&self, pista: Pista);
    fn duracion(&self, segundos: f64);
    fn fotograma(&self, fotograma: Fotograma);
    fn posicion(&self, segundos: f64);
    fn reproduciendo(&self, si: bool);
    /// Se ha quedado sin datos y espera.
    fn esperando(&self);
    fn puede_seguir(&self);
    fn saltado(&self, segundos: f64);
    fn terminado(&self);
    fn fallo(&self, motivo: String);
    /// Hay que descargar el archivo desde este byte; después, `Motor::confirmar`.
    fn pedir_desde(&self, byte: u64);
}

enum Aviso {
    Evento(u32, usize, u32),
    Datos,
    /// Lo que se ha abierto está cifrado.
    Protegido,
    Situado,
    Salir,
}

#[implement(IMFMediaEngineNotify)]
struct Avisos(Mutex<Sender<Aviso>>);

impl IMFMediaEngineNotify_Impl for Avisos_Impl {
    fn EventNotify(&self, evento: u32, dato: usize, codigo: u32) -> Result<()> {
        let _ = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(Aviso::Evento(evento, dato, codigo));
        Ok(())
    }
}

/// Entrega a Windows la fuente por fragmentos cuando la busca por su dirección.
#[implement(IMFMediaEngineExtension)]
struct Extension(Arc<Mutex<Option<Libre<IUnknown>>>>);

impl IMFMediaEngineExtension_Impl for Extension_Impl {
    fn CanPlayType(&self, _: BOOL, _: &BSTR) -> Result<MF_MEDIA_ENGINE_CANPLAY> {
        Ok(MF_MEDIA_ENGINE_CANPLAY_NOT_SUPPORTED)
    }

    fn BeginCreateObject(
        &self,
        _: &BSTR,
        _: Ref<IMFByteStream>,
        tipo: MF_OBJECT_TYPE,
        cancelar: OutRef<IUnknown>,
        aviso: Ref<IMFAsyncCallback>,
        dato: Ref<IUnknown>,
    ) -> Result<()> {
        let _ = cancelar.write(None);
        if tipo != MF_OBJECT_MEDIASOURCE {
            return Err(E_NOTIMPL.into());
        }
        let fuente = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(fuente) = fuente.as_ref() else {
            return Err(E_INVALIDARG.into());
        };
        unsafe {
            let resultado = MFCreateAsyncResult(&fuente.0, aviso.as_ref(), dato.as_ref())?;
            MFInvokeCallback(&resultado)
        }
    }

    fn CancelObjectCreation(&self, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }

    fn EndCreateObject(&self, resultado: Ref<IMFAsyncResult>) -> Result<IUnknown> {
        unsafe {
            let resultado = resultado.ok()?;
            resultado.GetStatus()?;
            resultado.GetObject()
        }
    }
}

/// Avisa de que el contenido está cifrado, para que la página consiga la clave.
#[implement(IMFMediaEngineEMENotify)]
struct AvisosCifrado(Cifrado, Mutex<Sender<Aviso>>);

type Cifrado = Arc<Mutex<Option<Arc<dyn OyenteCifrado>>>>;

impl AvisosCifrado {
    fn oyente(&self) -> Option<Arc<dyn OyenteCifrado>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl IMFMediaEngineEMENotify_Impl for AvisosCifrado_Impl {
    fn Encrypted(&self, datos: *const u8, largo: u32, tipo: &BSTR) {
        let _ = self
            .1
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(Aviso::Protegido);
        let Some(oyente) = self.oyente() else {
            return;
        };
        let datos = if datos.is_null() {
            Vec::new()
        } else {
            // SAFETY: Windows garantiza `largo` bytes mientras dura la llamada.
            unsafe { std::slice::from_raw_parts(datos, largo as usize) }.to_vec()
        };
        oyente.cifrado(tipo.to_string(), datos);
    }
    fn WaitingForKey(&self) {
        if let Some(oyente) = self.oyente() {
            oyente.espera_clave();
        }
    }
}

struct Interno {
    motor: Libre<IMFMediaEngineEx>,
    oyente: Arc<dyn Oyente>,
    avisar: Mutex<Sender<Aviso>>,
    fuente: Arc<Mutex<Option<Libre<IUnknown>>>>,
    /// Solo los vídeos que son un archivo.
    datos: Mutex<Option<Arc<Datos>>>,
    con_fuente: AtomicBool,
    medidas: Mutex<Option<Medidas>>,
    cifrado: Cifrado,
    /// La imagen de un vídeo que solo puede dibujar Windows.
    imagen: Mutex<Option<Arc<Manilla>>>,
    sitio: Mutex<Option<Sitio>>,
}

pub struct Motor {
    interno: Arc<Interno>,
}

impl Motor {
    pub fn nuevo(con_imagen: bool, oyente: Arc<dyn Oyente>) -> Result<Self> {
        let fabrica = fabrica()?;
        let (avisar, recibir) = channel();
        let avisos: IMFMediaEngineNotify = Avisos(Mutex::new(avisar.clone())).into();
        let fuente = Arc::new(Mutex::new(None));
        let extension: IMFMediaEngineExtension = Extension(fuente.clone()).into();
        let cifrado = Cifrado::default();
        let avisos_cifrado: IMFMediaEngineEMENotify = AvisosCifrado(cifrado.clone(), Mutex::new(avisar.clone())).into();
        let grafica = if con_imagen { Some(Grafica::nueva()?) } else { None };
        let motor = unsafe {
            let mut atributos = None;
            MFCreateAttributes(&mut atributos, 7)?;
            let atributos = atributos.ok_or_else(Error::empty)?;
            atributos.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &avisos)?;
            atributos.SetUnknown(&MF_MEDIA_ENGINE_EXTENSION, &extension)?;
            atributos.SetUnknown(&MF_MEDIA_ENGINE_EME_CALLBACK, &avisos_cifrado)?;
            // Solo da permiso: el proceso protegido no arranca hasta que hay claves.
            atributos.SetUINT32(
                &MF_MEDIA_ENGINE_CONTENT_PROTECTION_FLAGS,
                MF_MEDIA_ENGINE_ENABLE_PROTECTED_CONTENT.0 as u32,
            )?;
            atributos.SetGUID(
                &MF_MEDIA_ENGINE_BROWSER_COMPATIBILITY_MODE,
                &MF_MEDIA_ENGINE_BROWSER_COMPATIBILITY_MODE_IE_EDGE,
            )?;
            let mut opciones = MF_MEDIA_ENGINE_DISABLE_LOCAL_PLUGINS.0 as u32;
            if let Some(grafica) = &grafica {
                atributos.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &grafica.gestor)?;
                atributos.SetUINT32(
                    &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
                    DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
                )?;
            } else {
                opciones |= MF_MEDIA_ENGINE_AUDIOONLY.0 as u32;
            }
            fabrica
                .CreateInstance(opciones, &atributos)?
                .cast::<IMFMediaEngineEx>()?
        };
        let interno = Arc::new(Interno {
            motor: Libre(motor),
            oyente,
            avisar: Mutex::new(avisar),
            fuente,
            datos: Mutex::default(),
            con_fuente: AtomicBool::new(false),
            medidas: Mutex::default(),
            cifrado,
            imagen: Mutex::default(),
            sitio: Mutex::default(),
        });
        let del_hilo = interno.clone();
        let grafica = grafica.map(Libre);
        std::thread::Builder::new()
            .name("video".into())
            .spawn(move || Hilo::nuevo(del_hilo, grafica).seguir(recibir))
            .map_err(|_| Error::empty())?;
        Ok(Self { interno })
    }

    /// Reproduce lo que la página vaya metiendo en `fuente`.
    pub fn abrir_fuente(&self, fuente: &Fuente) -> Result<()> {
        *self.interno.fuente.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(Libre(fuente.objeto()?));
        *self.interno.medidas.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(fuente.medidas.clone());
        self.interno.con_fuente.store(true, Ordering::SeqCst);
        unsafe {
            let _ = self.interno.motor.0.SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC);
            self.interno.motor.0.SetSource(&BSTR::from("fuente:pagina"))
        }
    }

    pub(crate) fn escuchar_cifrado(&self, oyente: Arc<dyn OyenteCifrado>) {
        *self.interno.cifrado.lock().unwrap_or_else(PoisonError::into_inner) = Some(oyente);
    }

    pub(crate) fn situar(&self, sitio: Option<Sitio>) -> bool {
        let mut anterior = self.interno.sitio.lock().unwrap_or_else(PoisonError::into_inner);
        if *anterior == sitio {
            return false;
        }
        *anterior = sitio;
        drop(anterior);
        self.avisar(Aviso::Situado);
        true
    }

    pub(crate) fn es_protegido(&self) -> bool {
        self.interno.imagen.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }

    /// La imagen y su sitio, si se enseña en `vista`.
    pub(crate) fn protegido(&self, vista: &str) -> Option<(Arc<Manilla>, Sitio)> {
        let sitio = self.interno.sitio.lock().unwrap_or_else(PoisonError::into_inner).clone()?;
        if sitio.vista != vista {
            return None;
        }
        let imagen = self.interno.imagen.lock().unwrap_or_else(PoisonError::into_inner).clone()?;
        Some((imagen, sitio))
    }

    /// Las claves con las que descifrar lo que se reproduzca.
    pub(crate) fn poner_claves(&self, claves: Option<&Claves>) -> Result<()> {
        let motor = self.interno.motor.0.cast::<IMFMediaEngineEME>()?;
        let claves = claves.map(|claves| claves.objeto().cast::<IMFMediaKeys>()).transpose()?;
        unsafe { motor.SetMediaKeys(claves.as_ref()) }
    }

    /// Los datos de un vídeo que es un solo archivo. Se prepara con el primer trozo.
    fn datos(&self) -> Arc<Datos> {
        let mut datos = self.interno.datos.lock().unwrap_or_else(PoisonError::into_inner);
        datos
            .get_or_insert_with(|| {
                let oyente = self.interno.oyente.clone();
                Datos::nuevos(Box::new(move |byte| oyente.pedir_desde(byte)))
            })
            .clone()
    }

    pub fn tamano(&self, bytes: u64) {
        self.datos().tamano(bytes);
    }

    /// Si el servidor deja descargar desde la mitad, se puede parar y seguir después.
    pub fn con_partes(&self, si: bool) {
        self.datos().con_partes(si);
    }

    /// Devuelve `false` si ya hay bastante y conviene dejar de descargar.
    pub fn llegar(&self, datos: Vec<u8>) -> bool {
        let seguir = self.datos().llegar(datos);
        self.avisar(Aviso::Datos);
        seguir
    }

    pub fn fin_de_datos(&self) {
        self.datos().terminar();
        self.avisar(Aviso::Datos);
    }

    pub fn confirmar(&self, byte: u64, bien: bool) {
        self.datos().confirmar(byte, bien);
    }

    fn avisar(&self, aviso: Aviso) {
        let _ = self
            .interno
            .avisar
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(aviso);
    }

    pub fn reproducir(&self) -> Result<()> {
        if !self.interno.con_fuente.load(Ordering::SeqCst) {
            self.datos().empezar();
        }
        unsafe { self.interno.motor.0.Play() }
    }

    pub fn pausar(&self) -> Result<()> {
        unsafe { self.interno.motor.0.Pause() }
    }

    pub fn en_pausa(&self) -> bool {
        unsafe { self.interno.motor.0.IsPaused().as_bool() }
    }

    pub fn saltar(&self, segundos: f64) -> Result<()> {
        unsafe { self.interno.motor.0.SetCurrentTime(segundos) }
    }

    pub fn silenciar(&self, si: bool) -> Result<()> {
        unsafe { self.interno.motor.0.SetMuted(si) }
    }

    pub fn silenciado(&self) -> bool {
        unsafe { self.interno.motor.0.GetMuted().as_bool() }
    }

    pub fn poner_volumen(&self, volumen: f64) -> Result<()> {
        unsafe { self.interno.motor.0.SetVolume(volumen.clamp(0., 1.)) }
    }

    pub fn volumen(&self) -> f64 {
        unsafe { self.interno.motor.0.GetVolume() }
    }

    pub fn poner_velocidad(&self, velocidad: f64) -> Result<()> {
        unsafe {
            self.interno.motor.0.SetDefaultPlaybackRate(velocidad)?;
            self.interno.motor.0.SetPlaybackRate(velocidad)
        }
    }

    pub fn velocidad(&self) -> f64 {
        unsafe { self.interno.motor.0.GetPlaybackRate() }
    }

    pub fn guardado(&self) -> Vec<(f64, f64)> {
        if !self.interno.con_fuente.load(Ordering::SeqCst) {
            let duracion = unsafe { self.interno.motor.0.GetDuration() };
            if !duracion.is_finite() {
                return Vec::new();
            }
            return self
                .datos()
                .descargado()
                .into_iter()
                .map(|(a, b)| (a * duracion, b * duracion))
                .collect();
        }
        unsafe { self.interno.motor.0.GetBuffered() }
            .map(|t| tramos(&t))
            .unwrap_or_default()
    }

    pub fn saltable(&self) -> Vec<(f64, f64)> {
        unsafe { self.interno.motor.0.GetSeekable() }
            .map(|t| tramos(&t))
            .unwrap_or_default()
    }

    pub fn elegir(&self, flujo: u32, si: bool) -> Result<()> {
        unsafe {
            self.interno.motor.0.SetStreamSelection(flujo, si)?;
            self.interno.motor.0.ApplyStreamSelections()
        }
    }

    pub fn cerrar(&self) {
        self.avisar(Aviso::Salir);
    }
}

impl Drop for Motor {
    fn drop(&mut self) {
        self.cerrar();
    }
}

pub(crate) fn tramos(tramos: &IMFMediaTimeRange) -> Vec<(f64, f64)> {
    unsafe {
        (0..tramos.GetLength())
            .filter_map(|i| Some((tramos.GetStart(i).ok()?, tramos.GetEnd(i).ok()?)))
            .filter(|(a, b)| a.is_finite() && b >= a)
            .collect()
    }
}

struct Hilo {
    interno: Arc<Interno>,
    grafica: Option<Libre<Grafica>>,
    pista: Option<Pista>,
    abierto: bool,
    reproduciendo: bool,
    ultima: Instant,
    suceso: Instant,
    protegido: bool,
    /// Medidas del último hueco pintado.
    hueco: (u32, u32),
    con_fotograma: bool,
    /// Desde cuándo se puede reproducir, si aún falta el primer fotograma.
    puede_seguir: Option<Instant>,
}

impl Hilo {
    fn nuevo(interno: Arc<Interno>, grafica: Option<Libre<Grafica>>) -> Self {
        Self {
            interno,
            grafica,
            pista: None,
            abierto: false,
            reproduciendo: false,
            ultima: Instant::now(),
            suceso: Instant::now(),
            protegido: false,
            hueco: (0, 0),
            con_fotograma: false,
            puede_seguir: None,
        }
    }

    fn seguir(mut self, recibir: Receiver<Aviso>) {
        loop {
            // Parado no gasta nada: solo despierta si pasa algo.
            let espera = if self.puede_seguir.is_some() {
                Duration::from_millis(5)
            } else if self.reproduciendo {
                Duration::from_millis(if self.con_imagen() { 8 } else { 50 })
            } else if self.con_imagen() && self.suceso.elapsed() < Duration::from_secs(5) {
                // Tras un salto, el fotograma llega un poco después.
                Duration::from_millis(60)
            } else {
                Duration::from_secs(3600)
            };
            match recibir.recv_timeout(espera) {
                Ok(Aviso::Salir) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(Aviso::Datos) => self.abrir(),
                Ok(Aviso::Protegido) => self.proteger(),
                Ok(Aviso::Situado) => self.ajustar(),
                Ok(Aviso::Evento(evento, dato, codigo)) => {
                    self.suceso = Instant::now();
                    self.evento(MF_MEDIA_ENGINE_EVENT(evento as i32), dato, codigo);
                },
                Err(RecvTimeoutError::Timeout) => {},
            }
            self.imagen();
            if let Some(desde) = self.puede_seguir &&
                (self.con_fotograma || desde.elapsed() >= ESPERA_FOTOGRAMA)
            {
                self.puede_seguir = None;
                self.interno.oyente.puede_seguir();
            }
            if self.reproduciendo && self.ultima.elapsed() >= CADA_POSICION {
                self.ultima = Instant::now();
                self.interno.oyente.posicion(self.ahora());
            }
        }
        if let Some(datos) = &*self.interno.datos.lock().unwrap_or_else(PoisonError::into_inner) {
            datos.cerrar();
        }
        // Lo protegido ocupa sitio en la tarjeta gráfica, que tiene poco para todo el equipo.
        *self.interno.imagen.lock().unwrap_or_else(PoisonError::into_inner) = None;
        unsafe {
            let _ = self.interno.motor.0.Shutdown();
        }
    }

    fn con_imagen(&self) -> bool {
        self.pista.as_ref().is_some_and(|pista| pista.video.is_some())
    }

    fn ahora(&self) -> f64 {
        unsafe { self.interno.motor.0.GetCurrentTime() }
    }

    /// Con los primeros bytes ya se sabe el formato y se puede empezar.
    fn abrir(&mut self) {
        if self.abierto {
            return;
        }
        let Some(mut datos) = self.interno.datos.lock().unwrap_or_else(PoisonError::into_inner).clone()
        else {
            return;
        };
        let inicio = datos.principio();
        if inicio.len() < 12 {
            return;
        }
        let mut extension = extension(&inicio);
        if extension == Some("ogg") {
            // Windows no abre archivos Ogg: se espera a tenerlo entero, que son sonidos
            // cortos, y se le da como WebM.
            let Some(entero) = datos.entero() else {
                datos.con_partes(false);
                datos.empezar();
                return;
            };
            extension = None;
            if let Some(webm) = crate::ogg::a_webm(&entero) {
                let cambiado = Datos::nuevos(Box::new(|_| {}));
                cambiado.tamano(webm.datos.len() as u64);
                cambiado.llegar(webm.datos);
                cambiado.terminar();
                datos = cambiado.clone();
                *self.interno.datos.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(cambiado);
                extension = Some("webm");
            }
        }
        self.abierto = true;
        let Some(extension) = extension else {
            self.interno.oyente.fallo("formato no reconocido".into());
            return;
        };
        let flujo = Flujo::nuevo(&datos);
        let direccion = BSTR::from(format!("https://pagina.invalid/medio.{extension}"));
        let resultado = unsafe {
            let _ = self.interno.motor.0.SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC);
            self.interno
                .motor
                .0
                .SetSourceFromByteStream(&flujo, &direccion)
        };
        if let Err(error) = resultado {
            self.interno.oyente.fallo(error.message());
        }
    }

    fn evento(&mut self, evento: MF_MEDIA_ENGINE_EVENT, dato: usize, codigo: u32) {
        let oyente = self.interno.oyente.clone();
        log::debug!("reproductor: suceso {} en {:.2}", evento.0, self.ahora());
        match evento {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA | MF_MEDIA_ENGINE_EVENT_FORMATCHANGE => {
                let pista = self.leer_pista();
                if self.pista.as_ref() != Some(&pista) && evento == MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA {
                    self.pista = Some(pista.clone());
                    oyente.pista(pista);
                }
            },
            MF_MEDIA_ENGINE_EVENT_DURATIONCHANGE => {
                let duracion = unsafe { self.interno.motor.0.GetDuration() };
                if !duracion.is_nan() && self.pista.is_some() {
                    oyente.duracion(duracion);
                }
            },
            MF_MEDIA_ENGINE_EVENT_PLAYING => {
                self.reproduciendo = true;
                oyente.reproduciendo(true);
            },
            MF_MEDIA_ENGINE_EVENT_PAUSE => {
                self.reproduciendo = false;
                oyente.posicion(self.ahora());
                oyente.reproduciendo(false);
            },
            MF_MEDIA_ENGINE_EVENT_WAITING => oyente.esperando(),
            // Para la página, que se pueda reproducir incluye que ya haya algo que ver.
            MF_MEDIA_ENGINE_EVENT_CANPLAY | MF_MEDIA_ENGINE_EVENT_CANPLAYTHROUGH => {
                self.puede_seguir.get_or_insert_with(Instant::now);
                if !self.con_imagen() {
                    self.puede_seguir = None;
                    oyente.puede_seguir();
                }
            },
            // Si ya hay otro salto en marcha, cuenta ese.
            MF_MEDIA_ENGINE_EVENT_SEEKED
                if !unsafe { self.interno.motor.0.IsSeeking().as_bool() } =>
            {
                self.imagen();
                oyente.saltado(self.ahora())
            },
            MF_MEDIA_ENGINE_EVENT_ENDED => {
                self.reproduciendo = false;
                let mut duracion = unsafe { self.interno.motor.0.GetDuration() };
                // Las grabaciones entregadas a trozos no dicen cuánto duran: se sabe al llegar al
                // final. Sin decírselo, la página no daría el vídeo por terminado.
                if !duracion.is_finite() {
                    duracion = self.ahora();
                    oyente.duracion(duracion);
                }
                oyente.posicion(duracion);
                oyente.terminado();
            },
            MF_MEDIA_ENGINE_EVENT_ERROR => {
                self.reproduciendo = false;
                oyente.fallo(format!("error {dato} de Windows ({codigo:#010x})"));
            },
            _ => {},
        }
    }

    fn leer_pista(&self) -> Pista {
        let motor = &self.interno.motor.0;
        unsafe {
            let video = motor.HasVideo().as_bool().then(|| {
                let (mut ancho, mut alto) = (0, 0);
                let _ = motor.GetNativeVideoSize(Some(&mut ancho), Some(&mut alto));
                let anunciadas = self
                    .interno
                    .medidas
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .as_ref()
                    .and_then(|m| *m.lock().unwrap_or_else(PoisonError::into_inner));
                anunciadas.unwrap_or((ancho, alto))
            });
            Pista {
                duracion: motor.GetDuration(),
                video,
                audio: motor.HasAudio().as_bool(),
            }
        }
    }

    /// Desde ahora el vídeo lo dibuja Windows, que no deja copiar lo protegido.
    fn proteger(&mut self) {
        if self.protegido || self.grafica.is_none() {
            return;
        }
        match unsafe { self.interno.motor.0.EnableWindowlessSwapchainMode(true) } {
            Ok(()) => self.protegido = true,
            Err(error) => log::warn!("Windows no puede enseñar el vídeo protegido: {error}"),
        }
    }

    /// Da al vídeo el tamaño con el que se ve, para que no haya que estirarlo.
    fn ajustar(&self) {
        let sitio = self.interno.sitio.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let Some(sitio) = sitio.filter(|_| self.protegido) else {
            return;
        };
        let caja = RECT {
            left: 0,
            top: 0,
            right: sitio.ancho.round().max(1.) as i32,
            bottom: sitio.alto.round().max(1.) as i32,
        };
        if let Err(error) = unsafe { self.interno.motor.0.UpdateVideoStream(None, Some(&caja), None) } {
            log::debug!("el vídeo protegido no cambia de tamaño: {error}");
        }
    }

    /// Comparte la imagen la primera vez, y pinta su hueco cuando cambia de medidas.
    fn compartir(&mut self) {
        if !unsafe { hay_fotograma(&self.interno.motor.0) } {
            return;
        }
        let Some((ancho, alto)) = self.medidas() else {
            return;
        };
        if self.hueco == (ancho, alto) {
            return;
        }
        let mut imagen = self.interno.imagen.lock().unwrap_or_else(PoisonError::into_inner);
        if imagen.is_none() {
            match unsafe { self.interno.motor.0.GetVideoSwapchainHandle() } {
                Ok(manilla) if !manilla.is_invalid() => *imagen = Some(Arc::new(Manilla(manilla))),
                otro => {
                    log::debug!("todavía no hay imagen protegida: {otro:?}");
                    return;
                },
            }
        }
        drop(imagen);
        self.hueco = (ancho, alto);
        self.ajustar();
        let [rojo, verde, azul] = HUECO;
        let datos = [azul, verde, rojo, 255].repeat(ancho as usize * alto as usize);
        self.con_fotograma = true;
        self.interno.oyente.fotograma(Fotograma { ancho, alto, datos });
    }

    /// Las del vídeo, reducidas si pasan de `LADO_MAYOR`.
    fn medidas(&self) -> Option<(u32, u32)> {
        let (mut ancho, mut alto) = (0, 0);
        unsafe { self.interno.motor.0.GetNativeVideoSize(Some(&mut ancho), Some(&mut alto)) }.ok()?;
        if ancho == 0 || alto == 0 {
            return None;
        }
        let mayor = ancho.max(alto) as u64;
        if mayor > LADO_MAYOR as u64 {
            ancho = (ancho as u64 * LADO_MAYOR as u64 / mayor).max(2) as u32;
            alto = (alto as u64 * LADO_MAYOR as u64 / mayor).max(2) as u32;
        }
        Some((ancho, alto))
    }

    fn imagen(&mut self) {
        if self.protegido {
            return self.compartir();
        }
        let motor = &self.interno.motor.0;
        // `OnVideoStreamTick` falla si no hay fotograma nuevo (windows-rs convierte
        // S_FALSE en éxito con tiempo 0 repetido, que se filtra abajo).
        unsafe {
            if !hay_fotograma(motor) {
                return;
            }
            let Some((ancho, alto)) = self.medidas() else {
                return;
            };
            let Some(grafica) = &mut self.grafica else {
                return;
            };
            let caja = RECT {
                left: 0,
                top: 0,
                right: ancho as i32,
                bottom: alto as i32,
            };
            match grafica.0.recoger(ancho, alto, |textura| {
                motor.TransferVideoFrame(textura, None, &caja, None)
            }) {
                Ok(datos) => {
                    self.con_fotograma = true;
                    self.interno.oyente.fotograma(Fotograma { ancho, alto, datos })
                },
                Err(error) => log::debug!("fotograma perdido: {error}"),
            }
        }
    }
}

/// `S_OK` es fotograma nuevo y `S_FALSE` es que no lo hay; la versión de windows-rs no
/// los distingue.
unsafe fn hay_fotograma(motor: &IMFMediaEngineEx) -> bool {
    let motor: &IMFMediaEngine = motor;
    let mut tiempo = 0i64;
    unsafe {
        let tabla = Interface::vtable(motor);
        (tabla.OnVideoStreamTick)(Interface::as_raw(motor), &mut tiempo).0 == 0
    }
}

pub(crate) fn admite(tipo: &str) -> Option<bool> {
    let tipo = crate::limpiar_tipo(tipo, false)?;
    struct Nadie;
    impl Oyente for Nadie {
        fn pista(&self, _: Pista) {}
        fn duracion(&self, _: f64) {}
        fn fotograma(&self, _: Fotograma) {}
        fn posicion(&self, _: f64) {}
        fn reproduciendo(&self, _: bool) {}
        fn esperando(&self) {}
        fn puede_seguir(&self) {}
        fn saltado(&self, _: f64) {}
        fn terminado(&self) {}
        fn fallo(&self, _: String) {}
        fn pedir_desde(&self, _: u64) {}
    }
    static CONSULTA: std::sync::OnceLock<Option<Motor>> = std::sync::OnceLock::new();
    let motor = CONSULTA
        .get_or_init(|| Motor::nuevo(true, Arc::new(Nadie)).ok())
        .as_ref()?;
    match unsafe { motor.interno.motor.0.CanPlayType(&BSTR::from(&tipo)) } {
        Ok(MF_MEDIA_ENGINE_CANPLAY_PROBABLY) => Some(true),
        Ok(MF_MEDIA_ENGINE_CANPLAY_MAYBE) => Some(false),
        _ => None,
    }
}
