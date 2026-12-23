//! Los scripts del navegador, como `compat.js`, se ejecutan también dentro de los marcos. En los del
//! mismo origen no pasaba: su página usa la ventana que se crea vacía al añadir el marco.
//!
//! `cargo test --release --features pruebas --test marcos`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("marcos.js");

fn responder(ruta: &str, _: u16, visitas: usize) -> (&'static str, String) {
    if ruta.starts_with("/marco") {
        let pagina = "<!doctype html><script>parent.postMessage(self.marca, '*')</script>";
        return ("text/html", pagina.into());
    }
    casos::pagina(CASOS, ruta, visitas)
}

#[test]
fn llevan_los_scripts_del_navegador() {
    let inicio = std::env::temp_dir().join(format!("rustnav-marcos-{}.js", std::process::id()));
    std::fs::write(&inicio, "self.marca = 'puesta';").unwrap();
    casos::probar_a_la_vista(
        "marcos",
        CASOS,
        responder,
        &[("RUSTNAV_INICIO", inicio.to_str().unwrap())],
    );
    let _ = std::fs::remove_file(inicio);
}
