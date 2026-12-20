//! Captura del ratón (Pointer Lock): la usan los juegos en los que se mira moviendo el
//! ratón, que lo necesitan oculto y sin bordes donde chocar.
//!
//! Servo no la tiene ni ofrece cómo pedírsela a la ventana. El motor y la ventana están en
//! el mismo programa, así que se entienden a través de este estado: la página pide la
//! captura, la ventana sujeta el puntero y va sumando lo que se mueve.
//!
//! La ventana manda: suelta el puntero con Esc, al cambiar de pestaña o al perder el foco.

use std::sync::{Mutex, MutexGuard, PoisonError};

struct Estado {
    /// Aumenta con cada captura, para que nadie confunda la suya con otra posterior.
    turno: u64,
    activa: bool,
    /// El usuario la ha quitado con Esc: hace falta un gesto nuevo para repetir.
    expulsada: bool,
    movido: (f64, f64),
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado {
    turno: 0,
    activa: false,
    expulsada: false,
    movido: (0., 0.),
});

fn estado() -> MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(PoisonError::into_inner)
}

// ----- Desde la página -----

/// Pide la captura. `gesto`: el usuario acaba de pulsar algo en la página.
pub fn pedir(gesto: bool) -> Option<u64> {
    let mut estado = estado();
    if estado.expulsada && !gesto {
        return None;
    }
    estado.turno += 1;
    estado.activa = true;
    estado.expulsada = false;
    estado.movido = (0., 0.);
    Some(estado.turno)
}

pub fn vigente(turno: u64) -> bool {
    let estado = estado();
    estado.activa && estado.turno == turno
}

pub fn soltar(turno: u64) {
    let mut estado = estado();
    if estado.turno == turno {
        estado.activa = false;
    }
}

/// Píxeles enteros movidos desde la última vez; la fracción queda para la siguiente.
pub fn recoger() -> (i32, i32) {
    let mut estado = estado();
    let enteros = (estado.movido.0.trunc(), estado.movido.1.trunc());
    estado.movido.0 -= enteros.0;
    estado.movido.1 -= enteros.1;
    (enteros.0 as i32, enteros.1 as i32)
}

// ----- Desde la ventana -----

pub fn activa() -> bool {
    estado().activa
}

pub fn mover(x: f64, y: f64) {
    let mut estado = estado();
    estado.movido.0 += x;
    estado.movido.1 += y;
}

/// `usuario`: lo ha pedido con Esc.
pub fn quitar(usuario: bool) {
    let mut estado = estado();
    estado.activa = false;
    estado.expulsada |= usuario;
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_captura() {
        let primera = pedir(true).unwrap();
        assert!(vigente(primera) && activa());
        mover(1.5, -2.25);
        assert_eq!(recoger(), (1, -2));
        mover(0.5, -0.75);
        assert_eq!(recoger(), (1, -1));
        let segunda = pedir(false).unwrap();
        assert!(!vigente(primera));
        soltar(primera);
        assert!(vigente(segunda));
        quitar(true);
        assert!(!activa() && pedir(false).is_none() && pedir(true).is_some());
    }
}
