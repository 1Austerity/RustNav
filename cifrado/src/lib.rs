//! Excepciones a la norma de navegar siempre cifrado (https).
//!
//! Hay webs que solo existen sin cifrar, entre ellas bastantes juegos. El motor sigue
//! intentando la versión cifrada y apunta aquí en qué vista lo ha hecho; si falla, la
//! ventana ofrece continuar sin cifrar. Solo el usuario concede la excepción, con un clic
//! en la interfaz, y dura hasta cerrar el navegador.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Default)]
struct Estado {
    /// Sitios que el usuario ha aceptado abrir sin cifrar.
    permitidos: BTreeSet<String>,
    /// Marcos dentro de una página permitida: pueden cargar sin cifrar lo suyo, pero visitar
    /// uno directamente sigue exigiendo cifrado.
    marcos: BTreeSet<String>,
    /// Dirección original de la página que cada vista está intentando abrir cifrada.
    intentos: BTreeMap<String, String>,
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado {
    permitidos: BTreeSet::new(),
    marcos: BTreeSet::new(),
    intentos: BTreeMap::new(),
});

fn estado() -> MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(PoisonError::into_inner)
}

/// El usuario acepta abrir este sitio sin cifrar.
pub fn permitir(sitio: &str) {
    estado().permitidos.insert(sitio.to_owned());
}

/// ¿Puede cargarse `sitio` sin cifrar? `pagina` es el sitio sin cifrar que lo pide, si lo hay.
pub fn permitido(sitio: &str, pagina: Option<&str>, es_marco: bool) -> bool {
    let mut estado = estado();
    if estado.permitidos.contains(sitio) {
        return true;
    }
    let desde_permitida = pagina
        .is_some_and(|p| estado.permitidos.contains(p) || estado.marcos.contains(p));
    if desde_permitida && es_marco {
        estado.marcos.insert(sitio.to_owned());
    }
    desde_permitida
}

/// La vista va a pedir una página: `original` es su dirección sin cifrar si se ha cambiado.
pub fn anotar(vista: String, original: Option<String>) {
    match original {
        Some(url) => estado().intentos.insert(vista, url),
        None => estado().intentos.remove(&vista),
    };
}

/// Dirección sin cifrar de la página que la vista no ha podido abrir cifrada.
pub fn original(vista: &str) -> Option<String> {
    estado().intentos.get(vista).cloned()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_excepcion_es_de_un_sitio_y_de_lo_que_carga() {
        assert!(!permitido("juego.example", None, false));
        permitir("juego.example");
        assert!(permitido("juego.example", None, false));
        assert!(permitido("203.0.113.7", Some("juego.example"), false));
        assert!(!permitido("otra.example", None, false));
        assert!(!permitido("otra.example", Some("ajena.example"), false));
    }

    #[test]
    fn un_marco_permitido_no_abre_su_sitio_entero() {
        permitir("portal.example");
        assert!(permitido("marco.example", Some("portal.example"), true));
        assert!(permitido("datos.example", Some("marco.example"), false));
        assert!(!permitido("marco.example", None, false));
    }

    #[test]
    fn solo_vale_el_ultimo_intento() {
        anotar("v".into(), Some("http://a.example/".into()));
        assert_eq!(original("v").as_deref(), Some("http://a.example/"));
        anotar("v".into(), None);
        assert_eq!(original("v"), None);
    }
}
