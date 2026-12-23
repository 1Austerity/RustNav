//! Descargas que empieza una página: las que dice el servidor, las de un enlace con `download`, las
//! de archivos hechos por la propia página y las que no deben empezar solas.
//!
//! `cargo test --release --features pruebas --test descargas`

mod comun;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use comun::{Navegador, casos};

const TIPOS: &str = concat!(include_str!("descargas_comun.js"), include_str!("descargas_tipos.js"));
const LIMITES: &str = concat!(include_str!("descargas_comun.js"), include_str!("descargas_limites.js"));

const PAGINA: &str = "<!doctype html><p>año</p><script>parent.postMessage(location.pathname, '*')</script>";

fn responder(casos: &str, ruta: &str, visitas: usize) -> (&'static str, String) {
    match ruta.split('?').next().unwrap() {
        "/a" | "/b" | "/f" | "/pagina.html" | "/pagina.zip" => ("text/html", PAGINA.into()),
        "/x" => ("text/plain", "x".into()),
        "/marco.bin" => ("application/octet-stream", "marco".into()),
        "/lento/pestana.zip" => ("application/zip", "z".repeat(300_000)),
        "/corta-siempre/cortado.zip" => ("application/zip", "z".repeat(5000)),
        "/aislado.html" => (
            "text/html",
            "<!doctype html><a id=a href=/x download=aislado.txt></a><script>a.click();
             location.href = '/a?adjunto=aislado.html'</script>"
                .into(),
        ),
        "/solo" => (
            "text/html",
            "<!doctype html><a id=a href=/x download=solo.txt></a>
             <iframe src='/marco.bin' onload=''></iframe>
             <script>
             onload = () => {
               a.click();
               location.href = '/a?adjunto=solo.html';
               setTimeout(() => fetch('/sigue'), 1500);
             };
             </script>"
                .into(),
        ),
        _ => casos::pagina(casos, ruta, visitas),
    }
}

fn carpeta(nombre: &str) -> PathBuf {
    let carpeta = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("descargas-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&carpeta);
    std::fs::create_dir_all(&carpeta).unwrap();
    carpeta
}

fn archivos(carpeta: &Path) -> BTreeMap<String, String> {
    std::fs::read_dir(carpeta)
        .unwrap()
        .flatten()
        .map(|e| {
            let texto = std::fs::read_to_string(e.path()).unwrap();
            (e.file_name().into_string().unwrap(), texto)
        })
        .collect()
}

fn probar(nombre: &str, casos: &str, responder: comun::Responder) -> PathBuf {
    let carpeta = carpeta(nombre);
    casos::probar_a_la_vista(
        &format!("descargas-{nombre}"),
        casos,
        responder,
        &[("NAVEGADOR_DESCARGAS", carpeta.to_str().unwrap()), ("RUSTNAV_PULSA", "1")],
    );
    carpeta
}

#[test]
fn de_todos_los_tipos() {
    let carpeta = probar("tipos", TIPOS, |ruta, _, visitas| responder(TIPOS, ruta, visitas));
    let lento = "z".repeat(300_000);
    let esperados = [
        ("adjunto.html", PAGINA),
        ("blob.txt", "año\n"),
        ("datos.csv", "a,b"),
        ("enlace-redirigido.html", PAGINA),
        ("enlace.html", PAGINA),
        ("formulario.html", PAGINA),
        ("marco.bin", "marco"),
        ("pestana.zip", &lento),
        ("redirigido.html", PAGINA),
    ];
    let hay = archivos(&carpeta);
    assert_eq!(
        hay.keys().map(String::as_str).collect::<Vec<_>>(),
        esperados.map(|(nombre, _)| nombre)
    );
    for (nombre, texto) in esperados {
        assert!(hay[nombre] == texto, "{nombre} no tiene lo que debe");
    }
    // Windows sabe que vienen de internet.
    let marca = std::fs::read_to_string(carpeta.join("adjunto.html:Zone.Identifier")).unwrap();
    assert!(marca.contains("ZoneId=3"), "{marca}");
    std::fs::remove_dir_all(carpeta).unwrap();
}

#[test]
fn solo_lo_que_se_puede() {
    let carpeta = probar("limites", LIMITES, |ruta, _, visitas| responder(LIMITES, ruta, visitas));
    let hay = archivos(&carpeta);
    assert_eq!(hay.keys().collect::<Vec<_>>(), ["copia.txt"]);
    std::fs::remove_dir_all(carpeta).unwrap();
}

#[test]
fn sin_una_pulsacion_no_empieza_ninguna() {
    let carpeta = carpeta("solas");
    let entorno = [("NAVEGADOR_DESCARGAS", carpeta.to_str().unwrap())];
    let mut navegador = Navegador::abrir_con("descargas-solas", &["/solo"], |ruta, _, visitas| responder("", ruta, visitas), &entorno);
    navegador.esperar("/sigue", 1);
    thread::sleep(Duration::from_millis(500));
    navegador.cerrar();
    assert_eq!(archivos(&carpeta), BTreeMap::new());
    std::fs::remove_dir_all(carpeta).unwrap();
}
