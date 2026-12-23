//! `MediaRecorder`: grabar un lienzo y lo que suena en Web Audio.
//!
//! `cargo test --release --features pruebas --test grabacion`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("grabacion.js");
const IMAGEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="240"><rect width="320" height="240" fill="red"/></svg>"#;

#[test]
fn graban_lienzos_y_sonido() {
    let responder = |ruta: &str, _: u16, visitas: usize| match ruta {
        "/otra.svg" => ("image/svg+xml", IMAGEN.to_owned()),
        _ => casos::pagina(CASOS, ruta, visitas),
    };
    casos::probar_a_la_vista("grabacion", CASOS, responder, &[]);
}
