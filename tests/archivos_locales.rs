//! Una página de internet no puede cargar nada del equipo (`file:`), ni siquiera por una ruta de red,
//! que además haría que Windows se identificase ante un servidor ajeno. Las páginas que se abren
//! desde el disco sí pueden usar los archivos que tienen al lado.
//!
//! `cargo test --release --features pruebas --test archivos_locales`

mod comun;

use std::path::PathBuf;
use std::sync::Once;

use comun::{Navegador, casos};

const CASOS: &str = include_str!("archivos_locales.js");

/// Cuenta al servidor qué ha podido usar. El puerto llega detrás de la interrogación.
const PAGINA: &str = r#"<!doctype html><meta charset="utf-8"><title>local</title>
<link rel="stylesheet" href="hoja.css"><body><script>
const cuenta = (que) => { if (location.search) new Image().src = `http://127.0.0.1:${location.search.slice(1)}/${que}`; };
parent !== window && parent.postMessage("local", "*");
opener && opener.postMessage("local", "*");
if (location.search) {
  addEventListener("message", (e) => e.data === "local" && cuenta("marco"));
  addEventListener("load", () => {
    cuenta("abierta");
    if (getComputedStyle(document.body).marginTop === "77px") cuenta("hoja");
  });
  const pon = (nombre, suceso, propiedades) => {
    const nuevo = Object.assign(document.createElement(nombre), propiedades);
    nuevo.addEventListener(suceso, () => cuenta(nombre));
    document.body.append(nuevo);
  };
  pon("img", "load", { src: "imagen.svg" });
  pon("script", "load", { src: "dato.js" });
  pon("audio", "loadedmetadata", { src: "sonido.wav", muted: true });
  document.body.append(Object.assign(document.createElement("iframe"), { src: "pagina.html" }));
  document.body.append(Object.assign(document.createElement("a"), { id: "otra", href: "enlazada.html" + location.search }));
  setTimeout(() => document.getElementById("otra").click(), 4000);
}
</script>"#;

/// Un segundo de silencio.
fn sonido() -> Vec<u8> {
    let muestras = 8_000_u32;
    let mut datos = b"RIFF".to_vec();
    datos.extend((36 + muestras).to_le_bytes());
    datos.extend(b"WAVEfmt ");
    datos.extend(16_u32.to_le_bytes());
    datos.extend([1, 0, 1, 0]);
    datos.extend(8_000_u32.to_le_bytes());
    datos.extend(8_000_u32.to_le_bytes());
    datos.extend([1, 0, 8, 0]);
    datos.extend(b"data");
    datos.extend(muestras.to_le_bytes());
    datos.resize(44 + muestras as usize, 128);
    datos
}

/// La carpeta de los archivos de prueba, como dirección terminada en barra.
fn carpeta() -> String {
    static LISTA: Once = Once::new();
    let carpeta = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("archivos-locales");
    LISTA.call_once(|| {
        std::fs::create_dir_all(&carpeta).unwrap();
        let archivos: [(&str, &[u8]); 7] = [
            ("imagen.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>"#),
            ("dato.js", b"window.datoLocal = 1;"),
            ("modulo.js", b"export default 1;"),
            ("hoja.css", b"body { margin-top: 77px !important; }"),
            ("sonido.wav", &sonido()),
            ("pagina.html", PAGINA.as_bytes()),
            (
                "enlazada.html",
                b"<!doctype html><script>new Image().src = `http://127.0.0.1:${location.search.slice(1)}/enlace`</script>",
            ),
        ];
        for (nombre, contenido) in archivos {
            std::fs::write(carpeta.join(nombre), contenido).unwrap();
        }
    });
    format!("file:///{}/", carpeta.to_str().unwrap().replace('\\', "/").replace(' ', "%20"))
}

fn responder(ruta: &str, _: u16, visitas: usize) -> (&'static str, String) {
    let codigo = format!("const LOCAL = {:?};\n{CASOS}", carpeta());
    casos::pagina(&codigo, ruta, visitas)
}

#[test]
fn una_web_no_abre_archivos_del_equipo() {
    // `RUSTNAV_PULSA` hace falta para que se deje abrir la ventana.
    casos::probar_a_la_vista("archivos", CASOS, responder, &[("RUSTNAV_PULSA", "1")]);
}

#[test]
fn una_pagina_del_disco_usa_lo_que_tiene_al_lado() {
    let pagina = format!("{}pagina.html", carpeta());
    let mut navegador = Navegador::abrir("disco", &[&pagina], |_, _, _| ("text/plain", String::new()));
    for que in ["/abierta", "/hoja", "/img", "/script", "/marco", "/enlace"] {
        navegador.esperar(que, 1);
    }
    if comun::hay_sonido() {
        navegador.esperar("/audio", 1);
    }
    navegador.cerrar();
}
