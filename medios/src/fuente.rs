//! Reproducción por fragmentos (`MediaSource`): la página descarga el vídeo a trozos,
//! con la calidad que le conviene, y se los va dando al reproductor. Es como funcionan
//! YouTube, Twitch y la mayoría de webs de vídeo.
//!
//! El trabajo lo hace `IMFMediaSourceExtension`, la pieza de Windows pensada para esto.

use std::sync::{Arc, Mutex, PoisonError};

use windows::Win32::Media::MediaFoundation::*;
use windows::core::{BSTR, HRESULT, IUnknown, Interface, Result, implement};

use crate::{Libre, fabrica};

pub trait OyenteFuente: Send + Sync {
    fn abierta(&self);
    fn terminada(&self);
    fn cerrada(&self);
}

pub trait OyenteFragmentos: Send + Sync {
    /// Ha terminado de procesar lo último que se le dio.
    fn listo(&self, bien: bool);
}

#[implement(IMFMediaSourceExtensionNotify)]
struct AvisosFuente(Arc<dyn OyenteFuente>);

impl IMFMediaSourceExtensionNotify_Impl for AvisosFuente_Impl {
    fn OnSourceOpen(&self) {
        self.0.abierta();
    }
    fn OnSourceEnded(&self) {
        self.0.terminada();
    }
    fn OnSourceClose(&self) {
        self.0.cerrada();
    }
}

#[implement(IMFSourceBufferNotify)]
struct AvisosFragmentos {
    oyente: Arc<dyn OyenteFragmentos>,
    fallo: std::sync::atomic::AtomicBool,
}

impl IMFSourceBufferNotify_Impl for AvisosFragmentos_Impl {
    fn OnUpdateStart(&self) {}
    fn OnAbort(&self) {}
    fn OnError(&self, codigo: HRESULT) {
        log::warn!("Windows no ha podido leer un fragmento: {codigo:?}");
        self.fallo.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    fn OnUpdate(&self) {}
    fn OnUpdateEnd(&self) {
        let fallo = self.fallo.swap(false, std::sync::atomic::Ordering::SeqCst);
        self.oyente.listo(!fallo);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Estado {
    Cerrada,
    Abierta,
    Terminada,
}

pub struct Fuente {
    interna: Libre<IMFMediaSourceExtension>,
    pub(crate) medidas: Medidas,
}

/// Ancho y alto que anuncia el propio vídeo. Windows tarda en saberlos y mientras
/// responde 1920x1080.
pub(crate) type Medidas = Arc<Mutex<Option<(u32, u32)>>>;

impl Fuente {
    pub fn nueva(oyente: Arc<dyn OyenteFuente>) -> Result<Self> {
        let avisos: IMFMediaSourceExtensionNotify = AvisosFuente(oyente).into();
        unsafe {
            let mut atributos = None;
            MFCreateAttributes(&mut atributos, 3)?;
            let atributos = atributos.ok_or_else(windows::core::Error::empty)?;
            atributos.SetUnknown(&MF_MSE_CALLBACK, &avisos)?;
            atributos.SetUINT32(&MF_MSE_VP9_SUPPORT, MF_MSE_VP9_SUPPORT_ON.0 as u32)?;
            atributos.SetUINT32(&MF_MSE_OPUS_SUPPORT, MF_MSE_OPUS_SUPPORT_ON.0 as u32)?;
            let interna = fabrica()?
                .cast::<IMFMediaEngineClassFactoryEx>()?
                .CreateMediaSourceExtension(0, &atributos)?;
            Ok(Self {
                interna: Libre(interna),
                medidas: Medidas::default(),
            })
        }
    }

    pub(crate) fn objeto(&self) -> Result<IUnknown> {
        self.interna.0.cast()
    }

    pub fn anadir(&self, tipo: &str, oyente: Arc<dyn OyenteFragmentos>) -> Result<Fragmentos> {
        let avisos: IMFSourceBufferNotify = AvisosFragmentos {
            oyente,
            fallo: Default::default(),
        }
        .into();
        let tipo = crate::limpiar_tipo(tipo, true).ok_or(MF_E_UNSUPPORTED_FORMAT)?;
        let interno = unsafe { self.interna.0.AddSourceBuffer(&BSTR::from(&tipo), &avisos)? };
        Ok(Fragmentos {
            interno: Libre(interno),
            medidas: self.medidas.clone(),
        })
    }

    pub fn quitar(&self, fragmentos: &Fragmentos) -> Result<()> {
        unsafe { self.interna.0.RemoveSourceBuffer(&fragmentos.interno.0) }
    }

    pub fn estado(&self) -> Estado {
        match unsafe { self.interna.0.GetReadyState() } {
            MF_MSE_READY_OPEN => Estado::Abierta,
            MF_MSE_READY_ENDED => Estado::Terminada,
            _ => Estado::Cerrada,
        }
    }

    /// Hasta dónde se puede retroceder en un directo; `None` lo deja sin límite.
    pub fn poner_directo(&self, tramo: Option<(f64, f64)>) -> Result<()> {
        let interna = self
            .interna
            .0
            .cast::<IMFMediaSourceExtensionLiveSeekableRange>()?;
        match tramo {
            Some((desde, hasta)) => unsafe { interna.SetLiveSeekableRange(desde, hasta) },
            None => unsafe { interna.ClearLiveSeekableRange() },
        }
    }

    pub fn duracion(&self) -> f64 {
        unsafe { self.interna.0.GetDuration() }
    }

    pub fn poner_duracion(&self, segundos: f64) -> Result<()> {
        unsafe { self.interna.0.SetDuration(segundos) }
    }

    /// `None` si ha ido bien; si no, si el fallo fue de red o de descodificación.
    pub fn terminar(&self, fallo: Option<bool>) -> Result<()> {
        let motivo = match fallo {
            None => MF_MSE_ERROR_NOERROR,
            Some(true) => MF_MSE_ERROR_NETWORK,
            Some(false) => MF_MSE_ERROR_DECODE,
        };
        unsafe { self.interna.0.SetEndOfStream(motivo) }
    }
}

/// Un `SourceBuffer`.
pub struct Fragmentos {
    interno: Libre<IMFSourceBuffer>,
    medidas: Medidas,
}

impl Fragmentos {
    pub fn anadir(&self, datos: &[u8]) -> Result<()> {
        if let Some(medidas) = medidas_anunciadas(&datos[..datos.len().min(8192)]) {
            *self.medidas.lock().unwrap_or_else(PoisonError::into_inner) = Some(medidas);
        }
        unsafe { self.interno.0.Append(datos) }
    }

    pub fn abortar(&self) -> Result<()> {
        unsafe { self.interno.0.Abort() }
    }

    pub fn borrar(&self, desde: f64, hasta: f64) -> Result<()> {
        unsafe { self.interno.0.Remove(desde, hasta) }
    }

    pub fn guardado(&self) -> Vec<(f64, f64)> {
        unsafe { self.interno.0.GetBuffered() }
            .map(|tramos| crate::motor::tramos(&tramos))
            .unwrap_or_default()
    }

    pub fn poner_desfase(&self, segundos: f64) -> Result<()> {
        unsafe { self.interno.0.SetTimeStampOffset(segundos) }
    }

    pub fn poner_ventana(&self, desde: f64, hasta: f64) -> Result<()> {
        unsafe {
            self.interno.0.SetAppendWindowStart(desde)?;
            self.interno.0.SetAppendWindowEnd(hasta)
        }
    }

    pub fn poner_secuencia(&self, secuencia: bool) -> Result<()> {
        let modo = if secuencia {
            MF_MSE_APPEND_MODE_SEQUENCE
        } else {
            MF_MSE_APPEND_MODE_SEGMENTS
        };
        unsafe {
            self.interno
                .0
                .cast::<IMFSourceBufferAppendMode>()?
                .SetAppendMode(modo)
        }
    }
}

/// Busca el ancho y el alto en la cabecera de un vídeo MP4 o WebM.
fn medidas_anunciadas(inicio: &[u8]) -> Option<(u32, u32)> {
    let validas = |ancho: u32, alto: u32| {
        (16..=16384).contains(&ancho).then_some(())?;
        (16..=16384).contains(&alto).then_some((ancho, alto))
    };
    if inicio.get(4..8) == Some(b"ftyp") || inicio.get(4..8) == Some(b"moov") {
        return inicio.windows(36).find_map(|caja| {
            let tipo = &caja[..4];
            [b"avc1", b"avc3", b"hvc1", b"hev1", b"vp09", b"av01", b"dvh1"]
                .iter()
                .any(|marca| tipo == *marca)
                .then_some(())?;
            // Seis bytes reservados a cero: descarta que las letras salgan por casualidad.
            (caja[4..10] == [0; 6]).then_some(())?;
            let numero = |en: usize| u16::from_be_bytes([caja[en], caja[en + 1]]) as u32;
            validas(numero(28), numero(30))
        });
    }
    if inicio.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        // PixelWidth (B0) y PixelHeight (BA), números de uno o dos bytes.
        let buscar = |marca: u8, otra: u8| {
            inicio.windows(8).find_map(|v| {
                let (numero, siguiente) = match v {
                    [m, 0x82, a, b, resto @ ..] if *m == marca => {
                        (u16::from_be_bytes([*a, *b]) as u32, resto[0])
                    },
                    [m, 0x81, a, resto @ ..] if *m == marca => (*a as u32, resto[0]),
                    _ => return None,
                };
                (otra == 0 || siguiente == otra || numero >= 16).then_some(numero)
            })
        };
        return validas(buscar(0xB0, 0xBA)?, buscar(0xBA, 0)?);
    }
    None
}

#[cfg(test)]
mod pruebas {
    use super::medidas_anunciadas;

    #[test]
    fn lee_las_medidas() {
        let mut mp4 = b"\0\0\0\x10ftypiso5\0\0\0\0\0\0\0\x56avc1".to_vec();
        mp4.extend([0; 24]);
        mp4.extend([0x02, 0x80, 0x01, 0x68]);
        mp4.extend([0; 20]);
        assert_eq!(medidas_anunciadas(&mp4), Some((640, 360)));
        let mut webm = vec![0x1A, 0x45, 0xDF, 0xA3, 0, 0, 0xE0, 0x88];
        webm.extend([0xB0, 0x82, 0x07, 0x80, 0xBA, 0x82, 0x04, 0x38, 0, 0, 0, 0]);
        assert_eq!(medidas_anunciadas(&webm), Some((1920, 1080)));
        assert_eq!(medidas_anunciadas(b"nada"), None);
    }
}

pub(crate) fn admite(tipo: &str) -> bool {
    let Some(tipo) = crate::limpiar_tipo(tipo, true) else {
        return false;
    };
    struct Nadie;
    impl OyenteFuente for Nadie {
        fn abierta(&self) {}
        fn terminada(&self) {}
        fn cerrada(&self) {}
    }
    static CONSULTA: std::sync::OnceLock<Option<Fuente>> = std::sync::OnceLock::new();
    CONSULTA
        .get_or_init(|| Fuente::nueva(Arc::new(Nadie)).ok())
        .as_ref()
        .is_some_and(|fuente| unsafe {
            fuente.interna.0.IsTypeSupported(&BSTR::from(&tipo)).as_bool()
        })
}
