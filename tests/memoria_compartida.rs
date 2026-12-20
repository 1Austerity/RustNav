//! Memoria compartida de WebAssembly en las funciones del navegador.
//!
//! Los juegos con hilos guardan todo en un `WebAssembly.Memory` compartido y pasan trozos suyos a
//! WebGL, `TextDecoder` y demás. Donde la norma lo permite (`[AllowShared]`) tiene que funcionar, y
//! donde no, lanzar un `TypeError`; en ningún caso puede caerse la página.
//!
//! `cargo test --release --features pruebas --test memoria_compartida`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("memoria_compartida.js");

#[test]
fn funciona_o_da_un_error_normal() {
    casos::probar("compartida", CASOS, |ruta, _, visitas| casos::pagina(CASOS, ruta, visitas));
}
