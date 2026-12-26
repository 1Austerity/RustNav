//! Captura del ratón (Pointer Lock): la usan los juegos en los que se mira moviendo el
//! ratón, que lo necesitan oculto y sin bordes donde chocar.
//!
//! La ventana manda: suelta el puntero con Esc, al cambiar de pestaña o al perder el foco. Las
//! páginas lo piden y lo devuelven con mensajes, porque pueden estar en otro proceso.

use servo::{PointerLockId, WebViewId};

pub struct Captura<Vista = WebViewId> {
    /// Aumenta con cada captura, para que nadie confunda la suya con otra posterior.
    turno: u64,
    duena: Option<(Vista, PointerLockId)>,
    /// El usuario la ha quitado con Esc: hace falta un gesto nuevo para repetir.
    expulsada: bool,
    /// Lo que se ha movido y no llega a un píxel de la página.
    resto: (f64, f64),
}

impl<Vista> Default for Captura<Vista> {
    fn default() -> Self {
        Self {
            turno: 0,
            duena: None,
            expulsada: false,
            resto: (0., 0.),
        }
    }
}

impl<Vista: Copy + PartialEq> Captura<Vista> {
    /// Una página pide la captura. `gesto`: el usuario acaba de pulsar algo en ella.
    pub fn pedir(&mut self, vista: Vista, gesto: bool) -> Option<PointerLockId> {
        if self.expulsada && !gesto {
            return None;
        }
        self.turno += 1;
        self.expulsada = false;
        self.resto = (0., 0.);
        let turno = PointerLockId(self.turno);
        self.duena = Some((vista, turno));
        Some(turno)
    }

    pub fn duena(&self) -> Option<(Vista, PointerLockId)> {
        self.duena
    }

    /// La página ya no la necesita.
    pub fn soltar(&mut self, vista: Vista, turno: PointerLockId) {
        self.duena.take_if(|duena| *duena == (vista, turno));
    }

    /// Esta página ya no está: se ha ido a otra o ha fallado.
    pub fn olvidar(&mut self, vista: Vista) {
        self.duena.take_if(|(duena, _)| *duena == vista);
    }

    /// Se la quita la ventana. Devuelve a quién hay que avisar. `usuario`: lo ha pedido con Esc.
    pub fn quitar(&mut self, usuario: bool) -> Option<(Vista, PointerLockId)> {
        self.expulsada |= usuario;
        self.duena.take()
    }

    /// Píxeles enteros movidos; la fracción queda para la siguiente vez.
    pub fn mover(&mut self, x: f64, y: f64) -> (i32, i32) {
        let total = (self.resto.0 + x, self.resto.1 + y);
        let enteros = (total.0.trunc(), total.1.trunc());
        self.resto = (total.0 - enteros.0, total.1 - enteros.1);
        (enteros.0 as i32, enteros.1 as i32)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_captura() {
        let mut captura = Captura::default();
        let primera = captura.pedir('a', true).unwrap();
        assert_eq!(captura.duena(), Some(('a', primera)));
        assert_eq!(captura.mover(1.5, -2.25), (1, -2));
        assert_eq!(captura.mover(0.5, -0.75), (1, -1));
        let segunda = captura.pedir('b', false).unwrap();
        captura.soltar('a', primera);
        captura.soltar('a', segunda);
        captura.olvidar('a');
        assert_eq!(captura.duena(), Some(('b', segunda)));
        assert_eq!(captura.quitar(true), Some(('b', segunda)));
        assert_eq!(captura.duena(), None);
        assert!(captura.pedir('b', false).is_none());
        assert!(captura.pedir('b', true).is_some() && captura.pedir('b', false).is_some());
    }
}
