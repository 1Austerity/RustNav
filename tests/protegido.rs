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
/// Windows Server concede el acceso a PlayReady, pero no trae con qué crear las claves.
static NORMA: LazyLock<String> = LazyLock::new(|| {
    let casos = include_str!("protegido.js");
    if !es_servidor() {
        return casos.to_owned();
    }
    println!("Windows Server: los casos con claves no se han comprobado");
    const CON_CLAVES: [&str; 5] = [
        "claves pedidas a la vez",
        "sesión recién creada",
        "datos de inicio que no valen",
        "pide la licencia y se cierra",
        "claves de un reproductor",
    ];
    let mut dentro = false;
    let sin_claves = casos.lines().filter(|linea| {
        dentro |= CON_CLAVES.iter().any(|caso| linea.starts_with(&format!("  async \"{caso}\"")));
        let fuera = !dentro;
        dentro &= *linea != "  },";
        fuera
    });
    sin_claves.collect::<Vec<_>>().join("\n")
});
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

fn es_servidor() -> bool {
    #[link(name = "shlwapi")]
    unsafe extern "system" {
        fn IsOS(que: u32) -> i32;
    }
    const CUALQUIER_SERVIDOR: u32 = 29;
    // SAFETY: es una llamada sin punteros.
    unsafe { IsOS(CUALQUIER_SERVIDOR) != 0 }
}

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
    casos::probar("protegido", &NORMA, |ruta, _, visitas| responder(ruta, visitas, &NORMA));
}

#[test]
fn se_reproduce_con_su_licencia() {
    if es_servidor() {
        println!("Windows Server no trae PlayReady: no se ha comprobado");
        return;
    }
    if ("test.playready.microsoft.com", 443).to_socket_addrs().is_err() {
        println!("sin conexión: no se ha comprobado");
        return;
    }
    casos::probar("licencia", &LICENCIA, |ruta, _, visitas| responder(ruta, visitas, &LICENCIA));
}
