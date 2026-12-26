//! El campo desplegable lleva a donde dice: se abre desde la pestaña activa, cambia de pestaña, da
//! órdenes al navegador y devuelve el teclado a la página. En la pestaña nueva se escribe sin pulsar
//! nada.
//!
//! `cargo test --release --features pruebas --test campo`

#![cfg(windows)]

mod comun;

use std::thread;
use std::time::Duration;

use comun::Navegador;
use comun::ventana::{
    ABAJO, ESCAPE, INTRO, Ventana, clic, escribir, esperar_calma, punto, tecla, ventana,
};

/// Pulsa sobre el nombre del sitio, en la pestaña abierta.
fn abrir_campo(ventana: Ventana) {
    clic(ventana, punto(ventana, 420.0, 22.0));
    thread::sleep(Duration::from_millis(500));
}

fn responder(ruta: &str, _: u16, _: usize) -> (&'static str, String) {
    let titulo = match ruta {
        "/uno" => "Primera",
        "/dos" => "Segunda",
        _ => return ("text/plain", String::new()),
    };
    let pagina = format!(
        r#"<!doctype html><title>{titulo}</title><h1>{titulo}</h1><script>
const cuenta = (que) => fetch(location.pathname + "/" + que);
document.addEventListener("visibilitychange", () => cuenta(document.visibilityState));
addEventListener("keydown", (e) => cuenta("tecla-" + e.key));
onload = () => cuenta("lista");
</script>"#
    );
    ("text/html", pagina)
}

#[test]
fn el_campo_lleva_a_donde_dice() {
    let mut navegador = Navegador::abrir("campo", &["/uno", "/dos"], responder);
    navegador.esperar("/dos/lista", 1);
    let hoja = ventana(navegador.id());
    esperar_calma(hoja);

    // De una pestaña a otra que ya está abierta.
    abrir_campo(hoja);
    escribir(hoja, "primera");
    tecla(hoja, ABAJO);
    tecla(hoja, INTRO);
    navegador.esperar("/uno/lista", 1);
    navegador.esperar("/dos/hidden", 1);

    // El teclado vuelve a la página al llegar y también al arrepentirse.
    thread::sleep(Duration::from_millis(500));
    escribir(hoja, "z");
    navegador.esperar("/uno/tecla-z", 1);
    abrir_campo(hoja);
    escribir(hoja, "hola");
    tecla(hoja, ESCAPE);
    escribir(hoja, "z");
    navegador.esperar("/uno/tecla-z", 2);
    let visto = navegador.servidor.resumen();
    assert!(!visto.contains(&"/uno/tecla-h".to_owned()), "la página recibe lo escrito: {visto:?}");

    // Una orden: los ajustes ocupan el lugar de la página.
    abrir_campo(hoja);
    escribir(hoja, "ajus");
    tecla(hoja, ABAJO);
    tecla(hoja, INTRO);
    navegador.esperar("/uno/hidden", 1);

    // En la pestaña nueva, el campo ya tiene el teclado y recuerda lo visitado.
    navegador.reabrir(&[], &[]);
    let inicio = ventana(navegador.id());
    esperar_calma(inicio);
    let antes = navegador.servidor.veces("/dos");
    escribir(inicio, "segunda");
    tecla(inicio, ABAJO);
    tecla(inicio, INTRO);
    navegador.esperar("/dos", antes + 1);
    navegador.cerrar();
}
