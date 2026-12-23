//! Graba en MP4 lo que fabrica una página (`MediaRecorder`), con los codificadores de Windows.
//!
//! El archivo sale por fragmentos y solo hacia delante, así que se puede ir entregando a trozos.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL};
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{BOOL, IUnknown, Interface, Ref, Result, implement};

/// Lo que admite el codificador de imagen de Windows.
const LADO_MENOR: u32 = 48;
const ANCHO_MAYOR: u32 = 4096;
const ALTO_MAYOR: u32 = 2304;
/// Imágenes que esperan al codificador. Con más, se pierden: es mejor saltarse una que llenar la
/// memoria si el equipo no llega.
const ESPERA_MAYOR: usize = 4;
/// El MP4 intercala imagen y sonido, y se queda esperando al que falte. Si uno de los dos calla más
/// que esto, se rellena.
const CALLADO: Duration = Duration::from_millis(1000);
/// Lo que puede bailar la llegada del sonido sin que sea un hueco.
const BAILE: Duration = Duration::from_millis(100);

/// Cada cuánto se entrega lo grabado, como poco.
const TRAMO_MENOR: Duration = Duration::from_millis(10);

/// Qué se graba, con sus bits por segundo.
#[derive(Clone, Copy, Debug, Default)]
pub struct Formato {
    pub imagen: Option<u32>,
    pub sonido: Option<u32>,
    /// Cada cuánto se entrega lo que haya. `None`: solo cuando se pida y al final.
    pub tramo: Option<Duration>,
}

pub enum Suceso {
    /// Lo grabado desde la entrega anterior.
    Datos(Vec<u8>),
    /// Lo mismo, y no habrá más.
    Fin(Vec<u8>),
    Fallo(String),
}

enum Orden {
    Imagen(Imagen),
    Sonido { momento: Duration, ritmo: u32, muestras: Vec<f32> },
    Cortar,
    Seguir,
    Terminar(Duration),
}

/// El tiempo de la grabación, que no corre en las pausas.
struct Reloj {
    llevado: Duration,
    /// `None` si está en pausa.
    desde: Option<Instant>,
}

impl Reloj {
    fn lleva(&self) -> Duration {
        self.llevado + self.desde.map(|desde| desde.elapsed()).unwrap_or_default()
    }
}

struct Imagen {
    momento: Duration,
    ancho: u32,
    alto: u32,
    /// BGRA, de arriba abajo.
    puntos: Vec<u8>,
}

/// Una grabación en marcha. Trabaja en su propio hilo.
pub struct Grabador {
    ordenes: Sender<Orden>,
    en_espera: Arc<AtomicUsize>,
    reloj: Arc<Mutex<Reloj>>,
}

impl Grabador {
    pub fn nuevo(formato: Formato, avisar: Box<dyn Fn(Suceso) + Send>) -> Self {
        let (ordenes, recibe) = mpsc::channel();
        let en_espera = Arc::new(AtomicUsize::new(0));
        let reloj = Arc::new(Mutex::new(Reloj {
            llevado: Duration::ZERO,
            desde: Some(Instant::now()),
        }));
        let (espera, tiempo) = (en_espera.clone(), reloj.clone());
        let hilo = std::thread::Builder::new().name("grabador".into());
        let trabajo = move || {
            if let Err(error) = trabajar(formato, &recibe, &espera, &tiempo, &avisar) {
                avisar(Suceso::Fallo(error.to_string()));
            }
        };
        if let Err(error) = hilo.spawn(trabajo) {
            log::warn!("No se puede grabar: {error}");
        }
        Self { ordenes, en_espera, reloj }
    }

    /// Si el codificador puede con otra imagen. Conviene mirarlo antes de copiarla.
    pub fn cabe(&self) -> bool {
        self.en_espera.load(Ordering::Relaxed) < ESPERA_MAYOR
    }

    /// Cuánto se lleva grabado, sin contar las pausas.
    pub fn lleva(&self) -> Duration {
        bloquear(&self.reloj).lleva()
    }

    /// `None` si está en pausa.
    fn ahora(&self) -> Option<Duration> {
        let reloj = bloquear(&self.reloj);
        reloj.desde.is_some().then(|| reloj.lleva())
    }

    pub fn pausar(&self) {
        let mut reloj = bloquear(&self.reloj);
        reloj.llevado = reloj.lleva();
        reloj.desde = None;
    }

    pub fn seguir(&self) {
        bloquear(&self.reloj).desde.get_or_insert_with(Instant::now);
        let _ = self.ordenes.send(Orden::Seguir);
    }

    /// Graba la imagen que se ve desde ahora. `puntos` es BGRA, de arriba abajo.
    pub fn imagen(&self, ancho: u32, alto: u32, puntos: Vec<u8>) {
        if let Some(momento) = self.ahora() {
            self.imagen_en(momento, ancho, alto, puntos);
        }
    }

    /// Graba lo que suena ahora. `muestras` va en estéreo, intercaladas.
    pub fn sonido(&self, ritmo: u32, muestras: Vec<f32>) {
        if let Some(momento) = self.ahora() {
            self.sonido_en(momento, ritmo, muestras);
        }
    }

    /// Acaba la grabación. Lo que falte por entregar llega con `Suceso::Fin`.
    pub fn terminar(&self) {
        self.terminar_en(self.lleva());
    }

    fn imagen_en(&self, momento: Duration, ancho: u32, alto: u32, puntos: Vec<u8>) {
        if ancho == 0 || alto == 0 || puntos.len() != ancho as usize * alto as usize * 4 {
            return;
        }
        self.en_espera.fetch_add(1, Ordering::Relaxed);
        let imagen = Imagen { momento, ancho, alto, puntos };
        let _ = self.ordenes.send(Orden::Imagen(imagen));
    }

    fn sonido_en(&self, momento: Duration, ritmo: u32, muestras: Vec<f32>) {
        let _ = self.ordenes.send(Orden::Sonido { momento, ritmo, muestras });
    }

    /// Pide lo grabado hasta ahora.
    pub fn cortar(&self) {
        let _ = self.ordenes.send(Orden::Cortar);
    }

    fn terminar_en(&self, momento: Duration) {
        let _ = self.ordenes.send(Orden::Terminar(momento));
    }
}

fn trabajar(
    formato: Formato,
    ordenes: &Receiver<Orden>,
    en_espera: &AtomicUsize,
    reloj: &Mutex<Reloj>,
    avisar: &dyn Fn(Suceso),
) -> Result<()> {
    crate::fabrica()?;
    let mut cinta = Cinta::nueva(formato);
    let tramo = formato.tramo.map(|tramo| tramo.max(TRAMO_MENOR));
    let mut entrega = tramo;
    loop {
        // En pausa no vence ningún plazo.
        let plazo = entrega.and_then(|entrega| {
            let reloj = bloquear(reloj);
            reloj.desde?;
            Some(entrega.saturating_sub(reloj.lleva()))
        });
        let orden = match plazo {
            Some(plazo) => ordenes.recv_timeout(plazo),
            None => ordenes.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let orden = match orden {
            Ok(orden) => orden,
            Err(RecvTimeoutError::Timeout) => {
                entrega = tramo.map(|tramo| bloquear(reloj).lleva() + tramo);
                let datos = cinta.archivo.sacar();
                if !datos.is_empty() {
                    avisar(Suceso::Datos(datos));
                }
                continue;
            },
            // Quien grababa ha desaparecido sin terminar: no hay a quién entregarlo.
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match orden {
            Orden::Seguir => {},
            Orden::Imagen(imagen) => {
                en_espera.fetch_sub(1, Ordering::Relaxed);
                cinta.imagen(&imagen)?;
            },
            Orden::Sonido { momento, ritmo, muestras } => cinta.sonido(momento, ritmo, &muestras)?,
            Orden::Cortar => avisar(Suceso::Datos(cinta.archivo.sacar())),
            Orden::Terminar(momento) => {
                cinta.terminar(momento)?;
                avisar(Suceso::Fin(cinta.archivo.sacar()));
                break;
            },
        }
    }
    Ok(())
}

fn bloquear<T>(cerrojo: &Mutex<T>) -> MutexGuard<'_, T> {
    cerrojo.lock().unwrap_or_else(PoisonError::into_inner)
}

/// En unidades de 100 ns, como cuenta Windows.
fn unidades(tiempo: Duration) -> i64 {
    (tiempo.as_nanos() / 100) as i64
}

struct Escritor {
    escritor: IMFSinkWriter,
    imagen: Option<u32>,
    sonido: Option<u32>,
}

struct Cinta {
    formato: Formato,
    archivo: Arc<Archivo>,
    escritor: Option<Escritor>,
    /// Medidas del vídeo, que son las de la primera imagen: no pueden cambiar a mitad.
    medidas: (u32, u32),
    /// La última imagen, a la espera de saber cuánto dura.
    ultima: Option<(Duration, IMFMediaBuffer)>,
    ritmo: u32,
    /// Muestras por canal ya escritas.
    escritas: u64,
    /// Sonido que llegó antes de conocer las medidas de la imagen.
    antes: Vec<i16>,
}

impl Cinta {
    fn nueva(formato: Formato) -> Self {
        Self {
            formato,
            archivo: Arc::default(),
            escritor: None,
            medidas: (0, 0),
            ultima: None,
            ritmo: 48_000,
            escritas: 0,
            antes: Vec::new(),
        }
    }

    fn imagen(&mut self, imagen: &Imagen) -> Result<()> {
        if self.formato.imagen.is_none() {
            return Ok(());
        }
        if self.escritor.is_none() {
            let par = |lado: u32, mayor: u32| lado.next_multiple_of(2).clamp(LADO_MENOR, mayor);
            self.medidas = (par(imagen.ancho, ANCHO_MAYOR), par(imagen.alto, ALTO_MAYOR));
            self.empezar()?;
        }
        let nueva = self.copiar(imagen)?;
        let momento = match &self.ultima {
            // Dos imágenes no pueden ir en el mismo instante.
            Some((anterior, _)) => imagen.momento.max(*anterior + Duration::from_millis(1)),
            // El vídeo empieza en cero, aunque la primera imagen tarde un poco.
            None => Duration::ZERO,
        };
        self.escribir_ultima(momento)?;
        self.ultima = Some((momento, nueva));
        if self.formato.sonido.is_some() && self.sonado() + CALLADO < momento {
            self.callar(momento - CALLADO / 2)?;
        }
        Ok(())
    }

    /// Copia la imagen a las medidas del vídeo.
    fn copiar(&self, imagen: &Imagen) -> Result<IMFMediaBuffer> {
        let (ancho, alto) = (self.medidas.0 as usize, self.medidas.1 as usize);
        memoria(ancho * alto * 4, |destino| {
            if (imagen.ancho, imagen.alto) == self.medidas {
                destino.copy_from_slice(&imagen.puntos);
                return;
            }
            let (de_ancho, de_alto) = (imagen.ancho as usize, imagen.alto as usize);
            for (y, linea) in destino.chunks_exact_mut(ancho * 4).enumerate() {
                let origen = &imagen.puntos[y * de_alto / alto * de_ancho * 4..];
                for (x, punto) in linea.chunks_exact_mut(4).enumerate() {
                    let x = x * de_ancho / ancho * 4;
                    punto.copy_from_slice(&origen[x..x + 4]);
                }
            }
        })
    }

    fn escribir_ultima(&mut self, hasta: Duration) -> Result<()> {
        let Some((momento, imagen)) = self.ultima.take() else {
            return Ok(());
        };
        let duracion = hasta.saturating_sub(momento).max(Duration::from_millis(1));
        if let Some(Escritor { escritor, imagen: Some(pista), .. }) = &self.escritor {
            escribir(escritor, *pista, &imagen, momento, duracion)?;
        }
        Ok(())
    }

    /// Hasta dónde llega el sonido.
    fn sonado(&self) -> Duration {
        Duration::from_nanos(self.escritas * 1_000_000_000 / self.ritmo as u64)
    }

    fn sonido(&mut self, momento: Duration, ritmo: u32, muestras: &[f32]) -> Result<()> {
        if self.formato.sonido.is_none() || ritmo == 0 {
            return Ok(());
        }
        if self.escritor.is_none() && self.antes.is_empty() && self.escritas == 0 {
            // Los dos que admite el codificador.
            self.ritmo = if ritmo == 44_100 { 44_100 } else { 48_000 };
        }
        if momento > self.sonado() + BAILE {
            self.callar(momento)?;
        }
        let entero = |muestra: f32| (muestra.clamp(-1., 1.) * 32767.) as i16;
        let datos: Vec<i16> = if ritmo == self.ritmo {
            muestras.iter().map(|muestra| entero(*muestra)).collect()
        } else {
            let hay = muestras.len() / 2;
            let salen = hay as u64 * self.ritmo as u64 / ritmo as u64;
            (0..salen)
                .flat_map(|i| {
                    let lugar = i as f64 * ritmo as f64 / self.ritmo as f64;
                    let (uno, parte) = (lugar as usize, lugar.fract() as f32);
                    let otro = (uno + 1).min(hay - 1);
                    [0, 1].map(|canal| {
                        let (a, b) = (muestras[uno * 2 + canal], muestras[otro * 2 + canal]);
                        entero(a + (b - a) * parte)
                    })
                })
                .collect()
        };
        self.sonar(&datos)?;
        // Una imagen quieta también cuenta.
        if let Some((ultima, imagen)) = &self.ultima {
            let ahora = self.sonado();
            if *ultima + CALLADO < ahora {
                let imagen = imagen.clone();
                self.escribir_ultima(ahora)?;
                self.ultima = Some((ahora, imagen));
            }
        }
        Ok(())
    }

    fn callar(&mut self, hasta: Duration) -> Result<()> {
        let faltan = (hasta.saturating_sub(self.sonado())).as_nanos() * self.ritmo as u128 / 1_000_000_000;
        let mut faltan = faltan as usize;
        while faltan > 0 {
            let trozo = faltan.min(self.ritmo as usize);
            self.sonar(&vec![0; trozo * 2])?;
            faltan -= trozo;
        }
        Ok(())
    }

    fn sonar(&mut self, muestras: &[i16]) -> Result<()> {
        if self.escritor.is_none() {
            if self.formato.imagen.is_some() {
                self.antes.extend_from_slice(muestras);
                self.escritas += muestras.len() as u64 / 2;
                return Ok(());
            }
            self.empezar()?;
        }
        let momento = self.sonado();
        self.escritas += muestras.len() as u64 / 2;
        self.escribir_sonido(momento, muestras)
    }

    fn escribir_sonido(&self, momento: Duration, muestras: &[i16]) -> Result<()> {
        let Some(Escritor { escritor, sonido: Some(pista), .. }) = &self.escritor else {
            return Ok(());
        };
        if muestras.is_empty() {
            return Ok(());
        }
        let datos = memoria(muestras.len() * 2, |destino| {
            for (sitio, muestra) in destino.chunks_exact_mut(2).zip(muestras) {
                sitio.copy_from_slice(&muestra.to_le_bytes());
            }
        })?;
        let dura = Duration::from_nanos(muestras.len() as u64 / 2 * 1_000_000_000 / self.ritmo as u64);
        escribir(escritor, *pista, &datos, momento, dura)
    }

    fn empezar(&mut self) -> Result<()> {
        // La imagen puede no haber llegado nunca.
        let imagen = self.formato.imagen.filter(|_| self.medidas.0 > 0);
        let escritor = Escritor::nuevo(&self.archivo, imagen.map(|bits| (self.medidas, bits)), {
            self.formato.sonido.map(|bits| (self.ritmo, bits))
        })?;
        self.escritor = Some(escritor);
        let antes = std::mem::take(&mut self.antes);
        self.escribir_sonido(Duration::ZERO, &antes)
    }

    fn terminar(&mut self, momento: Duration) -> Result<()> {
        if self.escritor.is_none() {
            if self.antes.is_empty() {
                return Ok(());
            }
            self.empezar()?;
        }
        self.escribir_ultima(momento)?;
        if self.formato.sonido.is_some() && self.escritas == 0 {
            // Una pista vacía estropea el archivo.
            self.callar(momento.max(BAILE))?;
        }
        match self.escritor.take() {
            Some(escritor) => unsafe { escritor.escritor.Finalize() },
            None => Ok(()),
        }
    }
}

impl Escritor {
    fn nuevo(
        archivo: &Arc<Archivo>,
        imagen: Option<((u32, u32), u32)>,
        sonido: Option<(u32, u32)>,
    ) -> Result<Self> {
        let flujo: IMFByteStream = Escritura(archivo.clone()).into();
        unsafe {
            let mut atributos = None;
            MFCreateAttributes(&mut atributos, 4)?;
            let atributos = atributos.ok_or(E_INVALIDARG)?;
            atributos.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_FMPEG4)?;
            atributos.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            let escritor = MFCreateSinkWriterFromURL(None, &flujo, &atributos)?;
            let imagen = imagen
                .map(|(medidas, bits)| pista_de_imagen(&escritor, medidas, bits))
                .transpose()?;
            let sonido = sonido
                .map(|(ritmo, bits)| pista_de_sonido(&escritor, ritmo, bits))
                .transpose()?;
            escritor.BeginWriting()?;
            Ok(Self { escritor, imagen, sonido })
        }
    }
}

fn par(alto: u32, bajo: u32) -> u64 {
    (alto as u64) << 32 | bajo as u64
}

unsafe fn pista_de_imagen(escritor: &IMFSinkWriter, (ancho, alto): (u32, u32), bits: u32) -> Result<u32> {
    unsafe {
        let comun = |formato| -> Result<IMFMediaType> {
            let tipo = MFCreateMediaType()?;
            tipo.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            tipo.SetGUID(&MF_MT_SUBTYPE, formato)?;
            tipo.SetUINT64(&MF_MT_FRAME_SIZE, par(ancho, alto))?;
            tipo.SetUINT64(&MF_MT_FRAME_RATE, par(30, 1))?;
            tipo.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, par(1, 1))?;
            tipo.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            Ok(tipo)
        };
        let sale = comun(&MFVideoFormat_H264)?;
        sale.SetUINT32(&MF_MT_AVG_BITRATE, bits.clamp(50_000, 50_000_000))?;
        sale.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?;
        let pista = escritor.AddStream(&sale)?;
        let entra = comun(&MFVideoFormat_RGB32)?;
        entra.SetUINT32(&MF_MT_DEFAULT_STRIDE, ancho * 4)?;
        escritor.SetInputMediaType(pista, &entra, None)?;
        Ok(pista)
    }
}

unsafe fn pista_de_sonido(escritor: &IMFSinkWriter, ritmo: u32, bits: u32) -> Result<u32> {
    unsafe {
        let comun = |formato| -> Result<IMFMediaType> {
            let tipo = MFCreateMediaType()?;
            tipo.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            tipo.SetGUID(&MF_MT_SUBTYPE, formato)?;
            tipo.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            tipo.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, ritmo)?;
            tipo.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            Ok(tipo)
        };
        let sale = comun(&MFAudioFormat_AAC)?;
        // Los únicos que admite el codificador.
        let bytes = [12_000, 16_000, 20_000, 24_000u32]
            .into_iter()
            .min_by_key(|bytes| bytes.abs_diff(bits / 8))
            .unwrap_or(16_000);
        sale.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
        let pista = escritor.AddStream(&sale)?;
        let entra = comun(&MFAudioFormat_PCM)?;
        entra.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        entra.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, ritmo * 4)?;
        escritor.SetInputMediaType(pista, &entra, None)?;
        Ok(pista)
    }
}

/// Reserva memoria de Windows y la rellena.
fn memoria(largo: usize, llenar: impl FnOnce(&mut [u8])) -> Result<IMFMediaBuffer> {
    unsafe {
        let memoria = MFCreateMemoryBuffer(largo as u32)?;
        let mut datos = std::ptr::null_mut();
        memoria.Lock(&mut datos, None, None)?;
        // SAFETY: `Lock` da acceso exclusivo a los `largo` bytes recién reservados, a los que se da un
        // valor antes de leerlos.
        datos.write_bytes(0, largo);
        llenar(std::slice::from_raw_parts_mut(datos, largo));
        memoria.Unlock()?;
        memoria.SetCurrentLength(largo as u32)?;
        Ok(memoria)
    }
}

fn escribir(
    escritor: &IMFSinkWriter,
    pista: u32,
    datos: &IMFMediaBuffer,
    momento: Duration,
    dura: Duration,
) -> Result<()> {
    unsafe {
        let muestra = MFCreateSample()?;
        muestra.AddBuffer(datos)?;
        muestra.SetSampleTime(unidades(momento))?;
        muestra.SetSampleDuration(unidades(dura))?;
        escritor.WriteSample(pista, &muestra)
    }
}

type OyenteCanal = Box<dyn Fn(u32, &[f32]) -> bool + Send>;

/// El sonido que una página manda a grabar en vez de a los altavoces.
#[derive(Default)]
pub struct Canal(Mutex<Vec<OyenteCanal>>);

impl Canal {
    /// `oyente` recibe el ritmo y las muestras en estéreo, y devuelve `false` cuando ya no quiere más.
    pub fn escuchar(&self, oyente: OyenteCanal) {
        bloquear(&self.0).push(oyente);
    }

    pub fn hay_alguien(&self) -> bool {
        !bloquear(&self.0).is_empty()
    }

    pub fn llegar(&self, ritmo: u32, muestras: &[f32]) {
        bloquear(&self.0).retain(|oyente| oyente(ritmo, muestras));
    }
}

/// Lo que va escribiendo Windows, hasta que se entrega.
#[derive(Default)]
struct Archivo(Mutex<Hoja>);

#[derive(Default)]
struct Hoja {
    datos: Vec<u8>,
    /// Lo que ya se ha entregado.
    entregado: u64,
    cursor: u64,
}

impl Archivo {
    fn sacar(&self) -> Vec<u8> {
        let mut hoja = bloquear(&self.0);
        let datos = std::mem::take(&mut hoja.datos);
        hoja.entregado += datos.len() as u64;
        datos
    }

    fn escribir(&self, datos: &[u8]) {
        let mut hoja = bloquear(&self.0);
        let desde = hoja.cursor;
        hoja.cursor += datos.len() as u64;
        // Por fragmentos solo se escribe hacia delante. Si no fuera así, lo entregado ya no se puede
        // cambiar.
        let Some(lugar) = desde.checked_sub(hoja.entregado) else {
            log::warn!("La grabación ha querido corregir algo ya entregado");
            return;
        };
        let lugar = lugar as usize;
        let fin = lugar + datos.len();
        if hoja.datos.len() < fin {
            hoja.datos.resize(fin, 0);
        }
        hoja.datos[lugar..fin].copy_from_slice(datos);
    }
}

#[implement(IMFByteStream)]
struct Escritura(Arc<Archivo>);


impl IMFByteStream_Impl for Escritura_Impl {
    fn GetCapabilities(&self) -> Result<u32> {
        Ok(MFBYTESTREAM_IS_WRITABLE | MFBYTESTREAM_IS_SEEKABLE)
    }

    fn GetLength(&self) -> Result<u64> {
        let hoja = bloquear(&self.0.0);
        Ok(hoja.entregado + hoja.datos.len() as u64)
    }

    fn SetLength(&self, _: u64) -> Result<()> {
        Ok(())
    }

    fn GetCurrentPosition(&self) -> Result<u64> {
        Ok(bloquear(&self.0.0).cursor)
    }

    fn SetCurrentPosition(&self, posicion: u64) -> Result<()> {
        bloquear(&self.0.0).cursor = posicion;
        Ok(())
    }

    fn IsEndOfStream(&self) -> Result<BOOL> {
        Ok((self.GetCurrentPosition()? >= self.GetLength()?).into())
    }

    fn Read(&self, _: *mut u8, _: u32, _: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn BeginRead(
        &self,
        _: *mut u8,
        _: u32,
        _: Ref<IMFAsyncCallback>,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EndRead(&self, _: Ref<IMFAsyncResult>) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn Write(&self, datos: *const u8, cuantos: u32) -> Result<u32> {
        if datos.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: Windows garantiza `cuantos` bytes en `datos`.
        self.0
            .escribir(unsafe { std::slice::from_raw_parts(datos, cuantos as usize) });
        Ok(cuantos)
    }

    fn BeginWrite(
        &self,
        datos: *const u8,
        cuantos: u32,
        aviso: Ref<IMFAsyncCallback>,
        dato: Ref<IUnknown>,
    ) -> Result<()> {
        self.Write(datos, cuantos)?;
        unsafe {
            // Lo escrito se guarda en el propio resultado.
            let mut cuenta = None;
            MFCreateAttributes(&mut cuenta, 1)?;
            let cuenta = cuenta.ok_or(E_INVALIDARG)?;
            cuenta.SetUINT32(&MF_MT_SAMPLE_SIZE, cuantos)?;
            let cuenta: IUnknown = cuenta.cast()?;
            let resultado = MFCreateAsyncResult(&cuenta, aviso.as_ref(), dato.as_ref())?;
            MFInvokeCallback(&resultado)
        }
    }

    fn EndWrite(&self, resultado: Ref<IMFAsyncResult>) -> Result<u32> {
        let resultado = resultado.ok()?;
        unsafe {
            resultado.GetStatus()?;
            let cuenta: IMFAttributes = resultado.GetObject()?.cast()?;
            cuenta.GetUINT32(&MF_MT_SAMPLE_SIZE)
        }
    }

    fn Seek(
        &self,
        origen: MFBYTESTREAM_SEEK_ORIGIN,
        salto: i64,
        _: u32,
    ) -> Result<u64> {
        let mut hoja = bloquear(&self.0.0);
        let base = if origen == msoCurrent { hoja.cursor } else { 0 };
        hoja.cursor = base.checked_add_signed(salto).ok_or(E_INVALIDARG)?;
        Ok(hoja.cursor)
    }

    fn Flush(&self) -> Result<()> {
        Ok(())
    }

    fn Close(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Las cajas de primer nivel del MP4.
    fn cajas(datos: &[u8]) -> Vec<String> {
        let mut cajas = Vec::new();
        let mut lugar = 0;
        while let Some(cabeza) = datos.get(lugar..lugar + 8) {
            let largo = u32::from_be_bytes([cabeza[0], cabeza[1], cabeza[2], cabeza[3]]) as usize;
            cajas.push(String::from_utf8_lossy(&cabeza[4..]).into_owned());
            assert!(largo >= 8, "caja rota: {cajas:?}");
            lugar += largo;
        }
        assert_eq!(lugar, datos.len(), "sobra o falta algo: {cajas:?}");
        cajas
    }

    /// Graba `segundos` y devuelve los trozos entregados: cortes y final.
    fn grabar(formato: Formato, segundos: u64, llenar: impl Fn(&Grabador, Duration)) -> Vec<Vec<u8>> {
        let (avisa, recibe) = mpsc::channel();
        let grabador = Grabador::nuevo(formato, Box::new(move |suceso| {
            let _ = avisa.send(suceso);
        }));
        for paso in 0..segundos * 10 {
            // Diez veces más deprisa que en la realidad: si no, los codificadores no entregan nada
            // hasta el final.
            std::thread::sleep(Duration::from_millis(10));
            while !grabador.cabe() {
                std::thread::sleep(Duration::from_millis(2));
            }
            llenar(&grabador, Duration::from_millis(paso * 100));
            if paso % 10 == 9 {
                grabador.cortar();
            }
        }
        grabador.terminar_en(Duration::from_secs(segundos));
        let mut trozos = Vec::new();
        for suceso in recibe {
            match suceso {
                Suceso::Datos(datos) => trozos.push(datos),
                Suceso::Fin(datos) => {
                    trozos.push(datos);
                    break;
                },
                Suceso::Fallo(error) => panic!("{error}"),
            }
        }
        trozos
    }

    fn color(grabador: &Grabador, momento: Duration) {
        grabador.imagen_en(momento, 321, 181, [40, 30, 200, 255].repeat(321 * 181));
    }

    fn tono(grabador: &Grabador, momento: Duration, ritmo: u32) {
        let muestras = (0..ritmo / 10)
            .flat_map(|i| [(i as f32 * 440. * std::f32::consts::TAU / ritmo as f32).sin() * 0.5; 2])
            .collect();
        grabador.sonido_en(momento, ritmo, muestras);
    }

    #[test]
    fn graba_sonido() {
        for ritmo in [44_100, 48_000, 22_050] {
            let formato = Formato { sonido: Some(128_000), ..Default::default() };
            let trozos = grabar(formato, 3, |g, momento| tono(g, momento, ritmo));
            let todo = trozos.concat();
            let cajas = cajas(&todo);
            assert!(cajas[0] == "ftyp" && cajas.iter().any(|caja| caja == "moov"), "{cajas:?}");
            let canales = crate::descodificar(&todo, 48_000.).unwrap();
            let dura = canales[0].len() as f32 / 48_000.;
            assert!((2.9..3.2).contains(&dura), "dura {dura} s a {ritmo}");
            let fuerza = canales[0].iter().map(|m| m * m).sum::<f32>() / canales[0].len() as f32;
            assert!((0.1..0.14).contains(&fuerza), "suena con fuerza {fuerza} a {ritmo}");
        }
    }

    #[test]
    fn graba_imagen_y_sonido_a_trozos() {
        let formato = Formato { imagen: Some(1_000_000), sonido: Some(96_000), tramo: None };
        let trozos = grabar(formato, 6, |g, momento| {
            color(g, momento);
            tono(g, momento, 48_000);
        });
        assert_eq!(trozos.len(), 7);
        assert!(trozos[2..6].iter().any(|trozo| !trozo.is_empty()), "todo ha salido al final");
        let cajas = cajas(&trozos.concat());
        assert!(cajas.iter().filter(|caja| *caja == "moof").count() > 1, "{cajas:?}");
    }

    #[test]
    fn aguanta_que_falte_algo() {
        let los_dos = Formato { imagen: Some(1_000_000), sonido: Some(96_000), tramo: None };
        // Solo llega sonido, solo imagen, o nada.
        assert!(!grabar(los_dos, 2, |g, momento| tono(g, momento, 48_000)).concat().is_empty());
        assert!(!grabar(los_dos, 3, color).concat().is_empty());
        assert!(grabar(los_dos, 1, |_, _| ()).concat().is_empty());
        // Una sola imagen, y el sonido sigue.
        let quieta = grabar(los_dos, 5, |g, momento| {
            if momento.is_zero() {
                color(g, momento);
            }
            tono(g, momento, 48_000);
        });
        assert!(quieta[2..5].iter().any(|trozo| !trozo.is_empty()));
    }

    #[test]
    fn el_reloj_se_para_y_entrega_solo() {
        let (avisa, recibe) = mpsc::channel();
        let formato = Formato {
            sonido: Some(96_000),
            tramo: Some(Duration::from_millis(100)),
            ..Default::default()
        };
        let grabador = Grabador::nuevo(formato, Box::new(move |suceso| {
            let _ = avisa.send(suceso);
        }));
        grabador.pausar();
        let antes = grabador.lleva();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(grabador.lleva(), antes);
        assert!(recibe.try_recv().is_err(), "ha entregado algo en pausa");
        grabador.seguir();
        for _ in 0..12 {
            grabador.sonido(48_000, vec![0.; 9_600]);
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(matches!(recibe.try_recv(), Ok(Suceso::Datos(datos)) if !datos.is_empty()));
        grabador.terminar();
        assert!(recibe.iter().any(|suceso| matches!(suceso, Suceso::Fin(_))));
    }

    #[test]
    fn el_canal_olvida_a_quien_se_va() {
        let canal = Canal::default();
        assert!(!canal.hay_alguien());
        let (envia, recibe) = mpsc::channel();
        canal.escuchar(Box::new(move |ritmo, muestras| envia.send((ritmo, muestras.to_vec())).is_ok()));
        canal.llegar(48_000, &[0.5, -0.5]);
        assert_eq!(recibe.recv(), Ok((48_000, vec![0.5, -0.5])));
        drop(recibe);
        canal.llegar(48_000, &[0.; 2]);
        assert!(!canal.hay_alguien());
    }
}
