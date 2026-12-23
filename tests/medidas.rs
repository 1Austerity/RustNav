//! Lo que mide y dónde queda cada caja: proporciones, dibujos sin medidas, tablas, `sticky`…
//!
//! `cargo test --release --features pruebas --test medidas`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("medidas.js");

#[test]
fn las_cajas_miden_lo_que_dice_la_norma() {
    casos::probar("medidas", CASOS, |ruta, _, visitas| casos::pagina(CASOS, ruta, visitas));
}
