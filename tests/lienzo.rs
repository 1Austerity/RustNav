//! El lienzo 2D: filtros, patrones, degradados, trazos, lectura de píxeles y texto en cualquier
//! dirección.
//!
//! `cargo test --release --features pruebas --test lienzo`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("lienzo.js");

#[test]
fn pinta_segun_la_norma() {
    let responder = |ruta: &str, _: u16, visitas: usize| casos::pagina(CASOS, ruta, visitas);
    casos::probar_a_la_vista("lienzo", CASOS, responder, &[]);
}
