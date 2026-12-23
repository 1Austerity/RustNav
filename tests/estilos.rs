//! Reglas de estilo que hay que volver a mirar cuando cambia la página, `@scope`,
//! `@starting-style`, hojas importadas vistas desde JavaScript y `autofocus`.
//!
//! `cargo test --release --features pruebas --test estilos`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("estilos.js");
const IMPORTADA: &str = "#importada { color: rgb(1, 2, 3) }";

#[test]
fn los_estilos_siguen_a_la_pagina() {
    let responder = |ruta: &str, _: u16, visitas: usize| match ruta {
        "/importada.css" => ("text/css", IMPORTADA.to_owned()),
        _ => casos::pagina(CASOS, ruta, visitas),
    };
    casos::probar_a_la_vista("estilos", CASOS, responder, &[]);
}
