//! Imágenes y marcos con `loading=lazy`: se descargan al acercarse a la pantalla, y nunca se quedan sin cargar.
//!
//! `cargo test --release --features pruebas --test imagenes`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("imagenes.js");

fn responder(ruta: &str, _: u16, visitas: usize) -> (&'static str, String) {
    if ruta.starts_with("/img/") {
        let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='30' height='20'/>";
        return ("image/svg+xml", svg.into());
    }
    if ruta == "/marco" {
        let html = "<!doctype html><div style='height:5000px'></div><img loading=lazy src='/img/marco'>";
        return ("text/html", html.into());
    }
    if ruta == "/marco-lejos" {
        let html = "<!doctype html><div style='height:5000px'></div><iframe loading=lazy src='/marco'></iframe>";
        return ("text/html", html.into());
    }
    if ruta == "/ajeno" {
        let html = "<!doctype html><img loading=lazy src='/img/ajena1'><div id=d></div>\
            <div style='height:5000px'></div><img loading=lazy src='/img/ajena2'><script>\
            const di = (m) => parent.postMessage(m, '*');\
            document.querySelectorAll('img').forEach((img, i) => { img.onload = () => di(`imagen ${i + 1}`); });\
            new IntersectionObserver((e) => { if (e.some((x) => x.isIntersecting)) di('observador'); }).observe(d);\
            onmessage = () => scrollTo(0, 9000);</script>";
        return ("text/html", html.into());
    }
    casos::pagina(CASOS, ruta, visitas)
}

#[test]
fn diferidas_segun_la_norma() {
    casos::probar_a_la_vista("imagenes", CASOS, responder, &[]);
}
