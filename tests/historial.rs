//! Lo que ve una página de su historial: `popstate`, `history.state` y dónde estaba al volver.
//!
//! `cargo test --release --features pruebas --test historial`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("historial.js");

#[test]
fn el_historial_de_una_pagina_vuelve_a_donde_estaba() {
    let responder = |ruta: &str, _: u16, visitas: usize| casos::pagina(CASOS, ruta, visitas);
    casos::probar_a_la_vista("historial", CASOS, responder, &[]);
}
