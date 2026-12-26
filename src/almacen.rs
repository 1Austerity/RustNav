//! Datos persistentes del usuario: ajustes, marcadores, historial, sesión y descargas.
//! Todo se guarda como JSON en la carpeta de datos, con escritura atómica.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const NOMBRE_APP: &str = "RustNav";
const MAX_HISTORIAL: usize = 5000;

/// Títulos de las páginas de error de `vendor/servo-default-resources/resources`.
pub const TITULOS_DE_ERROR: [&str; 3] = [
    "No se pudo cargar la página",
    "Conexión no segura",
    "La página ha fallado",
];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tema {
    Sistema,
    Claro,
    Oscuro,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Buscador {
    DuckDuckGo,
    Google,
    Bing,
    Brave,
    Wikipedia,
}

impl Buscador {
    pub const TODOS: [Buscador; 5] = [
        Buscador::DuckDuckGo,
        Buscador::Google,
        Buscador::Bing,
        Buscador::Brave,
        Buscador::Wikipedia,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Buscador::DuckDuckGo => "DuckDuckGo",
            Buscador::Google => "Google",
            Buscador::Bing => "Bing",
            Buscador::Brave => "Brave Search",
            Buscador::Wikipedia => "Wikipedia",
        }
    }

    pub fn base(self) -> &'static str {
        match self {
            Buscador::DuckDuckGo => "https://html.duckduckgo.com/html/",
            Buscador::Google => "https://www.google.com/search",
            Buscador::Bing => "https://www.bing.com/search",
            Buscador::Brave => "https://search.brave.com/search",
            Buscador::Wikipedia => "https://es.wikipedia.org/w/index.php",
        }
    }

    pub fn parametro(self) -> &'static str {
        match self {
            Buscador::Wikipedia => "search",
            _ => "q",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    pub tema: Tema,
    pub color_acento: usize,
    pub buscador: Buscador,
    /// Vacío significa la página de inicio propia del navegador.
    pub pagina_inicio: String,
    pub restaurar_sesion: bool,
    pub barra_marcadores: bool,
    pub pestanas_verticales: bool,
    /// Con pestañas verticales, mostrar solo los iconos.
    pub lateral_contraida: bool,
    /// Dibujar la carta náutica en la pestaña nueva.
    pub fondo_inicio: bool,
    /// Veces que se pidió otro fondo.
    pub cambios_fondo: u64,
    pub bloquear_rastreadores: bool,
    /// Listas de filtros que no se usan. Así, las que se añadan más adelante valen de entrada.
    pub listas_apagadas: Vec<String>,
    /// Sitios en los que el usuario apagó el escudo.
    pub sitios_sin_escudo: Vec<String>,
    /// Convierte todo http en https.
    pub solo_https: bool,
    pub bloquear_emergentes: bool,
    /// Sin compilador JIT ni WebAssembly ni WebGL 2: menos superficie de ataque.
    pub seguridad_reforzada: bool,
    /// Un proceso para cada sitio, encerrado y sin acceso a los archivos del usuario.
    pub aislar_sitios: bool,
    pub borrar_cookies_al_salir: bool,
    pub suspender_pestanas: bool,
    /// Minutos sin mirar una pestaña antes de liberar su memoria.
    pub minutos_para_suspender: u64,
    pub zoom_predeterminado: f32,
    /// Los colores de fondo gastan mucha tinta: se dejan fuera si no se piden.
    pub imprimir_fondos: bool,
    /// El título, la dirección, la fecha y el número de hoja en los márgenes.
    pub imprimir_encabezado: bool,
    pub herramientas_desarrollo: bool,
    /// Decisiones de permisos recordadas, por «origen|permiso».
    pub permisos: HashMap<String, bool>,
}

impl Default for Ajustes {
    fn default() -> Self {
        Self {
            tema: Tema::Sistema,
            color_acento: 0,
            buscador: Buscador::DuckDuckGo,
            pagina_inicio: String::new(),
            restaurar_sesion: true,
            barra_marcadores: true,
            pestanas_verticales: false,
            lateral_contraida: false,
            fondo_inicio: true,
            cambios_fondo: 0,
            sitios_sin_escudo: Vec::new(),
            bloquear_rastreadores: true,
            listas_apagadas: Vec::new(),
            solo_https: true,
            bloquear_emergentes: true,
            seguridad_reforzada: false,
            aislar_sitios: false,
            borrar_cookies_al_salir: false,
            suspender_pestanas: true,
            minutos_para_suspender: 5,
            zoom_predeterminado: 1.0,
            imprimir_fondos: false,
            imprimir_encabezado: true,
            herramientas_desarrollo: false,
            permisos: HashMap::new(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Marcador {
    pub titulo: String,
    pub url: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Visita {
    pub titulo: String,
    pub url: String,
    /// Segundos desde la época Unix.
    pub fecha: i64,
    pub veces: u32,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PestanaGuardada {
    pub titulo: String,
    pub url: String,
    #[serde(default)]
    pub fijada: bool,
}

/// Lo que el escudo ha parado desde que se usa el navegador.
#[derive(Clone, Serialize, Deserialize)]
pub struct Estadisticas {
    pub bloqueados: u64,
    pub desde: i64,
}

impl Default for Estadisticas {
    fn default() -> Self {
        Self {
            bloqueados: 0,
            desde: chrono::Utc::now().timestamp(),
        }
    }
}

#[derive(Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sesion {
    pub pestanas: Vec<PestanaGuardada>,
    pub activa: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct DescargaGuardada {
    pub url: String,
    pub ruta: PathBuf,
    pub bytes: u64,
    pub fecha: i64,
}

#[derive(Default, Clone, Copy)]
struct Cambios {
    ajustes: bool,
    marcadores: bool,
    historial: bool,
    descargas: bool,
    sesion: bool,
    estadisticas: bool,
}

pub struct Almacen {
    pub carpeta: PathBuf,
    /// En modo privado no se escribe nada en disco.
    pub privado: bool,
    pub ajustes: Ajustes,
    pub marcadores: Vec<Marcador>,
    /// Ordenado de la visita más antigua a la más reciente.
    pub historial: Vec<Visita>,
    pub descargas: Vec<DescargaGuardada>,
    pub sesion: Sesion,
    pub estadisticas: Estadisticas,
    cambios: Cambios,
}

impl Almacen {
    pub fn carpeta_predeterminada() -> PathBuf {
        if let Some(carpeta) = std::env::var_os("NAVEGADOR_DATOS") {
            return PathBuf::from(carpeta);
        }
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let carpeta = base.join("RustNav");
        // Los datos de cuando el navegador tenía otro nombre se conservan.
        let anterior = base.join("NavegadorOxido");
        if !carpeta.exists() && anterior.exists() {
            let _ = fs::rename(anterior, &carpeta);
        }
        carpeta
    }

    pub fn abrir(carpeta: PathBuf, privado: bool) -> Self {
        let _ = fs::create_dir_all(&carpeta);
        let mut ajustes: Ajustes = leer(&carpeta.join("ajustes.json"));
        ajustes.permisos = por_origen(std::mem::take(&mut ajustes.permisos));
        let marcadores = leer(&carpeta.join("marcadores.json"));
        let estadisticas = leer(&carpeta.join("estadisticas.json"));
        let (historial, descargas, sesion) = if privado {
            Default::default()
        } else {
            (
                leer(&carpeta.join("historial.json")),
                leer(&carpeta.join("descargas.json")),
                leer(&carpeta.join("sesion.json")),
            )
        };
        Self {
            carpeta,
            privado,
            ajustes,
            marcadores,
            historial,
            descargas,
            sesion,
            estadisticas,
            cambios: Cambios::default(),
        }
    }

    pub fn marcar_ajustes(&mut self) {
        self.cambios.ajustes = true;
    }

    pub fn marcar_marcadores(&mut self) {
        self.cambios.marcadores = true;
    }

    pub fn marcar_descargas(&mut self) {
        self.cambios.descargas = true;
    }

    pub fn contar_bloqueo(&mut self) {
        self.estadisticas.bloqueados += 1;
        self.cambios.estadisticas = true;
    }

    /// Los iconos revelan qué sitios se visitaron: se borran con el historial.
    /// Borra lo que Windows guarda por sitio para el contenido protegido (`MediaKeySystemAccess`):
    /// un identificador y sus certificados. `elegido` recibe el servidor de cada sitio.
    pub fn borrar_claves(&self, elegido: impl Fn(&str) -> bool) {
        let Ok(sitios) = std::fs::read_dir(self.carpeta.join("perfil").join("claves")) else {
            return;
        };
        for sitio in sitios.flatten() {
            let nombre = sitio.file_name().to_string_lossy().into_owned();
            // El motor las llama «https%servidor%puerto».
            if nombre.split('%').nth(1).is_some_and(&elegido)
                && let Err(error) = std::fs::remove_dir_all(sitio.path())
            {
                log::warn!("No se han podido borrar las claves de {nombre}: {error}");
            }
        }
    }

    pub fn carpeta_iconos(&self) -> PathBuf {
        self.carpeta.join("iconos")
    }

    pub fn con_escudo(&self, url: &str) -> bool {
        self.ajustes.bloquear_rastreadores
            && crate::direccion::sitio(url)
                .is_none_or(|s| !self.ajustes.sitios_sin_escudo.contains(&s))
    }

    pub fn es_marcador(&self, url: &str) -> bool {
        self.marcadores.iter().any(|m| m.url == url)
    }

    pub fn alternar_marcador(&mut self, titulo: &str, url: &str) {
        if self.es_marcador(url) {
            self.marcadores.retain(|m| m.url != url);
        } else {
            self.marcadores.push(Marcador {
                titulo: titulo.to_owned(),
                url: url.to_owned(),
            });
        }
        self.cambios.marcadores = true;
    }

    pub fn registrar_visita(&mut self, titulo: &str, url: &str, fecha: i64) {
        // Una página que no cargó no es una visita: llenaría el inicio de errores.
        if TITULOS_DE_ERROR.contains(&titulo) {
            return;
        }
        if self.privado || !(url.starts_with("http") || url.starts_with("file:")) {
            return;
        }
        let mut veces = 1;
        if let Some(i) = self.historial.iter().rposition(|v| v.url == url) {
            veces = self.historial.remove(i).veces + 1;
        }
        self.historial.push(Visita {
            titulo: titulo.to_owned(),
            url: url.to_owned(),
            fecha,
            veces,
        });
        if self.historial.len() > MAX_HISTORIAL {
            let sobran = self.historial.len() - MAX_HISTORIAL;
            self.historial.drain(..sobran);
        }
        self.cambios.historial = true;
    }

    /// Completa el título de una visita que aún no lo tenía. Nunca lo cambia: al
    /// volver atrás, el título nuevo llega antes que la dirección nueva.
    pub fn actualizar_titulo(&mut self, url: &str, titulo: &str) {
        if let Some(visita) = self.historial.iter_mut().rev().find(|v| v.url == url)
            && visita.titulo.is_empty()
        {
            visita.titulo = titulo.to_owned();
            self.cambios.historial = true;
        }
    }

    pub fn borrar_visita(&mut self, url: &str) {
        self.historial.retain(|v| v.url != url);
        self.cambios.historial = true;
    }

    pub fn borrar_historial(&mut self) {
        self.historial.clear();
        let _ = fs::remove_dir_all(self.carpeta_iconos());
        self.cambios.historial = true;
    }

    pub fn guardar_sesion(&mut self, sesion: Sesion) {
        if !self.privado && self.sesion != sesion {
            self.sesion = sesion;
            self.cambios.sesion = true;
        }
    }

    /// Sugerencias para la barra de direcciones: marcadores e historial que coinciden.
    pub fn sugerencias(&self, texto: &str, limite: usize) -> Vec<(String, String, bool)> {
        let texto = texto.trim().to_lowercase();
        if texto.is_empty() {
            return Vec::new();
        }
        let coincide = |titulo: &str, url: &str| {
            titulo.to_lowercase().contains(&texto) || url.to_lowercase().contains(&texto)
        };
        let mut salida: Vec<(String, String, bool)> = self
            .marcadores
            .iter()
            .filter(|m| coincide(&m.titulo, &m.url))
            .take(limite)
            .map(|m| (m.titulo.clone(), m.url.clone(), true))
            .collect();

        let mut visitas: Vec<&Visita> = self
            .historial
            .iter()
            .rev()
            .filter(|v| coincide(&v.titulo, &v.url))
            .collect();
        // Primero lo más visitado; el orden estable conserva lo reciente en los empates.
        visitas.sort_by_key(|v| std::cmp::Reverse(v.veces));
        for visita in visitas {
            if salida.len() >= limite {
                break;
            }
            if !salida.iter().any(|(_, url, _)| url == &visita.url) {
                salida.push((visita.titulo.clone(), visita.url.clone(), false));
            }
        }
        salida
    }

    /// Escribe en disco lo que haya cambiado.
    pub fn guardar(&mut self) {
        let cambios = std::mem::take(&mut self.cambios);
        if self.privado {
            // Los ajustes y marcadores sí son del usuario; lo demás no se persiste.
            if cambios.ajustes {
                escribir(&self.carpeta.join("ajustes.json"), &self.ajustes);
            }
            if cambios.marcadores {
                escribir(&self.carpeta.join("marcadores.json"), &self.marcadores);
            }
            return;
        }
        if cambios.ajustes {
            escribir(&self.carpeta.join("ajustes.json"), &self.ajustes);
        }
        if cambios.marcadores {
            escribir(&self.carpeta.join("marcadores.json"), &self.marcadores);
        }
        if cambios.historial {
            escribir(&self.carpeta.join("historial.json"), &self.historial);
        }
        if cambios.descargas {
            escribir(&self.carpeta.join("descargas.json"), &self.descargas);
        }
        if cambios.sesion {
            escribir(&self.carpeta.join("sesion.json"), &self.sesion);
        }
        if cambios.estadisticas {
            escribir(&self.carpeta.join("estadisticas.json"), &self.estadisticas);
        }
    }
}

/// Hasta la versión 1.0 los permisos se guardaban solo con el nombre del sitio, y el motor nunca los
/// ha concedido sin cifrar.
fn por_origen(permisos: HashMap<String, bool>) -> HashMap<String, bool> {
    permisos
        .into_iter()
        .filter(|(clave, _)| !clave.starts_with("esta página|"))
        .map(|(clave, permitido)| match clave.contains("://") {
            true => (clave, permitido),
            false => (format!("https://{clave}"), permitido),
        })
        .collect()
}

fn leer<T: DeserializeOwned + Default>(ruta: &Path) -> T {
    let Ok(texto) = fs::read_to_string(ruta) else {
        return T::default();
    };
    match serde_json::from_str(&texto) {
        Ok(valor) => valor,
        Err(error) => {
            // Se conserva el archivo dañado para no perder los datos al sobrescribir.
            log::warn!("No se pudo leer {}: {error}", ruta.display());
            let _ = fs::copy(ruta, ruta.with_extension("json.danado"));
            T::default()
        },
    }
}

fn escribir<T: Serialize>(ruta: &Path, valor: &T) {
    let temporal = ruta.with_extension("tmp");
    let resultado = serde_json::to_vec_pretty(valor)
        .map_err(std::io::Error::other)
        .and_then(|bytes| fs::write(&temporal, bytes))
        .and_then(|()| fs::rename(&temporal, ruta));
    if let Err(error) = resultado {
        log::warn!("No se pudo guardar {}: {error}", ruta.display());
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn almacen(nombre: &str, privado: bool) -> Almacen {
        let carpeta = std::env::temp_dir().join(format!("rustnav-prueba-{nombre}"));
        let _ = fs::remove_dir_all(&carpeta);
        Almacen::abrir(carpeta, privado)
    }

    #[test]
    fn marcadores_se_alternan() {
        let mut a = almacen("marcadores", false);
        a.alternar_marcador("Ejemplo", "https://example.com/");
        assert!(a.es_marcador("https://example.com/"));
        a.alternar_marcador("Ejemplo", "https://example.com/");
        assert!(!a.es_marcador("https://example.com/"));
    }

    #[test]
    fn borra_las_claves_del_sitio() {
        let a = almacen("claves", false);
        let claves = a.carpeta.join("perfil/claves");
        for sitio in ["https%uno.example%443", "https%dos.example%443"] {
            fs::create_dir_all(claves.join(sitio)).unwrap();
        }
        a.borrar_claves(|servidor| servidor == "uno.example");
        assert!(!claves.join("https%uno.example%443").exists());
        assert!(claves.join("https%dos.example%443").exists());
    }

    #[test]
    fn historial_agrupa_y_persiste() {
        let mut a = almacen("historial", false);
        a.registrar_visita("Uno", "https://uno.example/", 1);
        a.registrar_visita("Dos", "https://dos.example/", 2);
        a.registrar_visita("Uno", "https://uno.example/", 3);
        assert_eq!(a.historial.len(), 2);
        assert_eq!(a.historial.last().unwrap().veces, 2);
        a.guardar();
        let b = Almacen::abrir(a.carpeta.clone(), false);
        assert_eq!(b.historial.len(), 2);
    }

    #[test]
    fn el_titulo_solo_se_completa() {
        let mut a = almacen("titulos", false);
        a.registrar_visita("", "https://uno.example/", 1);
        a.actualizar_titulo("https://uno.example/", "Uno");
        a.actualizar_titulo("https://uno.example/", "Otra");
        assert_eq!(a.historial[0].titulo, "Uno");
    }

    #[test]
    fn las_paginas_de_error_no_se_registran() {
        let mut a = almacen("errores", false);
        for titulo in TITULOS_DE_ERROR {
            a.registrar_visita(titulo, "https://caida.example/", 1);
        }
        assert!(a.historial.is_empty());
    }

    #[test]
    fn el_escudo_se_apaga_por_sitio() {
        let mut a = almacen("escudo", false);
        a.ajustes.sitios_sin_escudo.push("uno.example".into());
        assert!(!a.con_escudo("https://www.uno.example/x"));
        assert!(a.con_escudo("https://dos.example/"));
        a.ajustes.bloquear_rastreadores = false;
        assert!(!a.con_escudo("https://dos.example/"));
    }

    #[test]
    fn lee_permisos_de_versiones_anteriores() {
        let viejos = ["a.example|Camera", "esta página|Camera", "https://b.example:8443|Camera"];
        let mut claves: Vec<_> = por_origen(viejos.map(|c| (c.to_owned(), true)).into())
            .into_keys()
            .collect();
        claves.sort();
        assert_eq!(claves, ["https://a.example|Camera", "https://b.example:8443|Camera"]);
    }

    #[test]
    fn lee_sesiones_de_versiones_anteriores() {
        let vieja = r#"{"pestanas":[{"titulo":"T","url":"https://a.example/"}],"activa":0}"#;
        let sesion: Sesion = serde_json::from_str(vieja).unwrap();
        assert!(!sesion.pestanas[0].fijada);
    }

    #[test]
    fn modo_privado_no_registra() {
        let mut a = almacen("privado", true);
        a.registrar_visita("Secreto", "https://secreto.example/", 1);
        assert!(a.historial.is_empty());
    }
}
