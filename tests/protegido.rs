//! Contenido protegido con PlayReady: la API de las páginas (Encrypted Media Extensions) y un sonido
//! cifrado de verdad, con licencias del servidor público de pruebas de Microsoft.
//!
//! `cargo test --release --features pruebas --test protegido`

#![cfg(windows)]

mod comun;

use std::net::ToSocketAddrs;
use std::sync::LazyLock;

use comun::casos;

const COMUN: &str = include_str!("protegido_comun.js");
const NORMA: &str = include_str!("protegido.js");
/// Con la pantalla apagada o sin conectar, Windows no enseña vídeo protegido (`0xC0262500`).
static LICENCIA: LazyLock<String> = LazyLock::new(|| {
    let casos = include_str!("protegido_licencia.js");
    if hay_pantalla() {
        return casos.to_owned();
    }
    println!("sin pantalla: el vídeo no se ha comprobado");
    let sin_video = casos.lines().filter(|linea| !linea.starts_with("  \"un vídeo "));
    sin_video.collect::<Vec<_>>().join("\n")
});
/// Los fabrica `pruebas/protege.js` a partir de `pantalla.mp4`.
const VIDEO: &[u8] = include_bytes!("protegido_video.mp4");
const SONIDO: &[u8] = include_bytes!("protegido_audio.mp4");

fn hay_pantalla() -> bool {
    /// `DISPLAY_DEVICEW`.
    #[repr(C)]
    struct Aparato {
        largo: u32,
        nombre: [u16; 32],
        descripcion: [u16; 128],
        estado: u32,
        identificador: [u16; 128],
        clave: [u16; 128],
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayDevicesW(de: *const u16, numero: u32, aparato: *mut Aparato, opciones: u32) -> i32;
    }
    let aparato = |de: *const u16, numero| {
        let mut aparato = Aparato {
            largo: size_of::<Aparato>() as u32,
            nombre: [0; 32],
            descripcion: [0; 128],
            estado: 0,
            identificador: [0; 128],
            clave: [0; 128],
        };
        // SAFETY: `de` es nulo o un nombre que ha dado Windows, y la salida dice su tamaño.
        (unsafe { EnumDisplayDevicesW(de, numero, &mut aparato, 0) } != 0).then_some(aparato)
    };
    // De cada salida de la tarjeta, si tiene un monitor.
    (0..)
        .map_while(|numero| aparato(std::ptr::null(), numero))
        .any(|salida| aparato(salida.nombre.as_ptr(), 0).is_some())
}

fn responder(ruta: &str, visitas: usize, casos: &str) -> (&'static str, String) {
    let archivo = match ruta {
        "/sonido" => Some(SONIDO),
        "/video" => Some(VIDEO),
        _ => None,
    };
    if let Some(archivo) = archivo {
        return ("text/plain", archivo.iter().map(|byte| format!("{byte:02x}")).collect());
    }
    casos::pagina(&format!("{COMUN}{casos}"), ruta, visitas)
}

#[test]
fn la_api_sigue_la_norma() {
    casos::probar("protegido", NORMA, |ruta, _, visitas| responder(ruta, visitas, NORMA));
}

#[test]
fn se_reproduce_con_su_licencia() {
    if ("test.playready.microsoft.com", 443).to_socket_addrs().is_err() {
        println!("sin conexión: no se ha comprobado");
        return;
    }
    casos::probar("licencia", &LICENCIA, |ruta, _, visitas| responder(ruta, visitas, &LICENCIA));
}
