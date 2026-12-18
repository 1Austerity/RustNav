//! Prueba del reproductor sin el navegador. Fabrica un vídeo con Windows y lo reproduce
//! (en silencio) como archivo y por fragmentos.
//!
//!     cargo run --release --example prueba -- CARPETA

use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use medios::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{GUID, HSTRING, Result};

fn crear(ruta: &str, contenedor: &GUID) -> Result<()> {
    const ANCHO: u32 = 640;
    const ALTO: u32 = 360;
    const FPS: u32 = 30;
    const SEGUNDOS: u32 = 8;
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        let mut a = None;
        MFCreateAttributes(&mut a, 2)?;
        let a = a.unwrap();
        a.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, contenedor)?;
        let escritor = MFCreateSinkWriterFromURL(&HSTRING::from(ruta), None, &a)?;
        let video = |sub: &GUID| -> Result<IMFMediaType> {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, sub)?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, ((ANCHO as u64) << 32) | ALTO as u64)?;
            t.SetUINT64(&MF_MT_FRAME_RATE, ((FPS as u64) << 32) | 1)?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
            Ok(t)
        };
        let salida = video(&MFVideoFormat_H264)?;
        salida.SetUINT32(&MF_MT_AVG_BITRATE, 800_000)?;
        let v = escritor.AddStream(&salida)?;
        escritor.SetInputMediaType(v, &video(&MFVideoFormat_RGB32)?, None)?;
        let audio = |sub: &GUID| -> Result<IMFMediaType> {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            t.SetGUID(&MF_MT_SUBTYPE, sub)?;
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000)?;
            t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            Ok(t)
        };
        let salida = audio(&MFAudioFormat_AAC)?;
        salida.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 16000)?;
        let s = escritor.AddStream(&salida)?;
        let entrada = audio(&MFAudioFormat_PCM)?;
        entrada.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        entrada.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192000)?;
        escritor.SetInputMediaType(s, &entrada, None)?;
        escritor.BeginWriting()?;
        let escribir = |flujo: u32, datos: &[u8], cuando: i64, dura: i64| -> Result<()> {
            let b = MFCreateMemoryBuffer(datos.len() as u32)?;
            let mut p = std::ptr::null_mut();
            b.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(datos.as_ptr(), p, datos.len());
            b.Unlock()?;
            b.SetCurrentLength(datos.len() as u32)?;
            let m = MFCreateSample()?;
            m.AddBuffer(&b)?;
            m.SetSampleTime(cuando)?;
            m.SetSampleDuration(dura)?;
            escritor.WriteSample(flujo, &m)
        };
        let dura = 10_000_000 / FPS as i64;
        let muestras = 48000 / FPS;
        for n in 0..FPS * SEGUNDOS {
            let mut imagen = vec![0u8; (ANCHO * ALTO * 4) as usize];
            let barra = n * 5 % ANCHO;
            for (i, p) in imagen.chunks_exact_mut(4).enumerate() {
                let (x, y) = (i as u32 % ANCHO, i as u32 / ANCHO);
                let c = if x.abs_diff(barra) < 20 {
                    [255, 255, 255, 255]
                } else {
                    // Azul, verde y rojo en tres franjas.
                    let mut c = [30, 30, 30, 255];
                    c[(y * 3 / ALTO) as usize] = 220;
                    c
                };
                p.copy_from_slice(&c);
            }
            escribir(v, &imagen, n as i64 * dura, dura)?;
            let mut sonido = Vec::new();
            for m in 0..muestras {
                let t = (n * muestras + m) as f32 / 48000.;
                let x = ((t * 440. * std::f32::consts::TAU).sin() * 3000.) as i16;
                sonido.extend_from_slice(&x.to_le_bytes());
                sonido.extend_from_slice(&x.to_le_bytes());
            }
            escribir(s, &sonido, n as i64 * dura, dura)?;
        }
        escritor.Finalize()
    }
}

#[derive(Debug)]
#[allow(dead_code)]
enum S {
    Pista(Pista),
    Foto(u32, u32, [u8; 3]),
    Pos(f64),
    Otro(String),
    Pedir(u64),
    Abierta,
    Listo(bool),
}
struct O(Mutex<Sender<S>>);
impl O {
    fn di(&self, s: S) {
        let _ = self.0.lock().unwrap().send(s);
    }
}
impl Oyente for O {
    fn pista(&self, p: Pista) {
        self.di(S::Pista(p));
    }
    fn duracion(&self, s: f64) {
        self.di(S::Otro(format!("duracion {s}")));
    }
    fn fotograma(&self, f: Fotograma) {
        let i = ((f.alto / 2 * f.ancho + f.ancho / 2) * 4) as usize;
        self.di(S::Foto(f.ancho, f.alto, [f.datos[i], f.datos[i + 1], f.datos[i + 2]]));
    }
    fn posicion(&self, s: f64) {
        self.di(S::Pos(s));
    }
    fn reproduciendo(&self, s: bool) {
        self.di(S::Otro(format!("reproduciendo {s}")));
    }
    fn esperando(&self) {
        self.di(S::Otro("esperando".into()));
    }
    fn puede_seguir(&self) {
        self.di(S::Otro("puede seguir".into()));
    }
    fn saltado(&self, s: f64) {
        self.di(S::Otro(format!("saltado {s}")));
    }
    fn terminado(&self) {
        self.di(S::Otro("terminado".into()));
    }
    fn fallo(&self, m: String) {
        self.di(S::Otro(format!("FALLO {m}")));
    }
    fn pedir_desde(&self, b: u64) {
        self.di(S::Pedir(b));
    }
}
impl OyenteFuente for O {
    fn abierta(&self) {
        self.di(S::Abierta);
    }
    fn terminada(&self) {
        self.di(S::Otro("fuente terminada".into()));
    }
    fn cerrada(&self) {
        self.di(S::Otro("fuente cerrada".into()));
    }
}
impl OyenteFragmentos for O {
    fn listo(&self, bien: bool) {
        self.di(S::Listo(bien));
    }
}

struct Reg;
impl log::Log for Reg {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        println!("      [{}]", r.args());
    }
    fn flush(&self) {}
}

fn main() {
    let _ = log::set_logger(&Reg);
    log::set_max_level(log::LevelFilter::Warn);
    let carpeta = std::env::args().nth(1).expect("falta la carpeta");
    for tipo in [
        "video/mp4; codecs=\"avc1.4d401f\"",
        "video/mp4; codecs=\"avc1.4d401f, mp4a.40.2\"",
        "audio/mp4; codecs=\"mp4a.40.2\"",
        "audio/mp4; codecs=\"opus\"",
        "audio/webm; codecs=\"opus\"",
        "video/webm; codecs=\"vp9\"",
        "video/webm; codecs=\"vp09.00.51.08\"",
        "video/webm; codecs=\"vp8, vorbis\"",
        "video/mp4; codecs=\"av01.0.05M.08\"",
        "video/mp4; codecs=\"hvc1.1.6.L93.B0\"",
        "video/mp4",
        "audio/mpeg",
        "audio/ogg; codecs=\"vorbis\"",
    ] {
        println!("{tipo:<48} archivo {:?}  fragmentos {}", admite(tipo), admite_fragmentos(tipo));
    }
    let (normal, partes) = (format!("{carpeta}\\normal.mp4"), format!("{carpeta}\\partes.mp4"));
    crear(&normal, &MFTranscodeContainerType_MPEG4).expect("crear");
    if !std::path::Path::new(&partes).exists() {
        crear(&partes, &MFTranscodeContainerType_FMPEG4).expect("crear por partes");
    }
    let web = format!("{carpeta}\\web.mp4");
    for fragmentos in [false, true] {
        println!("\n=== {} ===", if fragmentos { "por fragmentos" } else { "archivo" });
        let (tx, rx) = channel();
        let o = Arc::new(O(Mutex::new(tx)));
        let motor = Motor::nuevo(true, o.clone()).expect("motor");
        motor.silenciar(true).unwrap();
        let datos = std::fs::read(if fragmentos { &web } else { &normal }).unwrap();
        println!("{} bytes", datos.len());
        let mut fuente = None;
        let mut trozos = datos.chunks(100_000).map(<[u8]>::to_vec).collect::<Vec<_>>().into_iter();
        let mut buffer = None;
        if fragmentos {
            let f = Fuente::nueva(o.clone()).expect("fuente");
            motor.abrir_fuente(&f).expect("abrir");
            fuente = Some(f);
        } else {
            motor.tamano(datos.len() as u64);
            for t in trozos.by_ref() {
                motor.llegar(t);
            }
            motor.fin_de_datos();
        }
        let inicio = Instant::now();
        let (mut fotos, mut saltado) = (0, false);
        while inicio.elapsed() < Duration::from_secs(9) {
            let Ok(s) = rx.recv_timeout(Duration::from_millis(500)) else { continue };
            let t = inicio.elapsed().as_secs_f32();
            match s {
                S::Foto(a, b, c) => {
                    fotos += 1;
                    if fotos % 45 == 1 {
                        println!("{t:5.2} fotograma {fotos}: {a}x{b} centro {c:?}");
                    }
                },
                S::Pos(p) if p > 2. && !saltado => {
                    saltado = true;
                    println!("{t:5.2} en {p:.2}, guardado {:?} saltable {:?}; salto a 6", motor.guardado(), motor.saltable());
                    motor.saltar(6.).unwrap();
                },
                S::Pos(_) => {},
                S::Pedir(b) => {
                    println!("{t:5.2} pide desde {b}");
                    motor.confirmar(b, true);
                    for t in datos[b as usize..].chunks(100_000) {
                        motor.llegar(t.to_vec());
                    }
                    motor.fin_de_datos();
                },
                S::Abierta => {
                    println!("{t:5.2} fuente abierta");
                    let b = fuente.as_ref().unwrap().anadir("video/mp4; codecs=\"avc1.42c01e, mp4a.40.2\"", o.clone()).expect("añadir");
                    b.anadir(&trozos.next().unwrap()).expect("primer trozo");
                    buffer = Some(b);
                    motor.reproducir().unwrap();
                },
                S::Listo(false) => println!("{t:5.2} fragmento rechazado"),
                S::Listo(bien) => match trozos.next() {
                    Some(t) => buffer.as_ref().unwrap().anadir(&t).expect("trozo"),
                    None => {
                        println!("{t:5.2} todo dado, bien={bien}: {:?}", buffer.as_ref().unwrap().guardado());
                        let b = buffer.as_ref().unwrap();
                        if b.guardado()[0].1 > 7.5 && bien {
                            println!("   quitar: {:?}", b.borrar(7., 100.));
                        } else {
                            println!("   fin: {:?}", fuente.as_ref().unwrap().terminar(None));
                        }
                    },
                },
                S::Pista(p) => {
                    println!("{t:5.2} {p:?}");
                    motor.reproducir().unwrap();
                },
                otro => println!("{t:5.2} {otro:?}"),
            }
        }
        println!("fotogramas: {fotos}");
    }
}
