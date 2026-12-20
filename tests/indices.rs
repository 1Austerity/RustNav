//! Índices únicos de IndexedDB creados sobre datos que ya estaban guardados.
//!
//! `cargo test --release --features pruebas --test indices`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("indices.js");

#[test]
fn los_unicos_se_comprueban_al_crearlos() {
    casos::probar("indices", CASOS, |ruta, _, visitas| casos::pagina(CASOS, ruta, visitas));
}
