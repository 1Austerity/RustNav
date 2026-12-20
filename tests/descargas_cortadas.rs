//! Descargas que se cortan a medias: son un error de red, no un archivo más corto, y lo que llegó no
//! puede quedarse en la caché como si estuviera entero.
//!
//! `cargo test --release --features pruebas --test descargas_cortadas`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("descargas_cortadas.js");

fn responder(ruta: &str, _: u16, visitas: usize) -> (&'static str, String) {
    let sin_consulta = ruta.split('?').next().unwrap();
    let extension = sin_consulta.rsplit('.').next().unwrap();
    match extension {
        "txt" => ("text/plain", "x".repeat(400)),
        "js" => ("text/javascript", "window.veces = (window.veces || 0) + 1;".into()),
        "mjs" => ("text/javascript", "export const valor = 7;".into()),
        "css" => ("text/css", "#marca { width: 77px }".into()),
        "svg" => (
            "image/svg+xml",
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"></svg>"#.into(),
        ),
        "html" => ("text/html", "<!doctype html><p id=a>uno</p><p id=b>dos</p>".into()),
        "eventos" => ("text/event-stream", format!("retry: 50\ndata: {visitas}\n\n")),
        _ => casos::pagina(CASOS, ruta, visitas),
    }
}

#[test]
fn son_un_error_y_no_se_guardan() {
    casos::probar("cortadas", CASOS, responder);
}
