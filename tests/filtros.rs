//! Las listas de filtros se aplican a cada petición de las páginas, según quién la hace y qué pide.
//!
//! `cargo test --release --features pruebas --test filtros`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("filtros.js");

const LISTA: &str = "[Adblock Plus 2.0]
! Title: prueba
/anuncio.js$script
@@/anuncio.js?permitido$script
/ajena.svg$third-party
/marco-anuncio.
/contador?$xmlhttprequest
";

fn responder(ruta: &str, _: u16, visitas: usize) -> (&'static str, String) {
    if ruta.contains(".js") {
        return ("text/javascript", "window.cargado = true;".to_owned());
    }
    if ruta.contains(".svg") {
        let imagen = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>"#;
        return ("image/svg+xml", imagen.to_owned());
    }
    if ruta == "/marco-imagen" {
        let aviso = |que: &str| format!("parent.postMessage('{que}', '*')");
        let (bien, mal) = (aviso("carga"), aviso("error"));
        let pagina = format!(r#"<img src="/ajena.svg" onload="{bien}" onerror="{mal}">"#);
        return ("text/html", pagina);
    }
    if ruta.starts_with("/marco") {
        return ("text/html", "<p>marco".to_owned());
    }
    casos::pagina(CASOS, ruta, visitas)
}

#[test]
fn las_reglas_se_aplican_a_lo_que_piden_las_paginas() {
    let carpeta = std::env::temp_dir().join(format!("rustnav-filtros-{}", std::process::id()));
    std::fs::create_dir_all(&carpeta).unwrap();
    std::fs::write(carpeta.join("easylist.txt"), LISTA).unwrap();
    let entorno = [("RUSTNAV_FILTROS", carpeta.to_str().unwrap())];
    casos::probar_a_la_vista("filtros", CASOS, responder, &entorno);
    let _ = std::fs::remove_dir_all(&carpeta);
}
