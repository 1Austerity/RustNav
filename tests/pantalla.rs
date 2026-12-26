//! La pantalla no se apaga mientras se ve un vídeo ni con `navigator.wakeLock`, y vuelve a poder
//! apagarse en cuanto deja de hacer falta. Se le pregunta a Windows, así que ningún otro programa
//! puede estar reproduciendo un vídeo mientras dura la prueba.
//!
//! `cargo test --release --features pruebas --test pantalla`

#![cfg(windows)]

mod comun;

use comun::casos;

const CASOS: &str = include_str!("pantalla.js");
/// Dos segundos de color liso con un pitido.
const CLIP: &[u8] = include_bytes!("pantalla.mp4");

/// Algún programa pide que la pantalla siga encendida.
fn encendida() -> bool {
    #[link(name = "powrprof")]
    unsafe extern "system" {
        fn CallNtPowerInformation(
            nivel: i32,
            entrada: *const u8,
            largo_entrada: u32,
            salida: *mut u32,
            largo_salida: u32,
        ) -> i32;
    }
    const ESTADO_PEDIDO: i32 = 16;
    const PANTALLA: u32 = 2;
    let mut estado = 0;
    // SAFETY: la salida es un u32 nuestro y se dice su tamaño.
    let error = unsafe { CallNtPowerInformation(ESTADO_PEDIDO, std::ptr::null(), 0, &mut estado, 4) };
    assert_eq!(error, 0);
    estado & PANTALLA != 0
}

fn responder(ruta: &str, _: u16, visitas: usize) -> (&'static str, String) {
    match ruta {
        "/pantalla" => ("text/plain", encendida().to_string()),
        "/clip" => ("text/plain", CLIP.iter().map(|byte| format!("{byte:02x}")).collect()),
        "/suena" => ("text/plain", comun::hay_sonido().to_string()),
        "/marco" => ("text/html", "<!doctype html><p>marco".into()),
        "/otra" => (
            "text/html",
            "<!doctype html><script>setTimeout(() => close(), 2500)</script>".into(),
        ),
        _ => casos::pagina(CASOS, ruta, visitas),
    }
}

#[test]
fn encendida_solo_cuando_hace_falta() {
    assert!(!encendida(), "otro programa mantiene la pantalla encendida");
    casos::probar_a_la_vista("pantalla", CASOS, responder, &[("RUSTNAV_PULSA", "1")]);
    assert!(!encendida());
}
