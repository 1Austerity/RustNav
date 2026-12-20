//! El sonido que fabrica la propia página (Web Audio), que es el de casi todos los juegos.
//!
//! - `Salida`: lo lleva a los altavoces, siguiendo al dispositivo predeterminado.
//! - `descodificar`: convierte un archivo de sonido completo en muestras.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW,
    WaitForSingleObject,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{Error, HSTRING, Interface, Result, w};

use crate::flujo::extension;

/// Muestras por canal que se tienen preparadas: unos 23 ms. Con menos hay cortes; con
/// más, el sonido llega tarde al juego.
const PREPARADAS: usize = 1024;
/// Cada cuánto se mira si se han enchufado unos auriculares.
const REVISAR: Duration = Duration::from_secs(2);

fn bloquear<T>(cerrojo: &Mutex<T>) -> MutexGuard<'_, T> {
    cerrojo.lock().unwrap_or_else(PoisonError::into_inner)
}

type Avisar = Box<dyn Fn() + Send + Sync>;

struct Comun {
    frecuencia: u32,
    /// Muestras en estéreo, intercaladas.
    cola: Mutex<VecDeque<f32>>,
    /// Pide más muestras.
    avisar: Avisar,
    mudo: bool,
}

impl Comun {
    /// Saca lo que haya hasta llenar `destino` y pide más.
    fn sacar(&self, destino: &mut [f32]) -> usize {
        let cuantas = {
            let mut cola = bloquear(&self.cola);
            let cuantas = cola.len().min(destino.len());
            for (sitio, muestra) in destino.iter_mut().zip(cola.drain(..cuantas)) {
                *sitio = if self.mudo { 0. } else { muestra.clamp(-1., 1.) };
            }
            cuantas
        };
        (self.avisar)();
        cuantas
    }
}

/// Una salida de sonido. Solo ocupa un hilo y el dispositivo mientras suena.
pub struct Salida {
    comun: Arc<Comun>,
    sonando: Mutex<Option<Arc<AtomicBool>>>,
}

impl Salida {
    /// `avisar` se llama cada vez que caben más muestras. Con `mudo` todo funciona igual,
    /// pero no se oye (para las pruebas automáticas).
    pub fn nueva(frecuencia: f32, mudo: bool, avisar: Avisar) -> Self {
        Self {
            comun: Arc::new(Comun {
                frecuencia: (frecuencia.round() as u32).clamp(3_000, 384_000),
                cola: Mutex::new(VecDeque::with_capacity(PREPARADAS * 4)),
                avisar,
                mudo,
            }),
            sonando: Mutex::new(None),
        }
    }

    pub fn tocar(&self) {
        let mut sonando = bloquear(&self.sonando);
        if sonando.is_some() {
            return;
        }
        let sigue = Arc::new(AtomicBool::new(true));
        let (comun, seguir) = (self.comun.clone(), sigue.clone());
        let hilo = std::thread::Builder::new()
            .name("sonido".into())
            .spawn(move || mantener(&comun, &seguir));
        match hilo {
            Ok(_) => *sonando = Some(sigue),
            Err(error) => log::warn!("No se ha podido poner en marcha el sonido: {error}"),
        }
    }

    pub fn parar(&self) {
        if let Some(sigue) = bloquear(&self.sonando).take() {
            sigue.store(false, Ordering::Release);
        }
    }

    pub fn lleno(&self) -> bool {
        bloquear(&self.comun.cola).len() >= PREPARADAS * 2
    }

    /// Añade muestras en estéreo, intercaladas.
    pub fn llegar(&self, muestras: impl IntoIterator<Item = f32>) {
        bloquear(&self.comun.cola).extend(muestras);
    }
}

impl Drop for Salida {
    fn drop(&mut self) {
        self.parar();
    }
}

/// Suena hasta que se pida parar. Si no hay altavoces, el tiempo corre igual: los juegos
/// miden con él y, si se detuviera, se quedarían esperando.
fn mantener(comun: &Comun, sigue: &AtomicBool) {
    let _ = crate::fabrica();
    while sigue.load(Ordering::Acquire) {
        match Dispositivo::abrir(comun.frecuencia).and_then(|d| d.sonar(comun, sigue)) {
            Ok(()) => {},
            Err(error) => {
                log::debug!("Sin salida de sonido: {error}");
                en_silencio(comun, sigue);
            },
        }
    }
}

fn en_silencio(comun: &Comun, sigue: &AtomicBool) {
    let inicio = Instant::now();
    let mut hechas = 0;
    let mut vacias = Vec::new();
    while sigue.load(Ordering::Acquire) && inicio.elapsed() < REVISAR {
        std::thread::sleep(Duration::from_millis(10));
        let tocan = (inicio.elapsed().as_secs_f64() * comun.frecuencia as f64) as usize;
        vacias.resize((tocan - hechas) * 2, 0.);
        comun.sacar(&mut vacias);
        hechas = tocan;
    }
}

struct Suceso(HANDLE);

impl Drop for Suceso {
    fn drop(&mut self) {
        // SAFETY: es nuestro y nadie más lo cierra.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct Dispositivo {
    enumerador: IMMDeviceEnumerator,
    id: Option<HSTRING>,
    cliente: IAudioClient,
    destino: IAudioRenderClient,
    caben: u32,
    suceso: Suceso,
}

fn identificar(dispositivo: &IMMDevice) -> Option<HSTRING> {
    // SAFETY: Windows devuelve un texto terminado en cero que hay que liberar.
    unsafe {
        let texto = dispositivo.GetId().ok()?;
        let id = texto.to_hstring();
        CoTaskMemFree(Some(texto.0.cast()));
        Some(id)
    }
}

impl Dispositivo {
    fn abrir(frecuencia: u32) -> Result<Self> {
        // SAFETY: llamadas normales a la interfaz de sonido de Windows, todas desde el
        // hilo que la usa; `formato` vive durante `Initialize`.
        unsafe {
            let enumerador: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dispositivo = enumerador.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let cliente: IAudioClient = dispositivo.Activate(CLSCTX_ALL, None)?;
            const FLOTANTE: u16 = 3;
            let formato = WAVEFORMATEX {
                wFormatTag: FLOTANTE,
                nChannels: 2,
                nSamplesPerSec: frecuencia,
                nAvgBytesPerSec: frecuencia * 8,
                nBlockAlign: 8,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            cliente.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK |
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM |
                    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                0,
                0,
                &formato,
                None,
            )?;
            let suceso = Suceso(CreateEventW(None, false, false, None)?);
            cliente.SetEventHandle(suceso.0)?;
            Ok(Self {
                id: identificar(&dispositivo),
                enumerador,
                caben: cliente.GetBufferSize()?,
                destino: cliente.GetService()?,
                cliente,
                suceso,
            })
        }
    }

    fn sigue_siendo_el_elegido(&self) -> bool {
        // SAFETY: consulta sin efectos.
        let actual = unsafe { self.enumerador.GetDefaultAudioEndpoint(eRender, eConsole) };
        actual.is_ok_and(|actual| identificar(&actual) == self.id)
    }

    /// Termina bien si se pide parar o si el usuario cambia de altavoces.
    fn sonar(&self, comun: &Comun, sigue: &AtomicBool) -> Result<()> {
        // SAFETY: Windows presta `GetBuffer` (alineado para f32 y del tamaño pedido) hasta
        // `ReleaseBuffer`, y solo se escribe en él entre las dos llamadas.
        unsafe {
            let mut tarea = 0;
            let prioridad = AvSetMmThreadCharacteristicsW(w!("Audio"), &mut tarea);
            let resultado = (|| {
                self.cliente.Start()?;
                let mut revisado = Instant::now();
                while sigue.load(Ordering::Acquire) {
                    if WaitForSingleObject(self.suceso.0, 500) != WAIT_OBJECT_0 {
                        // No pide nada: lo han desconectado sin avisar.
                        self.cliente.GetCurrentPadding()?;
                    }
                    let libres = self.caben - self.cliente.GetCurrentPadding()?;
                    let hay = (bloquear(&comun.cola).len() / 2) as u32;
                    let cuantas = libres.min(hay);
                    if cuantas > 0 {
                        let sitio = self.destino.GetBuffer(cuantas)?;
                        let sitio =
                            std::slice::from_raw_parts_mut(sitio.cast::<f32>(), cuantas as usize * 2);
                        let puestas = comun.sacar(sitio);
                        sitio[puestas..].fill(0.);
                        self.destino.ReleaseBuffer(cuantas, 0)?;
                    } else {
                        (comun.avisar)();
                    }
                    if revisado.elapsed() > REVISAR {
                        revisado = Instant::now();
                        if !self.sigue_siendo_el_elegido() {
                            break;
                        }
                    }
                }
                self.cliente.Stop()
            })();
            if let Ok(prioridad) = prioridad {
                let _ = AvRevertMmThreadCharacteristics(prioridad);
            }
            resultado
        }
    }
}

/// Muestras por canal.
pub type Canales = Vec<Vec<f32>>;

/// Memoria máxima de un sonido descodificado: una hora en estéreo.
const MUESTRAS_MAXIMAS: usize = 2 * 48_000 * 3_600;

/// Los juegos piden cientos de sonidos a la vez; esto evita que se haga todo de golpe.
struct Turnos {
    libres: Mutex<usize>,
    cambio: Condvar,
}

static TURNOS: Turnos = Turnos {
    libres: Mutex::new(4),
    cambio: Condvar::new(),
};

struct Turno;

impl Turno {
    fn esperar() -> Self {
        let mut libres = bloquear(&TURNOS.libres);
        while *libres == 0 {
            libres = TURNOS
                .cambio
                .wait(libres)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *libres -= 1;
        Self
    }
}

impl Drop for Turno {
    fn drop(&mut self) {
        *bloquear(&TURNOS.libres) += 1;
        TURNOS.cambio.notify_one();
    }
}

/// Convierte un archivo de sonido entero en muestras a `frecuencia`.
pub fn descodificar(datos: &[u8], frecuencia: f32) -> std::result::Result<Canales, String> {
    let _turno = Turno::esperar();
    let (canales, original) = match wav(datos) {
        Some(listo) => listo,
        None if datos.starts_with(b"OggS") => ogg(datos).map_err(|error| error.to_string())?,
        None => con_windows(datos).map_err(|error| error.to_string())?,
    };
    if canales.is_empty() || canales[0].is_empty() {
        return Err("no tiene sonido".into());
    }
    Ok(canales
        .into_iter()
        .map(|canal| cambiar_frecuencia(canal, original as f64, frecuencia as f64))
        .collect())
}

/// Los WAV corrientes se leen directamente: son los efectos más cortos y abundantes.
fn wav(datos: &[u8]) -> Option<(Canales, u32)> {
    if datos.get(..4)? != b"RIFF" || datos.get(8..12)? != b"WAVE" {
        return None;
    }
    let de16 = |b: &[u8], i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?));
    let de32 = |b: &[u8], i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let mut formato = None;
    let mut resto = datos.get(12..)?;
    loop {
        let nombre = resto.get(..4)?;
        let largo = de32(resto, 4)? as usize;
        let cuerpo = resto.get(8..)?;
        // Muchos WAV hechos al vuelo no dicen bien cuánto miden.
        let trozo = &cuerpo[..largo.min(cuerpo.len())];
        if nombre == b"fmt " {
            let mut tipo = de16(trozo, 0)?;
            if tipo == 0xFFFE {
                tipo = de16(trozo, 24)?;
            }
            formato = Some((tipo, de16(trozo, 2)? as usize, de32(trozo, 4)?, de16(trozo, 14)?));
        } else if nombre == b"data" {
            let (tipo, canales, frecuencia, bits) = formato?;
            if !(1..=32).contains(&canales) || frecuencia == 0 {
                return None;
            }
            let leer: fn(&[u8]) -> f32 = match (tipo, bits) {
                (1, 8) => |b| (b[0] as f32 - 128.) / 128.,
                (1, 16) => |b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32_768.,
                (1, 24) => |b| i32::from_le_bytes([0, b[0], b[1], b[2]]) as f32 / 2_147_483_648.,
                (1, 32) => {
                    |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.
                },
                (3, 32) => |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                _ => return None,
            };
            let ancho = bits as usize / 8;
            let cuadros = trozo.chunks_exact(ancho * canales);
            if cuadros.len() * canales > MUESTRAS_MAXIMAS {
                return None;
            }
            let mut salida = vec![Vec::with_capacity(cuadros.len()); canales];
            for cuadro in cuadros {
                for (canal, muestra) in salida.iter_mut().zip(cuadro.chunks_exact(ancho)) {
                    canal.push(leer(muestra));
                }
            }
            return Some((salida, frecuencia));
        }
        resto = cuerpo.get(largo.checked_add(largo & 1)?..)?;
    }
}

fn fallo(motivo: &str) -> Error {
    Error::new(MF_E_UNSUPPORTED_BYTESTREAM_TYPE, motivo)
}

/// Vorbis y Opus: Windows los entiende, pero no dentro de un archivo Ogg.
fn ogg(datos: &[u8]) -> Result<(Canales, u32)> {
    let webm = crate::ogg::a_webm(datos).ok_or_else(|| fallo("Ogg no admitido"))?;
    let (mut canales, frecuencia) = con_windows(&webm.datos)?;
    if let Some(muestras) = webm.muestras
        && frecuencia == webm.frecuencia
    {
        for canal in &mut canales {
            // Según el descodificador, el principio sobrante puede venir ya quitado.
            let total = canal.len() as u64;
            let sobran = webm.sobran.min(total.saturating_sub(muestras));
            canal.drain(..sobran as usize);
            canal.truncate(muestras as usize);
        }
    }
    Ok((canales, frecuencia))
}

/// MP3, AAC, WebM y FLAC, con los descodificadores de Windows.
fn con_windows(datos: &[u8]) -> Result<(Canales, u32)> {
    let tipo = match extension(datos).ok_or_else(|| fallo("formato desconocido"))? {
        "mp4" => w!("audio/mp4"),
        "webm" => w!("audio/webm"),
        "flac" => w!("audio/flac"),
        "wav" => w!("audio/wav"),
        "aac" => w!("audio/aac"),
        _ => w!("audio/mpeg"),
    };
    crate::fabrica()?;
    // SAFETY: `SHCreateMemStream` copia los datos; el resto son llamadas normales a Media
    // Foundation y lo que se lee de cada trozo se copia antes de devolverlo.
    unsafe {
        let memoria = SHCreateMemStream(Some(datos)).ok_or_else(Error::from_thread)?;
        let bytes = MFCreateMFByteStreamOnStream(&memoria)?;
        bytes
            .cast::<IMFAttributes>()?
            .SetString(&MF_BYTESTREAM_CONTENT_TYPE, tipo)?;
        let lector = MFCreateSourceReaderFromByteStream(&bytes, None)?;
        let todas = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
        let sonido = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        lector.SetStreamSelection(todas, false)?;
        lector.SetStreamSelection(sonido, true)?;
        let pedido = MFCreateMediaType()?;
        pedido.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        pedido.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        lector.SetCurrentMediaType(sonido, None, &pedido)?;

        let mut canales: Canales = Vec::new();
        let mut frecuencia = 0;
        loop {
            let (mut avisos, mut muestra) = (0, None);
            lector.ReadSample(sonido, 0, None, Some(&mut avisos), None, Some(&mut muestra))?;
            let cambia = avisos & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0;
            // El tipo definitivo (por ejemplo, AAC con frecuencia doblada) solo se sabe
            // después de descodificar el primer trozo.
            if canales.is_empty() || cambia {
                let tipo = lector.GetCurrentMediaType(sonido)?;
                let cuantos = tipo.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize;
                let nueva = tipo.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
                if canales.is_empty() || canales[0].is_empty() {
                    if !(1..=32).contains(&cuantos) || nueva == 0 {
                        return Err(fallo("canales no admitidos"));
                    }
                    canales = vec![Vec::new(); cuantos];
                    frecuencia = nueva;
                } else if cuantos != canales.len() || nueva != frecuencia {
                    break;
                }
            }
            if let Some(muestra) = muestra {
                let trozo = muestra.ConvertToContiguousBuffer()?;
                let (mut inicio, mut largo) = (std::ptr::null_mut(), 0);
                trozo.Lock(&mut inicio, None, Some(&mut largo))?;
                let leidas = std::slice::from_raw_parts(inicio, largo as usize);
                let cuantos = canales.len();
                for (i, cuatro) in leidas.chunks_exact(4).enumerate() {
                    let valor = f32::from_le_bytes([cuatro[0], cuatro[1], cuatro[2], cuatro[3]]);
                    canales[i % cuantos].push(valor);
                }
                trozo.Unlock()?;
                if canales[0].len() * cuantos > MUESTRAS_MAXIMAS {
                    return Err(fallo("demasiado largo"));
                }
            }
            if avisos & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
        }
        // Un archivo cortado puede dejar un canal con una muestra de más.
        let minimo = canales.iter().map(Vec::len).min().unwrap_or(0);
        canales.iter_mut().for_each(|canal| canal.truncate(minimo));
        Ok((canales, frecuencia))
    }
}

/// Cambia la frecuencia de muestreo con un filtro seno cardinal en ventana de Hann.
fn cambiar_frecuencia(canal: Vec<f32>, de: f64, a: f64) -> Vec<f32> {
    if (de - a).abs() < 0.5 {
        return canal;
    }
    const LADO: f64 = 16.;
    /// Posiciones intermedias calculadas de antemano.
    const FASES: usize = 512;
    let paso = de / a;
    // Al bajar la frecuencia hay que quitar los agudos que ya no caben.
    let corte = (1. / paso).min(1.);
    let radio = (LADO / corte).ceil() as isize;
    let ancho = (2 * radio) as usize;
    let mut filtro = vec![0f32; ancho * (FASES + 1)];
    for fase in 0..=FASES {
        let fila = &mut filtro[fase * ancho..][..ancho];
        for (i, peso) in fila.iter_mut().enumerate() {
            let x = (i as isize - radio + 1) as f64 - fase as f64 / FASES as f64;
            let ventana = if x.abs() < radio as f64 {
                0.5 + 0.5 * (std::f64::consts::PI * x / radio as f64).cos()
            } else {
                0.
            };
            let y = std::f64::consts::PI * x * corte;
            let seno = if y.abs() < 1e-9 { 1. } else { y.sin() / y };
            *peso = (seno * ventana * corte) as f32;
        }
        let suma: f32 = fila.iter().sum();
        fila.iter_mut().for_each(|peso| *peso /= suma);
    }
    let total = (canal.len() as f64 / paso).round().max(1.) as usize;
    let mut salida = Vec::with_capacity(total);
    for i in 0..total {
        let donde = i as f64 * paso;
        let entero = donde.floor();
        let fase = ((donde - entero) * FASES as f64).round() as usize;
        let fila = &filtro[fase * ancho..][..ancho];
        let primero = entero as isize - radio + 1;
        let mut suma = 0.;
        if primero >= 0 && primero as usize + ancho <= canal.len() {
            let tramo = &canal[primero as usize..][..ancho];
            suma = tramo.iter().zip(fila).map(|(m, p)| m * p).sum();
        } else {
            for (j, peso) in fila.iter().enumerate() {
                let k = primero + j as isize;
                if k >= 0 && (k as usize) < canal.len() {
                    suma += canal[k as usize] * peso;
                }
            }
        }
        salida.push(suma);
    }
    salida
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn tono(frecuencia: f64, muestreo: f64, cuantas: usize) -> Vec<f32> {
        (0..cuantas)
            .map(|i| (std::f64::consts::TAU * frecuencia * i as f64 / muestreo).sin() as f32)
            .collect()
    }

    #[test]
    fn cambia_de_frecuencia_sin_deformar() {
        for (de, a) in [(22_050., 44_100.), (48_000., 44_100.), (44_100., 48_000.), (96_000., 8_000.)] {
            let salida = cambiar_frecuencia(tono(440., de, de as usize), de, a);
            assert_eq!(salida.len(), a as usize);
            let esperado = tono(440., a, a as usize);
            let peor = salida[500..a as usize - 500]
                .iter()
                .zip(&esperado[500..])
                .map(|(x, y)| (x - y).abs())
                .fold(0., f32::max);
            assert!(peor < 0.01, "{de} -> {a}: {peor}");
        }
    }

    #[test]
    fn lee_wav() {
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0".to_vec();
        wav.extend(44_100u32.to_le_bytes());
        wav.extend(176_400u32.to_le_bytes());
        wav.extend(b"\x04\0\x10\0data");
        wav.extend(u32::MAX.to_le_bytes());
        for muestra in [i16::MIN, 0, 16_384, -16_384] {
            wav.extend(muestra.to_le_bytes());
        }
        assert_eq!(
            descodificar(&wav, 44_100.).unwrap(),
            vec![vec![-1., 0.5], vec![0., -0.5]]
        );
        for corte in 0..wav.len() {
            let _ = super::wav(&wav[..corte]);
        }
        assert!(descodificar(b"esto no es sonido", 44_100.).is_err());
    }

    #[test]
    fn pide_y_consume() {
        let (tx, rx) = std::sync::mpsc::channel();
        let salida = Salida::nueva(44_100., true, Box::new(move || {
            let _ = tx.send(());
        }));
        salida.tocar();
        let inicio = Instant::now();
        let mut puestas = 0;
        while inicio.elapsed() < Duration::from_secs(1) {
            while !salida.lleno() {
                salida.llegar([0.; 256]);
                puestas += 128;
            }
            rx.recv_timeout(Duration::from_millis(600)).unwrap();
        }
        assert!((40_000..56_000).contains(&puestas), "{puestas}");
    }
}
