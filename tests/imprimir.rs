//! Lo que sale en el papel: el reparto en hojas, los estilos para imprimir y lo que nota la página.
//!
//! En vez de una impresora, las hojas van a imágenes. El servidor cuenta a la página qué colores
//! hay de arriba abajo en cada una.
//!
//! `cargo test --release --features pruebas --test imprimir`

mod comun;

use std::path::PathBuf;
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, Instant};

use comun::casos;

const CASOS: &str = include_str!("imprimir.js");

static CARPETA: LazyLock<PathBuf> = LazyLock::new(|| {
    let carpeta = std::env::temp_dir().join(format!("rustnav-imprimir-{}", std::process::id()));
    std::fs::create_dir_all(&carpeta).unwrap();
    carpeta
});

/// Las hojas del último trabajo, cuando están todas. Después se borran.
fn hojas() -> Vec<image::RgbaImage> {
    let limite = Instant::now() + Duration::from_secs(10);
    while Instant::now() < limite {
        let mut rutas: Vec<_> = std::fs::read_dir(&*CARPETA)
            .unwrap()
            .flatten()
            .map(|entrada| entrada.path())
            .collect();
        // `hoja-3-de-12.png`
        let numeros = |ruta: &PathBuf| {
            let nombre = ruta.file_stem().unwrap().to_str().unwrap().to_owned();
            let partes: Vec<usize> = nombre.split('-').filter_map(|p| p.parse().ok()).collect();
            (partes[0], partes[1])
        };
        rutas.sort_by_key(numeros);
        if rutas.first().is_some_and(|ruta| numeros(ruta).1 == rutas.len())
            && let Ok(imagenes) = rutas
                .iter()
                .map(|ruta| Ok(image::open(ruta)?.to_rgba8()))
                .collect::<image::ImageResult<Vec<_>>>()
        {
            for ruta in rutas {
                std::fs::remove_file(ruta).unwrap();
            }
            return imagenes;
        }
        thread::sleep(Duration::from_millis(50));
    }
    Vec::new()
}

/// Los tramos de un mismo color en la columna `x`, como `[["#ff0000", 300], …]`.
fn columna(hoja: &image::RgbaImage, x: u32) -> String {
    let mut tramos: Vec<(String, u32)> = Vec::new();
    for y in 0..hoja.height() {
        let [r, g, b, _] = hoja.get_pixel(x.min(hoja.width() - 1), y).0;
        let color = format!("#{r:02x}{g:02x}{b:02x}");
        match tramos.last_mut() {
            Some((ultimo, alto)) if *ultimo == color => *alto += 1,
            _ => tramos.push((color, 1)),
        }
    }
    let tramos: Vec<_> = tramos
        .iter()
        .map(|(color, alto)| format!(r#"["{color}",{alto}]"#))
        .collect();
    format!("[{}]", tramos.join(","))
}

fn responder(ruta: &str, _: u16, visitas: usize) -> (&'static str, String) {
    if let Some(x) = ruta.strip_prefix("/hojas?x=") {
        let x = x.split('&').next().unwrap().parse().unwrap();
        let columnas: Vec<_> = hojas().iter().map(|hoja| columna(hoja, x)).collect();
        return ("application/json", format!("[{}]", columnas.join(",")));
    }
    if ruta.starts_with("/roja.svg") {
        let imagen = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200">
            <rect width="200" height="200" fill="#ff0000"/></svg>"##;
        return ("image/svg+xml", imagen.to_owned());
    }
    if ruta == "/factura" {
        let pagina = r#"<!doctype html><style>
            * { margin: 0; print-color-adjust: exact }
            div { height: 200px; background: #0000ff }
            @media screen { div { background: #888 } }
            </style><script>print()</script><div></div>"#;
        return ("text/html", pagina.to_owned());
    }
    casos::pagina(CASOS, ruta, visitas)
}

#[test]
fn las_paginas_se_imprimen_enteras() {
    let entorno = [("RUSTNAV_IMPRIME", CARPETA.to_str().unwrap())];
    casos::probar_a_la_vista("imprimir", CASOS, responder, &entorno);
    let _ = std::fs::remove_dir_all(&*CARPETA);
}
