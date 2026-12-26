//! Abre el navegador de verdad con un perfil vacío y páginas servidas desde aquí, que cuentan por la
//! red lo que les pasa. Con `RUSTNAV_EXE` se prueba otro ejecutable.

#![allow(dead_code)]

pub mod casos;
#[cfg(windows)]
pub mod ventana;

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};

type Peticiones = Arc<Mutex<Vec<String>>>;

/// Si el equipo tiene por dónde sonar. Sin ninguna salida, como en las máquinas de GitHub, Windows
/// no abre las canciones, aunque sí los vídeos con sonido.
#[cfg(windows)]
pub fn hay_sonido() -> bool {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn waveOutGetNumDevs() -> u32;
    }
    // SAFETY: es una llamada sin parámetros.
    let hay = unsafe { waveOutGetNumDevs() } > 0;
    if !hay {
        println!("sin salida de sonido: las canciones no se han comprobado");
    }
    hay
}

/// Tipo y cuerpo para una ruta, dados el puerto del servidor y cuántas veces se ha pedido.
pub type Responder = fn(&str, u16, usize) -> (&'static str, String);

pub struct Servidor {
    puerto: u16,
    peticiones: Peticiones,
}

impl Servidor {
    pub fn nuevo(responder: Responder) -> Self {
        let escucha = TcpListener::bind("127.0.0.1:0").unwrap();
        let puerto = escucha.local_addr().unwrap().port();
        let peticiones = Peticiones::default();
        let anotadas = peticiones.clone();
        thread::spawn(move || {
            for conexion in escucha.incoming().flatten() {
                let anotadas = anotadas.clone();
                thread::spawn(move || atender(conexion, puerto, &anotadas, responder));
            }
        });
        Self { puerto, peticiones }
    }

    pub fn veces(&self, ruta: &str) -> usize {
        self.peticiones.lock().unwrap().iter().filter(|p| *p == ruta).count()
    }

    pub fn resumen(&self) -> Vec<String> {
        let mut pedidas = self.peticiones.lock().unwrap().clone();
        pedidas.retain(|p| p != "/latido");
        pedidas
    }
}

fn atender(conexion: TcpStream, puerto: u16, anotadas: &Peticiones, responder: Responder) {
    let mut lector = BufReader::new(conexion.try_clone().unwrap());
    let mut linea = String::new();
    if lector.read_line(&mut linea).is_err() {
        return;
    }
    let ruta = linea.split(' ').nth(1).unwrap_or("").to_owned();
    loop {
        let mut cabecera = String::new();
        match lector.read_line(&mut cabecera) {
            Ok(n) if n > 2 => {},
            _ => break,
        }
    }
    let visitas = {
        let mut anotadas = anotadas.lock().unwrap();
        anotadas.push(ruta.clone());
        anotadas.iter().filter(|p| **p == ruta).count()
    };
    // `?va=/otra` redirige, `?adjunto=nombre` se entrega como archivo, y `?politica=` limita permisos.
    if let Some((_, destino)) = ruta.split_once("?va=") {
        let _ = write!(
            &conexion,
            "HTTP/1.1 302 Found\r\nLocation: {destino}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        return;
    }
    let (tipo, cuerpo) = responder(&ruta, puerto, visitas);
    let adjunto = match ruta.split_once("?adjunto=") {
        Some((_, nombre)) => format!("Content-Disposition: attachment; filename=\"{nombre}\"\r\n"),
        None => match ruta.split_once("?politica=") {
            Some((_, politica)) => {
                let politica = politica.replace("%20", " ").replace("%22", "\"");
                format!("Permissions-Policy: {politica}\r\n")
            },
            None => String::new(),
        },
    };
    let estado = if ruta == "/falta" { "404 Not Found" } else { "200 OK" };
    let cabeceras = format!(
        "HTTP/1.1 {estado}\r\nContent-Type: {tipo}; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\n\
         {adjunto}Connection: close\r\n"
    );
    let largo = cuerpo.len();
    // `/corta/` corta la conexión la primera vez que se pide algo, y `/corta-siempre/`, todas.
    let corta = ruta.starts_with("/corta-siempre/") || (ruta.starts_with("/corta/") && visitas == 1);
    let cache = if ruta.starts_with("/corta") { "max-age=3600" } else { "no-store" };
    let cabeceras = format!("{cabeceras}Cache-Control: {cache}\r\n");
    let _ = if ruta.ends_with("?trozos") {
        let fin = if corta { "" } else { "0\r\n\r\n" };
        write!(
            &conexion,
            "{cabeceras}Transfer-Encoding: chunked\r\n\r\n{largo:x}\r\n{cuerpo}\r\n{fin}"
        )
    } else if ruta.starts_with("/lento/") {
        // Tarda segundo y medio en llegar entero.
        let _ = write!(&conexion, "{cabeceras}Content-Length: {largo}\r\n\r\n");
        for trozo in cuerpo.as_bytes().chunks(largo.div_ceil(10).max(1)) {
            thread::sleep(Duration::from_millis(150));
            let _ = (&conexion).write_all(trozo);
        }
        Ok(())
    } else if ruta.ends_with("?sin-longitud") {
        write!(&conexion, "{cabeceras}\r\n{cuerpo}")
    } else {
        let anunciado = if corta { largo + 1000 } else { largo };
        write!(&conexion, "{cabeceras}Content-Length: {anunciado}\r\n\r\n{cuerpo}")
    };
    if corta {
        // Da tiempo a que otra petición se ponga a esperar esta misma descarga.
        thread::sleep(Duration::from_millis(400));
    }
}

/// El motor necesita las bibliotecas de ANGLE junto al ejecutable, igual que en empaquetar.ps1.
fn ejecutable() -> PathBuf {
    static LISTAS: Once = Once::new();
    if let Some(otro) = std::env::var_os("RUSTNAV_EXE") {
        return otro.into();
    }
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_navegador"));
    LISTAS.call_once(|| {
        let salida = Path::new(env!("CARGO_TARGET_TMPDIR")).with_file_name("release").join("build/mozangle");
        let carpeta = std::fs::read_dir(salida)
            .unwrap()
            .flatten()
            .map(|entrada| entrada.path().join("out"))
            .filter(|carpeta| carpeta.join("libEGL.dll").exists())
            .max_by_key(|carpeta| carpeta.join("libEGL.dll").metadata().unwrap().modified().unwrap())
            .expect("no están las bibliotecas de ANGLE");
        for dll in ["libEGL.dll", "libGLESv2.dll"] {
            std::fs::copy(carpeta.join(dll), exe.with_file_name(dll)).unwrap();
        }
    });
    exe
}

pub struct Navegador {
    pub servidor: Servidor,
    proceso: Child,
    perfil: PathBuf,
}

impl Navegador {
    pub fn abrir(nombre: &str, rutas: &[&str], responder: Responder) -> Self {
        Self::abrir_con(nombre, rutas, responder, &[])
    }

    pub fn abrir_con(
        nombre: &str,
        rutas: &[&str],
        responder: Responder,
        entorno: &[(&str, &str)],
    ) -> Self {
        let servidor = Servidor::nuevo(responder);
        let perfil = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("fallos-{nombre}-{}", std::process::id()));
        std::fs::create_dir_all(&perfil).unwrap();
        std::fs::write(perfil.join("ajustes.json"), r#"{"tema":"Claro","solo_https":false,"restaurar_sesion":false}"#).unwrap();
        let proceso = Self::lanzar(&servidor, &perfil, rutas, entorno);
        Self { servidor, proceso, perfil }
    }

    /// Cierra el navegador y lo abre otra vez, con los datos que haya dejado y el mismo servidor.
    pub fn reabrir(&mut self, rutas: &[&str], entorno: &[(&str, &str)]) {
        self.terminar();
        self.proceso = Self::lanzar(&self.servidor, &self.perfil, rutas, entorno);
    }

    fn lanzar(servidor: &Servidor, perfil: &Path, rutas: &[&str], entorno: &[(&str, &str)]) -> Child {
        Command::new(ejecutable())
            .args(rutas.iter().map(|ruta| match ruta.strip_prefix("file:") {
                // Una página del disco, que recibe el puerto para poder contar lo que le pasa.
                Some(archivo) => format!("file:{archivo}?{}", servidor.puerto),
                None => format!("http://127.0.0.1:{}{ruta}", servidor.puerto),
            }))
            .env("NAVEGADOR_DATOS", perfil)
            .env("RUSTNAV_FALLOS", "1")
            .envs(entorno.iter().copied())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(perfil.join("registro.txt")).unwrap())
            .spawn()
            .unwrap()
    }

    pub fn id(&self) -> u32 {
        self.proceso.id()
    }

    pub fn comprobar_abierto(&mut self) {
        let salida = self.proceso.try_wait().unwrap();
        assert!(
            salida.is_none(),
            "el navegador se ha cerrado solo ({salida:?}); pedido: {:?}",
            self.servidor.resumen()
        );
    }

    /// Espera a que una ruta se haya pedido al menos `veces` veces.
    pub fn esperar(&mut self, ruta: &str, veces: usize) {
        let inicio = Instant::now();
        while self.servidor.veces(ruta) < veces {
            self.comprobar_abierto();
            assert!(
                inicio.elapsed() < Duration::from_secs(30),
                "{ruta}: {} de {veces}; pedido: {:?}",
                self.servidor.veces(ruta),
                self.servidor.resumen()
            );
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// La página que no ha fallado sigue trabajando a partir de ahora.
    pub fn comprobar_latido(&mut self) {
        let veces = self.servidor.veces("/latido") + 5;
        self.esperar("/latido", veces);
    }

    /// Cierra la ventana como lo haría una persona: tiene que terminar sin ayuda y sin error.
    pub fn cerrar(mut self) {
        self.terminar();
    }

    fn terminar(&mut self) {
        self.comprobar_abierto();
        let inicio = Instant::now();
        let mut avisos = 0;
        let salida = loop {
            if let Some(salida) = self.proceso.try_wait().unwrap() {
                break salida;
            }
            // El aviso no llega si la ventana todavía no está en pantalla, y la página va por su
            // cuenta: se repite cada segundo.
            if inicio.elapsed() >= Duration::from_secs(avisos) {
                avisos += 1;
                Command::new("taskkill")
                    .args(["/PID", &self.proceso.id().to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .unwrap();
            }
            assert!(inicio.elapsed() < Duration::from_secs(15), "no termina al cerrar la ventana");
            thread::sleep(Duration::from_millis(50));
        };
        assert!(salida.success(), "termina con error: {salida:?}");
    }
}

impl Drop for Navegador {
    fn drop(&mut self) {
        let _ = self.proceso.kill();
        let _ = self.proceso.wait();
        // Si la prueba falla, el registro se queda para poder mirarlo.
        if !thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.perfil);
        }
    }
}
