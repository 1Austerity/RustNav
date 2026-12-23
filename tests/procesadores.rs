//! `AudioWorklet`: sonido calculado por el código de la página en su propio hilo.
//!
//! `cargo test --release --features pruebas --test procesadores`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("procesadores.js");

#[test]
fn calculan_sonido_en_su_hilo() {
    let responder = |ruta: &str, _: u16, visitas: usize| casos::pagina(CASOS, ruta, visitas);
    casos::probar_a_la_vista("procesadores", CASOS, responder, &[]);
}
