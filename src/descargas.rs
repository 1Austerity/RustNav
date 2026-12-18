//! Gestor de descargas. Cada descarga corre en su propio hilo.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use url::Url;

/// Extensiones que se descargan en lugar de abrirse como página.
const EXTENSIONES: &[&str] = &[
    "7z", "apk", "bin", "bz2", "deb", "dmg", "doc", "docx", "exe", "gz", "img", "iso", "jar",
    "msi", "odp", "ods", "odt", "pdf", "ppt", "pptx", "rar", "rpm", "tar", "tgz", "xls", "xlsx",
    "xz", "zip", "zst",
];

/// Archivos que ejecutan código: nunca se abren directamente desde el navegador.
const EJECUTABLES: &[&str] = &[
    "appref-ms", "bat", "chm", "cmd", "com", "cpl", "exe", "hta", "jar", "js", "jse", "lnk",
    "msc", "msi", "msp", "pif", "ps1", "reg", "scf", "scr", "url", "vbe", "vbs", "wsf", "wsh",
];

#[derive(Clone, PartialEq, Eq)]
pub enum Estado {
    EnCurso,
    Completada,
    Cancelada,
    Fallida(String),
}

pub struct Descarga {
    pub url: String,
    pub ruta: Mutex<PathBuf>,
    pub recibidos: AtomicU64,
    /// Cero cuando el servidor no informa el tamaño.
    pub total: AtomicU64,
    pub estado: Mutex<Estado>,
    pub cancelar: AtomicBool,
    pub anotada: AtomicBool,
}

impl Descarga {
    pub fn nombre(&self) -> String {
        self.ruta
            .lock()
            .unwrap()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "archivo".into())
    }

    pub fn estado(&self) -> Estado {
        self.estado.lock().unwrap().clone()
    }
}

pub fn parece_descarga(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    extension(Path::new(url.path())).is_some_and(|e| EXTENSIONES.contains(&e.as_str()))
}

pub fn es_ejecutable(ruta: &Path) -> bool {
    extension(ruta).is_some_and(|e| EJECUTABLES.contains(&e.as_str()))
}

fn extension(ruta: &Path) -> Option<String> {
    ruta.extension().map(|e| e.to_string_lossy().to_lowercase())
}

pub fn carpeta_descargas() -> PathBuf {
    if let Some(carpeta) = std::env::var_os("NAVEGADOR_DESCARGAS") {
        return PathBuf::from(carpeta);
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|casa| PathBuf::from(casa).join("Downloads"))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Deja un nombre de archivo sin rutas, caracteres prohibidos ni nombres reservados.
pub fn limpiar_nombre(nombre: &str) -> String {
    let base = nombre.rsplit(['/', '\\']).next().unwrap_or_default();
    let limpio: String = base
        .chars()
        .map(|c| {
            let invisible = c.is_control()
                || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            if invisible || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(180)
        .collect();
    let limpio = limpio.trim().trim_end_matches(['.', ' ']).trim_start_matches('.');
    if limpio.is_empty() {
        return "descarga".into();
    }
    let raiz = limpio.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reservado = matches!(raiz.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (raiz.len() == 4
            && (raiz.starts_with("COM") || raiz.starts_with("LPT"))
            && raiz.ends_with(|c: char| c.is_ascii_digit()));
    if reservado {
        format!("_{limpio}")
    } else {
        limpio.to_owned()
    }
}

fn nombre_desde_cabecera(valor: &str) -> Option<String> {
    let mut simple = None;
    for parte in valor.split(';').map(str::trim) {
        if let Some(codificado) = parte.strip_prefix("filename*=") {
            let datos = codificado.rsplit("''").next()?;
            return Some(decodificar_porcentaje(datos.trim_matches('"')));
        }
        if let Some(nombre) = parte.strip_prefix("filename=") {
            simple = Some(nombre.trim_matches('"').to_owned());
        }
    }
    simple
}

fn decodificar_porcentaje(texto: &str) -> String {
    let bytes = texto.as_bytes();
    let mut salida = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(valor) = u8::from_str_radix(hex, 16)
        {
            salida.push(valor);
            i += 3;
            continue;
        }
        salida.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&salida).into_owned()
}

fn ruta_libre(carpeta: &Path, nombre: &str) -> PathBuf {
    let original = carpeta.join(nombre);
    if !original.exists() {
        return original;
    }
    let ruta = Path::new(nombre);
    let raiz = ruta.file_stem().map(|s| s.to_string_lossy().into_owned());
    let raiz = raiz.unwrap_or_else(|| "descarga".into());
    let ext = ruta
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (1..)
        .map(|i| carpeta.join(format!("{raiz} ({i}){ext}")))
        .find(|candidata| !candidata.exists())
        .expect("la secuencia es infinita")
}

/// Inicia la descarga de `url`. `avisar` se llama cuando cambia el progreso.
pub fn iniciar(
    url: Url,
    cookies: String,
    avisar: impl Fn() + Send + 'static,
) -> Arc<Descarga> {
    let provisional = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .map(decodificar_porcentaje)
        .unwrap_or_default();
    let descarga = Arc::new(Descarga {
        url: url.to_string(),
        ruta: Mutex::new(carpeta_descargas().join(limpiar_nombre(&provisional))),
        recibidos: AtomicU64::new(0),
        total: AtomicU64::new(0),
        estado: Mutex::new(Estado::EnCurso),
        cancelar: AtomicBool::new(false),
        anotada: AtomicBool::new(false),
    });

    let compartida = descarga.clone();
    std::thread::spawn(move || {
        let resultado = descargar(&compartida, &url, &cookies, &avisar);
        let estado = match resultado {
            Ok(true) => Estado::Completada,
            Ok(false) => Estado::Cancelada,
            Err(error) => Estado::Fallida(error),
        };
        *compartida.estado.lock().unwrap() = estado;
        avisar();
    });
    descarga
}

fn descargar(
    descarga: &Descarga,
    url: &Url,
    cookies: &str,
    avisar: &dyn Fn(),
) -> Result<bool, String> {
    let agente: ureq::Agent = ureq::Agent::config_builder()
        // Una descarga cifrada no puede redirigirse a una conexión sin cifrar.
        .https_only(url.scheme() == "https")
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .build()
        .into();
    let mut peticion = agente
        .get(url.as_str())
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) RustNav/0.2");
    if !cookies.is_empty() {
        peticion = peticion.header("Cookie", cookies);
    }
    let mut respuesta = peticion.call().map_err(|e| e.to_string())?;

    let cabecera = |nombre: &str| {
        respuesta
            .headers()
            .get(nombre)
            .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
    };
    let total = cabecera("content-length").and_then(|v| v.parse::<u64>().ok());
    descarga.total.store(total.unwrap_or(0), Ordering::Relaxed);

    let carpeta = carpeta_descargas();
    fs::create_dir_all(&carpeta).map_err(|e| e.to_string())?;
    let nombre = cabecera("content-disposition")
        .and_then(|v| nombre_desde_cabecera(&v))
        .map(|n| limpiar_nombre(&n))
        .unwrap_or_else(|| descarga.nombre());
    let destino = ruta_libre(&carpeta, &nombre);
    *descarga.ruta.lock().unwrap() = destino.clone();

    let mut parcial = destino.clone().into_os_string();
    parcial.push(".parte");
    let parcial = PathBuf::from(parcial);
    let mut archivo = fs::File::create(&parcial).map_err(|e| e.to_string())?;
    let mut lector = respuesta.body_mut().as_reader();
    let mut bloque = vec![0u8; 64 * 1024];
    let mut ultimo_aviso = Instant::now();

    loop {
        if descarga.cancelar.load(Ordering::Relaxed) {
            drop(archivo);
            let _ = fs::remove_file(&parcial);
            return Ok(false);
        }
        let leidos = match lector.read(&mut bloque) {
            Ok(n) => n,
            Err(error) => {
                drop(archivo);
                let _ = fs::remove_file(&parcial);
                return Err(error.to_string());
            },
        };
        if leidos == 0 {
            break;
        }
        archivo
            .write_all(&bloque[..leidos])
            .map_err(|e| e.to_string())?;
        descarga
            .recibidos
            .fetch_add(leidos as u64, Ordering::Relaxed);
        if ultimo_aviso.elapsed() > Duration::from_millis(200) {
            ultimo_aviso = Instant::now();
            avisar();
        }
    }
    drop(archivo);
    fs::rename(&parcial, &destino).map_err(|e| e.to_string())?;
    marcar_como_descargado(&destino, url);
    Ok(true)
}

/// Marca de Windows «proviene de internet», para que SmartScreen lo revise al abrirlo.
fn marcar_como_descargado(ruta: &Path, url: &Url) {
    if cfg!(windows) {
        let mut flujo = ruta.as_os_str().to_owned();
        flujo.push(":Zone.Identifier");
        let _ = fs::write(flujo, format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={url}\r\n"));
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nombres_seguros() {
        assert_eq!(limpiar_nombre("../../etc/passwd"), "passwd");
        assert_eq!(limpiar_nombre(r"C:\Windows\system32\x.dll"), "x.dll");
        assert_eq!(limpiar_nombre("a<b>:c?.txt"), "a_b__c_.txt");
        assert_eq!(limpiar_nombre("CON.txt"), "_CON.txt");
        assert_eq!(limpiar_nombre("..."), "descarga");
        assert_eq!(limpiar_nombre("foto\u{202e}gpj.exe"), "foto_gpj.exe");
    }

    #[test]
    fn detecta_descargas_y_ejecutables() {
        let url = |u| Url::parse(u).unwrap();
        assert!(parece_descarga(&url("https://a.example/x/Setup.EXE?v=2")));
        assert!(!parece_descarga(&url("https://a.example/index.html")));
        assert!(es_ejecutable(Path::new("instalar.msi")));
        assert!(!es_ejecutable(Path::new("informe.pdf")));
    }

    #[test]
    fn lee_content_disposition() {
        assert_eq!(
            nombre_desde_cabecera("attachment; filename=\"a b.zip\"").as_deref(),
            Some("a b.zip")
        );
        assert_eq!(
            nombre_desde_cabecera("attachment; filename*=UTF-8''a%C3%B1o.pdf").as_deref(),
            Some("año.pdf")
        );
    }
}
