//! Gestor de descargas. Cada descarga corre en su propio hilo.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use servo::{Download, DownloadEvent};
use url::Url;

/// Extensión de los tipos más comunes, para los archivos que llegan sin nombre.
const EXTENSIONES: &[(&str, &str)] = &[
    ("application/gzip", "gz"),
    ("application/json", "json"),
    ("application/msword", "doc"),
    ("application/pdf", "pdf"),
    ("application/vnd.ms-excel", "xls"),
    ("application/vnd.ms-powerpoint", "ppt"),
    ("application/vnd.openxmlformats-officedocument.presentationml.presentation", "pptx"),
    ("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "xlsx"),
    ("application/vnd.openxmlformats-officedocument.wordprocessingml.document", "docx"),
    ("application/x-7z-compressed", "7z"),
    ("application/zip", "zip"),
    ("audio/mpeg", "mp3"),
    ("audio/wav", "wav"),
    ("image/gif", "gif"),
    ("image/jpeg", "jpg"),
    ("image/png", "png"),
    ("image/svg+xml", "svg"),
    ("image/webp", "webp"),
    ("text/calendar", "ics"),
    ("text/csv", "csv"),
    ("text/html", "html"),
    ("text/plain", "txt"),
    ("video/mp4", "mp4"),
    ("video/webm", "webm"),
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
    pub fn estado(&self) -> Estado {
        self.estado.lock().unwrap().clone()
    }
}

/// Una descarga que aún no ha empezado a guardarse.
pub enum Oferta {
    /// La pide el usuario desde un menú.
    Direccion(Url),
    /// La ha empezado una página y sus datos ya están llegando. Al soltarla se cancela.
    Pagina { descarga: Download, nombre: String },
}

impl Oferta {
    pub fn de_pagina(descarga: Download) -> Self {
        let nombre = nombre_de(
            descarga.content_disposition.as_deref(),
            descarga.suggested_name.as_deref(),
            descarga.url.as_url(),
            descarga.content_type.as_deref(),
        );
        Self::Pagina { descarga, nombre }
    }

    fn url(&self) -> &Url {
        match self {
            Self::Direccion(url) => url,
            Self::Pagina { descarga, .. } => descarga.url.as_url(),
        }
    }

    pub fn nombre(&self) -> &str {
        match self {
            Self::Direccion(url) => url.as_str(),
            Self::Pagina { nombre, .. } => nombre,
        }
    }

    pub fn es_programa(&self) -> bool {
        es_ejecutable(Path::new(match self {
            Self::Direccion(url) => url.path(),
            Self::Pagina { nombre, .. } => nombre,
        }))
    }

    /// El sitio del que viene, también si es un archivo hecho por la propia página (`blob:`).
    pub fn origen(&self) -> String {
        match self.url().origin() {
            url::Origin::Tuple(_, sitio, _) => sitio.to_string(),
            url::Origin::Opaque(_) => "la propia página".into(),
        }
    }
}

/// Manda el servidor, después el enlace y por último la dirección.
fn nombre_de(
    cabecera: Option<&[u8]>,
    propuesto: Option<&str>,
    url: &Url,
    tipo: Option<&str>,
) -> String {
    let de_url = || {
        let parte = url.path_segments()?.next_back()?;
        Some(decodificar_porcentaje(parte)).filter(|n| !n.is_empty())
    };
    let nombre = cabecera
        .and_then(|c| nombre_desde_cabecera(&String::from_utf8_lossy(c)))
        .or_else(|| propuesto.map(str::to_owned))
        .or_else(|| de_url().filter(|_| matches!(url.scheme(), "http" | "https")))
        .unwrap_or_default();
    let nombre = limpiar_nombre(&nombre);
    let conocida = tipo.and_then(|t| EXTENSIONES.iter().find(|(tipo, _)| *tipo == t));
    match conocida {
        Some((_, extension)) if Path::new(&nombre).extension().is_none() => {
            format!("{nombre}.{extension}")
        },
        _ => nombre,
    }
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
    for parte in partes_de_cabecera(valor) {
        let Some((clave, valor)) = parte.split_once('=') else {
            continue;
        };
        let valor = valor.trim();
        match clave.trim().to_ascii_lowercase().as_str() {
            "filename*" => {
                let datos = valor.trim_matches('"').splitn(3, '\'').last()?;
                return Some(decodificar_porcentaje(datos)).filter(|n| !n.is_empty());
            },
            "filename" => simple = Some(valor.trim_matches('"').replace("\\\"", "\"")),
            _ => {},
        }
    }
    simple.filter(|n| !n.is_empty())
}

/// Separa por `;`, salvo los que están entre comillas.
fn partes_de_cabecera(valor: &str) -> Vec<&str> {
    let (mut partes, mut inicio, mut comillas, mut escapado) = (Vec::new(), 0, false, false);
    for (i, c) in valor.char_indices() {
        match c {
            _ if escapado => escapado = false,
            '\\' if comillas => escapado = true,
            '"' => comillas = !comillas,
            ';' if !comillas => {
                partes.push(&valor[inicio..i]);
                inicio = i + 1;
            },
            _ => {},
        }
    }
    partes.push(&valor[inicio..]);
    partes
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

/// El primer nombre que no existe, a partir de la copia número `desde`.
fn ruta_libre(carpeta: &Path, nombre: &str, desde: u32) -> PathBuf {
    let original = carpeta.join(nombre);
    if desde == 0 && !original.exists() {
        return original;
    }
    let ruta = Path::new(nombre);
    let raiz = ruta.file_stem().map(|s| s.to_string_lossy().into_owned());
    let raiz = raiz.unwrap_or_else(|| "descarga".into());
    let ext = ruta
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (desde.max(1)..)
        .map(|i| carpeta.join(format!("{raiz} ({i}){ext}")))
        .find(|candidata| !candidata.exists())
        .expect("la secuencia es infinita")
}

/// Lanza una descarga en su hilo. `avisar` se llama cuando cambia el progreso.
fn lanzar(
    url: &Url,
    nombre: &str,
    avisar: impl Fn() + Send + 'static,
    tarea: impl FnOnce(&Descarga, &dyn Fn()) -> Result<bool, String> + Send + 'static,
) -> Arc<Descarga> {
    let descarga = Arc::new(Descarga {
        // Una dirección `data:` lleva dentro el archivo entero.
        url: if url.scheme() == "data" { "data:".into() } else { url.to_string() },
        ruta: Mutex::new(carpeta_descargas().join(nombre)),
        recibidos: AtomicU64::new(0),
        total: AtomicU64::new(0),
        estado: Mutex::new(Estado::EnCurso),
        cancelar: AtomicBool::new(false),
        anotada: AtomicBool::new(false),
    });
    let compartida = descarga.clone();
    std::thread::spawn(move || {
        let estado = match tarea(&compartida, &avisar) {
            Ok(true) => Estado::Completada,
            Ok(false) => Estado::Cancelada,
            Err(error) => Estado::Fallida(error),
        };
        *compartida.estado.lock().unwrap() = estado;
        avisar();
    });
    descarga
}

/// Guarda lo que ya está recibiendo el motor.
pub fn recibir(
    origen: Download,
    nombre: &str,
    avisar: impl Fn() + Send + 'static,
) -> Arc<Descarga> {
    let url = origen.url.as_url().clone();
    let propio = nombre.to_owned();
    lanzar(&url.clone(), nombre, avisar, move |descarga, avisar| {
        descarga
            .total
            .store(origen.content_length.unwrap_or(0), Ordering::Relaxed);
        guardar(descarga, &propio, &url, avisar, |archivo| match origen.next_event() {
            DownloadEvent::Chunk(datos) => {
                archivo.write_all(&datos).map_err(|e| e.to_string())?;
                Ok(Some(datos.len()))
            },
            DownloadEvent::Done => Ok(None),
            DownloadEvent::Error(error) => Err(error),
        })
    })
}

/// Escribe en un archivo aparte, que solo toma su nombre cuando está completo. `trozo` escribe lo
/// siguiente que llegue y dice cuánto era.
fn guardar(
    descarga: &Descarga,
    nombre: &str,
    url: &Url,
    avisar: &dyn Fn(),
    mut trozo: impl FnMut(&mut fs::File) -> Result<Option<usize>, String>,
) -> Result<bool, String> {
    let carpeta = carpeta_descargas();
    fs::create_dir_all(&carpeta).map_err(|e| e.to_string())?;
    let (destino, parcial, mut archivo) = reservar(&carpeta, nombre)?;
    *descarga.ruta.lock().unwrap() = destino.clone();

    let mut ultimo_aviso = Instant::now();
    let resultado = loop {
        if descarga.cancelar.load(Ordering::Relaxed) {
            break Ok(false);
        }
        match trozo(&mut archivo) {
            Ok(Some(bytes)) => descarga.recibidos.fetch_add(bytes as u64, Ordering::Relaxed),
            Ok(None) => break Ok(true),
            Err(error) => break Err(error),
        };
        if ultimo_aviso.elapsed() > Duration::from_millis(200) {
            ultimo_aviso = Instant::now();
            avisar();
        }
    };
    drop(archivo);
    let resultado = match resultado {
        Ok(true) => fs::rename(&parcial, &destino)
            .map(|()| true)
            .map_err(|e| e.to_string()),
        otro => otro,
    };
    match resultado {
        Ok(true) => marcar_como_descargado(&destino, url),
        _ => {
            let _ = fs::remove_file(&parcial);
        },
    }
    resultado
}

/// Elige un nombre que no use nadie, tampoco otra descarga que aún no ha terminado.
fn reservar(carpeta: &Path, nombre: &str) -> Result<(PathBuf, PathBuf, fs::File), String> {
    let mut intento = 0;
    loop {
        let destino = ruta_libre(carpeta, nombre, intento);
        let mut parcial = destino.clone().into_os_string();
        parcial.push(".parte");
        let parcial = PathBuf::from(parcial);
        match fs::File::create_new(&parcial) {
            Ok(archivo) => return Ok((destino, parcial, archivo)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && intento < 1000 => {
                intento += 1;
            },
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Inicia la descarga de `url`, pedida por el usuario desde un menú.
pub fn iniciar(
    url: Url,
    cookies: String,
    avisar: impl Fn() + Send + 'static,
) -> Arc<Descarga> {
    let provisional = nombre_de(None, None, &url, None);
    lanzar(&url.clone(), &provisional, avisar, move |descarga, avisar| {
        descargar(descarga, &url, &cookies, avisar)
    })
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

    let nombre = nombre_de(
        cabecera("content-disposition").as_deref().map(str::as_bytes),
        None,
        url,
        cabecera("content-type").as_deref().and_then(|t| t.split(';').next()),
    );
    let mut lector = respuesta.body_mut().as_reader();
    let mut bloque = vec![0u8; 64 * 1024];
    guardar(descarga, &nombre, url, avisar, |archivo| {
        let leidos = lector.read(&mut bloque).map_err(|e| e.to_string())?;
        archivo.write_all(&bloque[..leidos]).map_err(|e| e.to_string())?;
        Ok((leidos > 0).then_some(leidos))
    })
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
    fn detecta_ejecutables() {
        let oferta = |u| Oferta::Direccion(Url::parse(u).unwrap());
        assert!(oferta("https://a.example/x/Setup.EXE?v=2").es_programa());
        assert!(!oferta("https://a.example/index.html").es_programa());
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
        let nombre = |v| nombre_desde_cabecera(v);
        assert_eq!(nombre("attachment; FileName = \"a;b.txt\"; size=3").as_deref(), Some("a;b.txt"));
        assert_eq!(nombre(r#"attachment; filename="a \"b\".txt""#).as_deref(), Some("a \"b\".txt"));
        assert_eq!(
            nombre("attachment; filename=malo.txt; filename*=utf-8'es'bueno.txt").as_deref(),
            Some("bueno.txt")
        );
        assert_eq!(nombre("attachment"), None);
        assert_eq!(nombre("attachment; filename=\"\""), None);
    }

    #[test]
    fn elige_el_nombre() {
        let url = Url::parse("https://a.example/ver/informe%20anual?id=3").unwrap();
        let blob = Url::parse("blob:https://a.example/0b1c").unwrap();
        let cabecera: Option<&[u8]> = Some(b"attachment; filename=../del-servidor.csv");
        assert_eq!(nombre_de(cabecera, Some("del-enlace.csv"), &url, None), "del-servidor.csv");
        assert_eq!(nombre_de(None, Some("del-enlace.csv"), &url, None), "del-enlace.csv");
        let pdf = Some("application/pdf");
        assert_eq!(nombre_de(None, None, &url, pdf), "informe anual.pdf");
        assert_eq!(nombre_de(None, None, &blob, pdf), "descarga.pdf");
        assert_eq!(nombre_de(None, Some("programa.exe"), &blob, pdf), "programa.exe");
    }

    #[test]
    fn una_copia_a_medias_reserva_su_nombre() {
        let carpeta = std::env::temp_dir().join(format!("rustnav-reserva-{}", std::process::id()));
        fs::create_dir_all(&carpeta).unwrap();
        let (primera, ..) = reservar(&carpeta, "a.txt").unwrap();
        let (segunda, ..) = reservar(&carpeta, "a.txt").unwrap();
        fs::write(&primera, "hecho").unwrap();
        let (tercera, ..) = reservar(&carpeta, "a.txt").unwrap();
        fs::remove_dir_all(&carpeta).unwrap();
        assert_eq!(primera.file_name().unwrap(), "a.txt");
        assert_eq!(segunda.file_name().unwrap(), "a (1).txt");
        assert_eq!(tercera.file_name().unwrap(), "a (2).txt");
    }
}
