//! Reproduce un MP4 por trozos cifrado, con una licencia del servidor público de pruebas
//! de PlayReady: `cifrado ARCHIVO [antes|despues|sin]` (cuándo se ponen las claves).
//! Si es un vídeo, abre una ventana y lo enseña en ella.

use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use medios::claves::{Capacidad, Configuracion, Motivo, OyenteCifrado, OyenteClaves, elegir};
use medios::protegido::{Escenario, Sitio, situar};
use medios::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

struct Avisos(Mutex<Sender<(String, Vec<u8>)>>);
impl Avisos {
    fn enviar(&self, que: &str, datos: Vec<u8>) {
        let _ = self.0.lock().unwrap().send((que.into(), datos));
    }
}
impl OyenteFuente for Avisos {
    fn abierta(&self) {
        self.enviar("abierta", Vec::new());
    }
    fn terminada(&self) {}
    fn cerrada(&self) {}
}
impl OyenteFragmentos for Avisos {
    fn listo(&self, bien: bool) {
        self.enviar(if bien { "listo" } else { "trozo malo" }, Vec::new());
    }
}
impl OyenteCifrado for Avisos {
    fn cifrado(&self, tipo: String, datos: Vec<u8>) {
        assert_eq!(tipo, "cenc");
        self.enviar("cifrado", datos);
    }
    fn espera_clave(&self) {
        println!("espera la clave");
    }
}
impl OyenteClaves for Avisos {
    fn mensaje(&self, motivo: Motivo, datos: Vec<u8>) {
        println!("mensaje {motivo:?} de {} bytes", datos.len());
        self.enviar("mensaje", datos);
    }
    fn estados(&self) {
        self.enviar("estados", Vec::new());
    }
}

#[derive(Default)]
struct Ver {
    fotogramas: AtomicUsize,
    claros: AtomicUsize,
    fin: Mutex<Option<String>>,
}
impl Oyente for Ver {
    fn pista(&self, pista: Pista) {
        println!("{pista:?}");
    }
    fn duracion(&self, _: f64) {}
    fn fotograma(&self, f: Fotograma) {
        self.fotogramas.fetch_add(1, Ordering::Relaxed);
        if f.datos.chunks_exact(4).any(|p| p[..3] != [0, 0, 0]) {
            self.claros.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn posicion(&self, _: f64) {}
    fn reproduciendo(&self, _: bool) {}
    fn esperando(&self) {}
    fn puede_seguir(&self) {}
    fn saltado(&self, _: f64) {}
    fn terminado(&self) {
        *self.fin.lock().unwrap() = Some("terminado".into());
    }
    fn fallo(&self, motivo: String) {
        *self.fin.lock().unwrap() = Some(motivo);
    }
    fn pedir_desde(&self, _: u64) {}
}

fn entre<'a>(texto: &'a str, desde: &str, hasta: &str) -> &'a str {
    texto.split(desde).nth(1).unwrap().split(hasta).next().unwrap()
}

fn licencia(mensaje: &[u8], url: &str) -> Vec<u8> {
    let texto: Vec<u16> = mensaje.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let texto = String::from_utf16_lossy(&texto);
    let guion = format!(
        "$r=Invoke-WebRequest -UseBasicParsing -Method Post -ContentType 'text/xml; charset=utf-8' \
         -Headers @{{SOAPAction='\"http://schemas.microsoft.com/DRM/2007/03/protocols/AcquireLicense\"'}} \
         -Body ([Convert]::FromBase64String('{}')) '{url}'; [Console]::Out.Write($r.Content)",
        entre(&texto, "<Challenge encoding=\"base64encoded\">", "<")
    );
    let archivo = std::env::temp_dir().join(format!("licencia-{}.ps1", std::process::id()));
    std::fs::write(&archivo, guion).unwrap();
    let salida = Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&archivo)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(archivo);
    salida.stdout
}

fn main() {
    let ruta = std::env::args().nth(1).expect("falta el archivo");
    let cuando = std::env::args().nth(2).unwrap_or("despues".into());
    let archivo = std::fs::read(&ruta).unwrap();
    let video = archivo.windows(4).any(|w| w == b"avc1");
    let tipo = if video { "video/mp4; codecs=\"avc1.42C00D\"" } else { "audio/mp4; codecs=\"mp4a.40.2\"" };

    let antes = Instant::now();
    let pedida = || {
        let formatos = ["150", "2000", "3000", ""].map(|robustez| Capacidad {
            tipo: tipo.into(),
            robustez: robustez.into(),
            cifrado: None,
        });
        let (audio, video) = if video { (vec![], formatos.to_vec()) } else { (formatos.to_vec(), vec![]) };
        vec![Configuracion { audio, video, ..Default::default() }]
    };
    let (acceso, concedida) = elegir("com.microsoft.playready", pedida()).expect("PlayReady");
    println!("acceso en {:?}: {concedida:?}", antes.elapsed());
    let antes = Instant::now();
    assert!(elegir("com.microsoft.playready", pedida()).is_some());
    println!("la segunda vez, en {:?}", antes.elapsed());
    let carpeta = std::env::temp_dir().join(format!("rustnav-claves-{}", std::process::id()));
    let claves = acceso.claves(&carpeta).unwrap();

    // SAFETY: una ventana corriente, usada solo desde este hilo.
    let ventana = video.then(|| unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            w!("Static"),
            w!("vídeo protegido"),
            WS_POPUP | WS_VISIBLE,
            100, 100, 480, 320,
            None, None, None, None,
        )
        .unwrap()
    });
    let mut escenario = ventana.map(|ventana| Escenario::nuevo(ventana.0 as isize).unwrap());
    let ver = Arc::new(Ver::default());
    let motor = Arc::new(Motor::nuevo(video, ver.clone()).unwrap());
    motor.silenciar(true).unwrap();
    registrar(1, &motor);
    let (enviar, recibir) = channel();
    let avisos = Arc::new(Avisos(Mutex::new(enviar)));
    escuchar_cifrado(1, avisos.clone());
    if cuando == "antes" {
        assert!(poner_claves(1, Some(&claves)));
    }
    let fuente = Fuente::nueva(avisos.clone()).unwrap();
    assert!(conectar(1, &fuente));
    let mut trozos = None;
    let mut sesion = None;
    let empieza = Instant::now();
    while empieza.elapsed() < Duration::from_secs(14) && ver.fin.lock().unwrap().is_none() {
        if let Some(escenario) = &mut escenario {
            let sitio = Sitio { vista: "una".into(), x: 40., y: 30., ancho: 400., alto: 260. };
            situar(1, Some(sitio));
            escenario.colocar("una", 0., 0.).unwrap();
            let mut mensaje = MSG::default();
            // SAFETY: atiende los mensajes de la ventana de este hilo.
            unsafe {
                while PeekMessageW(&mut mensaje, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&mensaje);
                }
            }
        }
        let Ok((que, datos)) = recibir.recv_timeout(Duration::from_millis(100)) else {
            continue;
        };
        println!("{:.2} s: {que}", empieza.elapsed().as_secs_f32());
        match que.as_str() {
            "abierta" => {
                let uno = fuente.anadir(tipo, avisos.clone()).unwrap();
                uno.anadir(&archivo).unwrap();
                trozos = Some(uno);
            },
            "listo" => {
                fuente.terminar(None).unwrap();
                motor.reproducir().unwrap();
            },
            "cifrado" if sesion.is_none() => {
                if cuando == "despues" {
                    assert!(poner_claves(1, Some(&claves)));
                }
                let una = claves.sesion(avisos.clone()).unwrap();
                una.pedir("cenc", &datos).unwrap();
                sesion = Some(una);
            },
            "mensaje" => {
                let texto: Vec<u8> = archivo.iter().copied().filter(|b| *b != 0).collect();
                let texto = String::from_utf8_lossy(&texto);
                let respuesta = licencia(&datos, entre(&texto, "<LA_URL>", "<"));
                println!("licencia: {:?}", sesion.as_ref().unwrap().actualizar(&respuesta));
            },
            "estados" => {
                let sesion = sesion.as_ref().unwrap();
                println!("claves {:?}, sesión «{}», caduca {}", sesion.estados(), sesion.nombre(), sesion.caducidad());
            },
            _ => {},
        }
    }
    println!(
        "FIN {:?}; {} fotogramas, {} con imagen; guardado {:?}",
        ver.fin.lock().unwrap(),
        ver.fotogramas.load(Ordering::Relaxed),
        ver.claros.load(Ordering::Relaxed),
        motor.guardado(),
    );
    drop((sesion, trozos, claves));
    motor.cerrar();
    std::thread::sleep(Duration::from_millis(300));
    let _ = std::fs::remove_dir_all(carpeta);
}
