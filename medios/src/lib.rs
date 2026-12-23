//! Vídeo y sonido de RustNav.
//!
//! Servo trae un reproductor vacío y, como alternativa, GStreamer (cientos de megas
//! que habría que instalar). Aquí se usa el que ya lleva Windows: Media Foundation.
//! Descodifica con la tarjeta gráfica y recibe las correcciones de seguridad con
//! Windows Update.
//!
//! - `motor`: un reproductor (`<video>` o `<audio>`).
//! - `claves`: contenido protegido (DRM) con PlayReady.
//! - `protegido`: pone en la ventana el vídeo que solo puede dibujar Windows.
//! - `flujo`: los datos que descarga la página, tal como los pide Windows.
//! - `fuente`: reproducción por fragmentos (`MediaSource`), la que usa YouTube.
//! - `grabador`: graba en MP4 lo que fabrica la página.
//! - `mandos`: los mandos de juego.
//! - `sonido`: los altavoces y los archivos de sonido para lo que fabrica la página.

pub mod claves;
mod flujo;
mod fuente;
mod grabador;
mod grafica;
pub mod mandos;
mod motor;
mod ogg;
pub mod protegido;
mod sonido;

pub use fuente::{Estado, Fragmentos, Fuente, OyenteFragmentos, OyenteFuente};
pub use grabador::{Canal, Formato, Grabador, Suceso};
pub use motor::{Fotograma, LADO_MAYOR, Motor, Oyente, Pista};
pub use sonido::{Salida, descodificar};

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFMediaEngineClassFactory, MF_VERSION, MFSTARTUP_FULL,
    MFStartup,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage};
use windows::core::Result;

/// Los objetos de Media Foundation se pueden usar desde cualquier hilo, pero las
/// envolturas de Rust no lo dicen.
pub(crate) struct Libre<T>(pub T);
// SAFETY: solo se envuelven objetos de Media Foundation y Direct3D 11 (con protección
// multihilo activada), que Microsoft documenta como de hilos libres.
unsafe impl<T> Send for Libre<T> {}
unsafe impl<T> Sync for Libre<T> {}

/// Los reproductores vivos, para que la página pueda conectarles una `Fuente`.
static MOTORES: Mutex<BTreeMap<usize, Weak<Motor>>> = Mutex::new(BTreeMap::new());

pub fn registrar(id: usize, motor: &Arc<Motor>) {
    let mut motores = MOTORES.lock().unwrap_or_else(PoisonError::into_inner);
    motores.retain(|_, motor| motor.strong_count() > 0);
    motores.insert(id, Arc::downgrade(motor));
}

fn motor(id: usize) -> Option<Arc<Motor>> {
    MOTORES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&id)
        .and_then(Weak::upgrade)
}

/// Quién quiere saber si lo que abre el reproductor `id` está cifrado.
pub fn escuchar_cifrado(id: usize, oyente: Arc<dyn claves::OyenteCifrado>) {
    if let Some(motor) = motor(id) {
        motor.escuchar_cifrado(oyente);
    }
}

/// Da al reproductor `id` las claves con las que descifrar, o se las quita.
pub fn poner_claves(id: usize, claves: Option<&claves::Claves>) -> bool {
    motor(id).is_some_and(|motor| match motor.poner_claves(claves) {
        Ok(()) => true,
        Err(error) => {
            log::warn!("No se han podido poner las claves: {error}");
            false
        },
    })
}

/// Conecta la fuente al reproductor `id`.
pub fn conectar(id: usize, fuente: &Fuente) -> bool {
    motor(id).is_some_and(|motor| match motor.abrir_fuente(fuente) {
        Ok(()) => true,
        Err(error) => {
            log::warn!("No se ha podido conectar la fuente: {error}");
            false
        },
    })
}

/// Arranca Media Foundation la primera vez que hace falta.
pub(crate) fn fabrica() -> Result<&'static IMFMediaEngineClassFactory> {
    static FABRICA: OnceLock<std::result::Result<Libre<IMFMediaEngineClassFactory>, windows::core::Error>> =
        OnceLock::new();
    FABRICA
        .get_or_init(|| unsafe {
            CoIncrementMTAUsage()?;
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER).map(Libre)
        })
        .as_ref()
        .map(|libre| &libre.0)
        .map_err(Clone::clone)
}

/// Deja solo lo que Windows entiende, o `None` si no se va a admitir.
///
/// Las páginas añaden medidas (`width=99999`) para averiguar hasta dónde se llega, y
/// Windows las pasa por alto y dice que sí a todo.
pub(crate) fn limpiar_tipo(tipo: &str, fragmentos: bool) -> Option<String> {
    let mut partes = tipo.split(';');
    let base = partes.next()?.trim().to_ascii_lowercase();
    let conocido = match base.as_str() {
        "video/mp4" | "audio/mp4" | "video/webm" | "audio/webm" => true,
        "audio/mpeg" | "audio/aac" => true,
        "video/x-m4v" | "audio/x-m4a" | "audio/mp3" | "audio/wav" | "audio/x-wav" |
        "audio/wave" | "audio/ogg" | "video/ogg" | "audio/flac" | "audio/x-flac" => !fragmentos,
        _ => false,
    };
    if !conocido {
        return None;
    }
    let mut limpio = base;
    for parte in partes {
        let Some((nombre, valor)) = parte.split_once('=') else {
            continue;
        };
        let valor = valor.trim().trim_matches('"');
        let hasta = |tope: f64| valor.parse::<f64>().is_ok_and(|n| n <= tope);
        let vale = match nombre.trim().to_ascii_lowercase().as_str() {
            "codecs" => {
                limpio.push_str(&format!("; codecs=\"{valor}\""));
                true
            },
            "width" | "height" => hasta(7680.),
            "framerate" => hasta(120.),
            "bitrate" => hasta(200_000_000.),
            "channels" => hasta(8.),
            // Los colores HDR se verían apagados: mejor la versión normal.
            "eotf" => valor == "bt709",
            "cryptoblockformat" => false,
            _ => true,
        };
        if !vale {
            return None;
        }
    }
    Some(limpio)
}

#[cfg(test)]
mod pruebas {
    use super::limpiar_tipo;

    #[test]
    fn tipos() {
        let vp9 = "video/webm; codecs=\"vp9\"";
        assert_eq!(limpiar_tipo(vp9, true).as_deref(), Some(vp9));
        assert_eq!(limpiar_tipo(&format!("{vp9}; width=1920"), true).as_deref(), Some(vp9));
        assert_eq!(limpiar_tipo(&format!("{vp9}; width=99999"), true), None);
        assert_eq!(limpiar_tipo(&format!("{vp9}; eotf=catavision"), true), None);
        assert_eq!(limpiar_tipo("application/vnd.apple.mpegurl", false), None);
        assert_eq!(limpiar_tipo("video/x-ms-wmv", false), None);
        assert!(limpiar_tipo("audio/ogg", false).is_some());
        assert!(limpiar_tipo("audio/ogg", true).is_none());
    }
}

/// `Some(true)` si seguro que se puede reproducir, `Some(false)` si quizá.
pub fn admite(tipo: &str) -> Option<bool> {
    motor::admite(tipo)
}

/// Lo mismo para la reproducción por fragmentos.
pub fn admite_fragmentos(tipo: &str) -> bool {
    fuente::admite(tipo)
}
