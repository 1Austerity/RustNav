//! Bloqueo de rastreadores y publicidad con las listas de filtros que usan otros bloqueadores
//! (EasyList y compañía). Se bajan solas y se guardan en el perfil. Mientras no hay ninguna, en el
//! primer arranque o con todas apagadas, se usa una lista corta de dominios conocidos.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use adblock::request::Request;
use adblock::url_parser::{ResolvesDomain, set_domain_resolver};
use net_traits::pub_domains::{is_pub_domain, reg_suffix};

pub struct Lista {
    /// Nombre del archivo y de la lista en los ajustes: no se puede cambiar.
    pub id: &'static str,
    pub nombre: &'static str,
    pub detalle: &'static str,
    direccion: &'static str,
}

pub const LISTAS: [Lista; 3] = [
    Lista {
        id: "easylist",
        nombre: "EasyList",
        detalle: "Lista de anuncios.",
        direccion: "https://easylist.to/easylist/easylist.txt",
    },
    Lista {
        id: "easyprivacy",
        nombre: "EasyPrivacy",
        detalle: "Lista de rastreadores y de medidores de visitas.",
        direccion: "https://easylist.to/easylist/easyprivacy.txt",
    },
    Lista {
        id: "easylistspanish",
        nombre: "EasyList en español",
        detalle: "Lista de anuncios de webs en español.",
        direccion: "https://easylist-downloads.adblockplus.org/easylistspanish.txt",
    },
];

/// Lo que piden las propias listas («Expires: 4 days»).
const CADUCA: Duration = Duration::from_secs(4 * 24 * 3600);
/// Cada cuánto se mira si alguna ha caducado, o se reintenta la que falló.
const REVISAR: Duration = Duration::from_secs(3600);
/// La mayor ocupa 2 MB: más de esto no es una lista.
const LIMITE: u64 = 30 * 1024 * 1024;

/// Qué parte del nombre de un servidor es el sitio, con la misma lista que usa el motor.
struct Sitios;

impl ResolvesDomain for Sitios {
    fn get_host_domain(&self, host: &str) -> (usize, usize) {
        (host.len() - reg_suffix(host).len(), host.len())
    }

    fn is_public_suffix(&self, domain: &str) -> bool {
        is_pub_domain(domain)
    }
}

#[derive(Default)]
struct Cargado {
    motor: Option<Arc<Engine>>,
    /// Cuándo se bajó la más antigua de las que se usan.
    fecha: Option<SystemTime>,
    fallo: bool,
}

pub struct Bloqueador {
    carpeta: PathBuf,
    /// Las ventanas privadas usan lo que haya, pero no escriben nada.
    puede_bajar: bool,
    cargado: Arc<Mutex<Cargado>>,
    trabajando: Arc<AtomicBool>,
    revisado: Cell<Option<Instant>>,
    /// Las listas que se están usando, o `None` antes de la primera vez.
    en_uso: RefCell<Option<Vec<&'static str>>>,
    avisar: Arc<dyn Fn() + Send + Sync>,
}

impl Bloqueador {
    pub fn nuevo(carpeta: PathBuf, puede_bajar: bool, avisar: Arc<dyn Fn() + Send + Sync>) -> Self {
        static UNA_VEZ: Once = Once::new();
        UNA_VEZ.call_once(|| drop(set_domain_resolver(Box::new(Sitios))));
        Self {
            carpeta,
            puede_bajar,
            cargado: Arc::default(),
            trabajando: Arc::default(),
            revisado: Cell::new(None),
            en_uso: RefCell::new(None),
            avisar,
        }
    }

    /// Se puede llamar a menudo: solo trabaja, y en otro hilo, si cambian las listas elegidas, si
    /// toca mirar si han caducado o si se pide.
    pub fn poner_al_dia(&self, apagadas: &[String], ahora_mismo: bool) {
        let elegidas: Vec<&'static Lista> = LISTAS
            .iter()
            .filter(|lista| !apagadas.iter().any(|id| id == lista.id))
            .collect();
        let ids: Vec<&'static str> = elegidas.iter().map(|lista| lista.id).collect();
        let cambian = self.en_uso.borrow().as_ref() != Some(&ids);
        let toca = self.revisado.get().is_none_or(|cuando| cuando.elapsed() > REVISAR);
        if !(cambian || toca || ahora_mismo) || self.trabajando.swap(true, Ordering::AcqRel) {
            return;
        }
        self.revisado.set(Some(Instant::now()));
        *self.en_uso.borrow_mut() = Some(ids);

        let carpeta = self.carpeta.clone();
        let puede_bajar = self.puede_bajar;
        let cargado = self.cargado.clone();
        let trabajando = self.trabajando.clone();
        let avisar = self.avisar.clone();
        let hilo = thread::Builder::new().name("filtros".to_owned()).spawn(move || {
            if cambian {
                cargar(&carpeta, &elegidas, &cargado);
            }
            if puede_bajar {
                let (mut nuevas, mut fallo) = (false, false);
                for lista in &elegidas {
                    let ruta = ruta(&carpeta, lista);
                    if !ahora_mismo && !caducada(&ruta) {
                        continue;
                    }
                    match bajar(lista.direccion).and_then(|texto| guardar(&ruta, &texto)) {
                        Ok(()) => nuevas = true,
                        Err(error) => {
                            log::warn!("No se ha podido actualizar {}: {error}", lista.nombre);
                            fallo = true;
                        },
                    }
                }
                if nuevas {
                    cargar(&carpeta, &elegidas, &cargado);
                }
                cerrojo(&cargado).fallo = fallo;
            }
            trabajando.store(false, Ordering::Release);
            avisar();
        });
        if let Err(error) = hilo {
            log::warn!("No se han podido preparar los filtros: {error}");
            self.trabajando.store(false, Ordering::Release);
        }
    }

    /// `origen` es la página o el marco que pide `url`, y `tipo` lo que espera recibir, con el
    /// nombre que le da la norma Fetch.
    pub fn bloquea(&self, url: &str, host: &str, origen: &str, tipo: &str, metodo: &str) -> bool {
        let motor = cerrojo(&self.cargado).motor.clone();
        let Some(motor) = motor else {
            return dominio_conocido(host);
        };
        let tipo = match tipo {
            "script" | "worker" | "sharedworker" | "serviceworker" | "audioworklet" => "script",
            "style" => "stylesheet",
            "image" => "image",
            "font" => "font",
            "iframe" | "frame" => "subdocument",
            "audio" | "video" | "track" => "media",
            "object" | "embed" => "object",
            "" | "json" | "text" => "xmlhttprequest",
            _ => "other",
        };
        Request::new(url, origen, tipo, metodo)
            .is_ok_and(|peticion| motor.check_network_request(&peticion).should_block())
    }

    pub fn trabajando(&self) -> bool {
        self.trabajando.load(Ordering::Acquire)
    }

    /// Cuándo se bajaron las listas que se usan, y si ha fallado el último intento.
    pub fn estado(&self) -> (Option<SystemTime>, bool) {
        let cargado = cerrojo(&self.cargado);
        (cargado.fecha, cargado.fallo)
    }
}

fn cerrojo<T>(cerrojo: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    cerrojo.lock().unwrap_or_else(PoisonError::into_inner)
}

fn ruta(carpeta: &Path, lista: &Lista) -> PathBuf {
    carpeta.join(lista.id).with_extension("txt")
}

fn fecha(ruta: &Path) -> Option<SystemTime> {
    fs::metadata(ruta).and_then(|datos| datos.modified()).ok()
}

/// También si la fecha es del futuro: el reloj estaba mal, y si no, no se renovaría nunca.
fn caducada(ruta: &Path) -> bool {
    fecha(ruta).is_none_or(|fecha| fecha.elapsed().map_or(true, |edad| edad > CADUCA))
}

fn cargar(carpeta: &Path, listas: &[&Lista], cargado: &Mutex<Cargado>) {
    let mut reglas = FilterSet::new(false);
    let mut mas_antigua: Option<SystemTime> = None;
    for lista in listas {
        let ruta = ruta(carpeta, lista);
        let Ok(texto) = fs::read_to_string(&ruta) else {
            continue;
        };
        let opciones = ParseOptions { rule_types: RuleTypes::NetworkOnly, ..Default::default() };
        reglas.add_filter_list(texto, opciones);
        if let Some(fecha) = fecha(&ruta) {
            mas_antigua = Some(mas_antigua.map_or(fecha, |otra| otra.min(fecha)));
        }
    }
    let motor = mas_antigua.map(|_| Arc::new(Engine::new_with_filter_set(reglas)));
    let mut cargado = cerrojo(cargado);
    cargado.motor = motor;
    cargado.fecha = mas_antigua;
}

fn bajar(direccion: &str) -> io::Result<String> {
    let agente: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .into();
    let mut respuesta = agente.get(direccion).call().map_err(io::Error::other)?;
    respuesta
        .body_mut()
        .with_config()
        .limit(LIMITE)
        .read_to_string()
        .map_err(io::Error::other)
}

/// Una página de error no puede sustituir a la que funciona.
fn guardar(ruta: &Path, texto: &str) -> io::Result<()> {
    if !texto.starts_with("[Adblock") {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "no es una lista de filtros"));
    }
    if let Some(carpeta) = ruta.parent() {
        fs::create_dir_all(carpeta)?;
    }
    let temporal = ruta.with_extension("tmp");
    fs::write(&temporal, texto)?;
    fs::rename(&temporal, ruta)
}

/// Para cuando no hay listas.
const DOMINIOS: &[&str] = &[
    "2mdn.net",
    "adform.net",
    "adnxs.com",
    "adroll.com",
    "adsafeprotected.com",
    "adservice.google.com",
    "adsrvr.org",
    "advertising.com",
    "amazon-adsystem.com",
    "amplitude.com",
    "appsflyer.com",
    "bluekai.com",
    "bounceexchange.com",
    "casalemedia.com",
    "chartbeat.com",
    "clarity.ms",
    "criteo.com",
    "criteo.net",
    "crwdcntrl.net",
    "demdex.net",
    "doubleclick.net",
    "exelator.com",
    "fullstory.com",
    "google-analytics.com",
    "googleadservices.com",
    "googlesyndication.com",
    "googletagmanager.com",
    "googletagservices.com",
    "hotjar.com",
    "id5-sync.com",
    "liadm.com",
    "mathtag.com",
    "media.net",
    "mixpanel.com",
    "moatads.com",
    "mouseflow.com",
    "newrelic.com",
    "nr-data.net",
    "openx.net",
    "outbrain.com",
    "pubmatic.com",
    "quantserve.com",
    "rubiconproject.com",
    "scorecardresearch.com",
    "segment.io",
    "serving-sys.com",
    "sharethrough.com",
    "smartadserver.com",
    "taboola.com",
    "teads.tv",
    "tiktokv.com",
    "analytics.tiktok.com",
    "connect.facebook.net",
    "bat.bing.com",
    "mc.yandex.ru",
];

fn dominio_conocido(host: &str) -> bool {
    DOMINIOS.iter().any(|dominio| {
        host == *dominio
            || host
                .strip_suffix(dominio)
                .is_some_and(|resto| resto.ends_with('.'))
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn bloqueador(nombre: &str, listas: &[(&str, &str)], apagadas: &[&str]) -> Bloqueador {
        let carpeta = std::env::temp_dir().join(format!("rustnav-prueba-filtros-{nombre}"));
        let _ = fs::remove_dir_all(&carpeta);
        for (id, texto) in listas {
            guardar(&carpeta.join(id).with_extension("txt"), texto).unwrap();
        }
        let bloqueador = Bloqueador::nuevo(carpeta, false, Arc::new(|| {}));
        let apagadas: Vec<String> = apagadas.iter().map(ToString::to_string).collect();
        bloqueador.poner_al_dia(&apagadas, false);
        while bloqueador.trabajando() {
            thread::sleep(Duration::from_millis(1));
        }
        bloqueador
    }

    #[test]
    fn sin_listas_bloquea_los_dominios_conocidos() {
        let b = bloqueador("sin", &[], &[]);
        let bloquea = |host: &str| {
            b.bloquea(&format!("https://{host}/a.js"), host, "https://example.com/", "script", "GET")
        };
        assert!(bloquea("doubleclick.net"));
        assert!(bloquea("stats.g.doubleclick.net"));
        assert!(!bloquea("nodoubleclick.net"));
        assert!(!bloquea("example.com"));
        assert_eq!(b.estado(), (None, false));
    }

    #[test]
    fn aplica_las_reglas_y_sus_excepciones() {
        let lista = "[Adblock Plus 2.0]\n! Title: prueba\n||anuncios.test^$third-party\n\
                     /contador.js$script\n@@||bueno.test/contador.js\n||marcos.test^$subdocument\n\
                     example.com##.anuncio\n";
        let b = bloqueador("reglas", &[("easylist", lista)], &[]);
        let bloquea = |url: &str, origen: &str, tipo: &str| {
            let host = url.split('/').nth(2).unwrap();
            b.bloquea(url, host, origen, tipo, "GET")
        };
        let pagina = "https://www.example.co.uk/noticia";
        assert!(bloquea("https://cdn.anuncios.test/a.png", pagina, "image"));
        // Es su propio sitio, aunque el nombre no sea el mismo.
        assert!(!bloquea("https://cdn.anuncios.test/a.png", "https://www.anuncios.test/", "image"));
        assert!(bloquea("https://otro.test/contador.js", pagina, "script"));
        assert!(!bloquea("https://otro.test/contador.js", pagina, "image"));
        assert!(!bloquea("https://bueno.test/contador.js", pagina, "script"));
        assert!(bloquea("https://marcos.test/", pagina, "iframe"));
        assert!(!bloquea("https://marcos.test/", pagina, "style"));
        // Con listas, la corta ya no cuenta: no sabe de excepciones.
        assert!(!bloquea("https://doubleclick.net/a.js", pagina, "script"));
        assert!(!bloquea("data:image/png;base64,AAAA///contador.js", pagina, "script"));
        assert!(b.estado().0.is_some());
    }

    #[test]
    fn una_lista_apagada_no_cuenta() {
        let lista = "[Adblock Plus 2.0]\n/contador.js\n";
        let b = bloqueador("apagada", &[("easyprivacy", lista)], &["easyprivacy"]);
        assert!(!b.bloquea("https://a.test/contador.js", "a.test", "https://b.test/", "script", "GET"));
        b.poner_al_dia(&[], false);
        while b.trabajando() {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(b.bloquea("https://a.test/contador.js", "a.test", "https://b.test/", "script", "GET"));
    }

    #[test]
    fn una_pagina_de_error_no_sustituye_a_la_lista() {
        let ruta = std::env::temp_dir().join("rustnav-prueba-filtros-error").join("easylist.txt");
        let _ = fs::remove_file(&ruta);
        assert!(caducada(&ruta));
        guardar(&ruta, "[Adblock Plus 2.0]\n").unwrap();
        assert!(!caducada(&ruta));
        assert!(guardar(&ruta, "<!doctype html><title>404</title>").is_err());
        assert_eq!(fs::read_to_string(&ruta).unwrap(), "[Adblock Plus 2.0]\n");
    }

    /// `cargo test … -- --ignored --nocapture mide` con las listas de verdad en RUSTNAV_FILTROS.
    #[test]
    #[ignore = "necesita las listas de verdad"]
    fn mide_las_listas_de_verdad() {
        let carpeta = PathBuf::from(std::env::var_os("RUSTNAV_FILTROS").expect("RUSTNAV_FILTROS"));
        let b = Bloqueador::nuevo(carpeta.clone(), false, Arc::new(|| {}));
        let inicio = Instant::now();
        cargar(&carpeta, &LISTAS.iter().collect::<Vec<_>>(), &b.cargado);
        println!("cargar: {:?}", inicio.elapsed());
        let ocupa = cerrojo(&b.cargado).motor.as_ref().unwrap().serialize().len();
        println!("ocupa: {} KB", ocupa / 1024);
        let inicio = Instant::now();
        let mut bloqueadas = 0;
        for i in 0..10_000 {
            let host = format!("cdn{}.example.com", i % 50);
            let url = format!("https://{host}/assets/js/{i}/main.min.js?v={i}");
            let bloquea = b.bloquea(&url, &host, "https://www.example.org/", "script", "GET");
            bloqueadas += u32::from(bloquea);
        }
        println!("por petición: {:?} ({bloqueadas} bloqueadas)", inicio.elapsed() / 10_000);
    }
}
