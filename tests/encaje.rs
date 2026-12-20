//! `scroll-snap`, `scroll-padding` y `scroll-margin`: lo que se desplaza acaba encajado, lo mueva la
//! página o la rueda del ratón, y sigue encajado cuando cambia de medidas.
//!
//! `cargo test --release --features pruebas --test encaje`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("encaje.js");

#[test]
fn encaja_segun_la_norma() {
    let responder = |ruta: &str, _: u16, visitas: usize| casos::pagina(CASOS, ruta, visitas);
    casos::probar_a_la_vista("encaje", CASOS, responder, &[("RUSTNAV_RUEDA", "-60")]);
}
