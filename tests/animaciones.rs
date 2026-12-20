//! Las transiciones y animaciones CSS vistas desde la página: `getAnimations()`, `pause()`,
//! `currentTime`, `finished`… y las variables CSS animadas.
//!
//! `cargo test --release --features pruebas --test animaciones`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("animaciones.js");

#[test]
fn se_manejan_desde_la_pagina() {
    let responder = |ruta: &str, _: u16, visitas: usize| casos::pagina(CASOS, ruta, visitas);
    casos::probar_a_la_vista("animaciones", CASOS, responder, &[]);
}
