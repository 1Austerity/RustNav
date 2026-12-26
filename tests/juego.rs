//! Un juego dentro de un portal de otro sitio ocupa la pantalla completa, y con él su marco, y
//! captura el ratón: recibe lo que se mueve hasta que lo suelta o el usuario pulsa Esc.
//!
//! Pasa la ventana delante y mueve el puntero de verdad durante unos segundos.
//!
//! `cargo test --release --features pruebas --test juego`

#![cfg(windows)]

mod comun;

use std::thread;
use std::time::Duration;

use comun::Navegador;
use comun::ventana::{ESCAPE, Raton, clic, esperar_calma, punto, tecla, ventana};

const PORTAL: &str = r#"<!doctype html><title>Portal</title>
<style>body { margin: 0 } iframe { border: 0; width: 100vw; height: 100vh }</style>
<iframe allow="fullscreen" src="http://localhost:PUERTO/juego"></iframe>
<script>
const marco = document.querySelector("iframe");
document.addEventListener("fullscreenchange", () =>
  fetch(document.fullscreenElement === marco ? "/portal/entra" : "/portal/sale"));
addEventListener("keydown", (e) => fetch("/portal/tecla-" + e.key));
</script>"#;

/// Cada clic hace lo siguiente de la lista.
const JUEGO: &str = r#"<!doctype html><title>Juego</title>
<style>body { margin: 0; height: 100vh }</style>
<script>
const cuenta = (que) => fetch("/juego/" + que);
const suelto = { x: 0, y: 0 };
let movido, quieto;
const pasos = [
  () => document.body.requestFullscreen().catch((e) => cuenta(e.name)),
  () => document.exitFullscreen(),
  () => document.body.requestPointerLock().then(() => cuenta("promesa")),
  () => document.exitPointerLock(),
  () => document.body.requestPointerLock(),
];
addEventListener("click", () => pasos.shift()?.());
document.addEventListener("fullscreenchange", () =>
  cuenta(document.fullscreenElement === document.body ? "entra" : "sale"));
document.addEventListener("pointerlockchange", () => {
  movido = { x: 0, y: 0 };
  quieto = undefined;
  cuenta(document.pointerLockElement === document.body ? "captura" : "suelta");
});
document.addEventListener("pointerlockerror", () => cuenta("error"));
addEventListener("mousemove", (e) => {
  if (!document.pointerLockElement) return;
  quieto ??= [e.clientX, e.clientY];
  if (quieto[0] !== e.clientX || quieto[1] !== e.clientY) cuenta("se-desplaza");
  movido.x += e.movementX;
  movido.y += e.movementY;
  // Entre todos los empujones hay 100 píxeles de la pantalla a la derecha y 60 hacia arriba.
  if (movido.x >= 100 / devicePixelRatio - 1 && movido.y <= 1 - 60 / devicePixelRatio) {
    movido = { x: 0, y: 0 };
    cuenta("movido");
  }
});
onload = () => cuenta("listo");
</script>"#;

fn responder(ruta: &str, puerto: u16, _: usize) -> (&'static str, String) {
    match ruta {
        "/portal" => ("text/html", PORTAL.replace("PUERTO", &puerto.to_string())),
        "/juego" => ("text/html", JUEGO.to_owned()),
        _ => ("text/plain", String::new()),
    }
}

#[test]
fn un_juego_de_otro_sitio_usa_la_pantalla_y_el_raton() {
    let mut navegador = Navegador::abrir("juego", &["/portal"], responder);
    navegador.esperar("/juego/listo", 1);
    let hoja = ventana(navegador.id());
    esperar_calma(hoja);
    let centro = punto(hoja, 400.0, 400.0);
    let raton = Raton::sobre(hoja, centro);

    clic(hoja, centro);
    navegador.esperar("/juego/entra", 1);
    navegador.esperar("/portal/entra", 1);
    esperar_calma(hoja);
    clic(hoja, centro);
    navegador.esperar("/juego/sale", 1);
    navegador.esperar("/portal/sale", 1);
    esperar_calma(hoja);

    // La página lo captura y lo suelta.
    clic(hoja, centro);
    navegador.esperar("/juego/captura", 1);
    navegador.esperar("/juego/promesa", 1);
    thread::sleep(Duration::from_millis(200));
    for _ in 0..20 {
        raton.empujar(5, -3);
    }
    navegador.esperar("/juego/movido", 1);
    clic(hoja, centro);
    navegador.esperar("/juego/suelta", 1);

    // Lo captura otra vez y se lo quita el usuario: Esc no llega a la página.
    clic(hoja, centro);
    navegador.esperar("/juego/captura", 2);
    thread::sleep(Duration::from_millis(200));
    tecla(hoja, ESCAPE);
    navegador.esperar("/juego/suelta", 2);

    let visto = navegador.servidor.resumen();
    for mal in ["/juego/se-desplaza", "/juego/error", "/portal/tecla-Escape"] {
        assert!(!visto.contains(&mal.to_owned()), "{mal}: {visto:?}");
    }
    navegador.cerrar();
}
