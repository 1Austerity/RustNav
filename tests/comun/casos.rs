//! Casos escritos en JavaScript, cada uno en su pestaña para que uno que tumbe su página no tape a
//! los demás. Si una página se pide por segunda vez es que se ha caído y el navegador la ha
//! recuperado.

use std::thread;
use std::time::{Duration, Instant};

use super::{Navegador, Responder};

const COMUN: &str = include_str!("casos.js");

/// Para los casos que no contestan nada, ni siquiera que se han caído.
const ESPERA: Duration = Duration::from_secs(60);

pub fn pagina(casos: &str, ruta: &str, visitas: usize) -> (&'static str, String) {
    if ruta == "/todos" {
        let accion = match visitas {
            1 => "(async () => { for (const n of Object.keys(casos).keys()) await ejecutar(n); })()",
            _ => "fetch('/cae/')",
        };
        return documento(casos, accion);
    }
    let Some(caso) = ruta.strip_prefix("/caso/") else {
        return ("text/plain", String::new());
    };
    let accion = match visitas {
        1 => format!("ejecutar({caso});"),
        _ => format!("fetch(ruta('/cae/', {caso}))"),
    };
    documento(casos, &accion)
}

fn documento(casos: &str, accion: &str) -> (&'static str, String) {
    (
        "text/html",
        format!("<!doctype html><meta charset=utf-8><body><script>{COMUN}\n{casos}\n{accion}</script>"),
    )
}

fn contar(casos: &str) -> usize {
    casos
        .lines()
        .filter(|linea| linea.starts_with("  \"") || linea.starts_with("  async \""))
        .count()
}

pub fn probar(nombre: &str, casos: &str, responder: Responder) {
    let total = contar(casos);
    let rutas: Vec<String> = (0..total).map(|caso| format!("/caso/{caso}")).collect();
    let rutas: Vec<&str> = rutas.iter().map(String::as_str).collect();
    esperar(Navegador::abrir(nombre, &rutas, responder), total);
}

/// Todos los casos seguidos en la pestaña que se ve: las de detrás no se pintan ni se pulsan.
pub fn probar_a_la_vista(nombre: &str, casos: &str, responder: Responder, entorno: &[(&str, &str)]) {
    esperar(Navegador::abrir_con(nombre, &["/todos"], responder, entorno), contar(casos));
}

fn esperar(mut navegador: Navegador, total: usize) {
    let inicio = Instant::now();
    let (bien, mal) = loop {
        navegador.comprobar_abierto();
        let pedidas = navegador.servidor.resumen();
        let (bien, mal): (Vec<_>, Vec<_>) = pedidas
            .into_iter()
            .filter(|r| ["/bien/", "/mal/", "/cae/"].iter().any(|p| r.starts_with(p)))
            .partition(|r| r.starts_with("/bien/"));
        if bien.len() + mal.len() >= total || inicio.elapsed() > ESPERA {
            break (bien, mal);
        }
        thread::sleep(Duration::from_millis(50));
    };
    assert!(
        bien.len() == total && mal.is_empty(),
        "{} bien de {total}: {bien:#?}\n{} mal: {mal:#?}",
        bien.len(),
        mal.len()
    );
    navegador.cerrar();
}
