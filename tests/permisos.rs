//! Un marco de otro sitio no puede usar ni pedir lo que la página no le concede: el aviso llevaría el
//! nombre de la página que se visita. Deciden la cabecera `Permissions-Policy` y el atributo `allow`.
//!
//! `cargo test --release --features pruebas --test permisos`

mod comun;

use comun::casos;

const PUEDE: &str = include_str!("permisos_marco.js");
const CASOS: &str = include_str!("permisos.js");

/// Cuenta a su página lo que puede. Con el nombre «contiene» lleva dentro un marco del otro origen.
const MARCO: &str = r#"
const cuenta = async () => {
  const puede = await loQuePuede();
  if (name === "pide") puede.pedido = await Notification.requestPermission();
  if (name === "contiene") {
    const otro = location.hostname === "localhost" ? "127.0.0.1" : "localhost";
    const dentro = document.createElement("iframe");
    dentro.allow = "fullscreen";
    dentro.src = `http://${otro}:${location.port}/marco`;
    if (otro === "127.0.0.1") dentro.removeAttribute("allow");
    puede.dentro = await new Promise((listo) => {
      addEventListener("message", (e) => e.source === dentro.contentWindow && listo(e.data));
      document.body.append(dentro);
    });
  }
  parent.postMessage(puede, "*");
};
addEventListener("message", (e) => e.data === "otra vez" && cuenta());
cuenta();
"#;

fn responder(ruta: &str, _: u16, visitas: usize) -> (&'static str, String) {
    if ruta.starts_with("/marco") {
        let pagina = format!("<!doctype html><body><script>{PUEDE}{MARCO}</script>");
        return ("text/html", pagina);
    }
    casos::pagina(&format!("{PUEDE}{CASOS}"), ruta, visitas)
}

#[test]
fn un_marco_ajeno_no_pide_en_nombre_de_la_pagina() {
    casos::probar("permisos", CASOS, responder);
}
