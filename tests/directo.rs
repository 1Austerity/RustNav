//! Vídeo en directo con `MediaSource`: la duración es infinita y `seekable` lo decide la página.
//!
//! `cargo test --release --features pruebas --test directo`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("directo.js");

#[test]
fn seekable_segun_la_norma() {
    casos::probar("directo", CASOS, |ruta, _, visitas| casos::pagina(CASOS, ruta, visitas));
}
