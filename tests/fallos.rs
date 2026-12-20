//! Una página que falla no puede llevarse por delante el navegador.
//!
//! Cada prueba abre el navegador de verdad con un perfil vacío y páginas servidas desde aquí, que
//! cuentan por la red lo que les pasa. El fallo se provoca con `ServoTestUtils.panic()`, que solo
//! existe al compilar con la función `pruebas` y solo si está puesta `RUSTNAV_FALLOS`:
//!
//! `cargo test --release --features pruebas --test fallos`
//!
//! Con `RUSTNAV_EXE` se prueba otro ejecutable.

mod comun;

use comun::Navegador;

/// Dice que está viva varias veces por segundo.
const VIVA: &str = "<!doctype html><title>viva</title><script>
    setInterval(() => fetch('/latido'), 200);
</script>";

/// Se ejecuta en la página que tiene que fallar, después de haber avisado.
const FALLA: &str = "function falla() { ServoTestUtils.panic(); }
    fetch('/va-a-fallar').then(r => r.text()).then(() => { MODO });";

/// Falla a mitad de la carga, antes de que la página termine de leerse.
const FALLA_CARGANDO: &str = "const aviso = new XMLHttpRequest();
    aviso.open('GET', '/va-a-fallar', false); aviso.send(); ServoTestUtils.panic();";

/// Caminos por los que el código de una página llega al motor. Cada uno vuelve por un sitio
/// distinto, y en todos tiene que enterarse alguien de que la página ha fallado.
const MODOS: [(&str, &str); 9] = [
    ("/falla-promesa", "falla()"),
    ("/falla-temporizador", "setTimeout(falla)"),
    ("/falla-al-pintar", "requestAnimationFrame(falla)"),
    ("/falla-evento", "addEventListener('x', falla); dispatchEvent(new Event('x'))"),
    ("/falla-elemento", "customElements.define('x-y', class extends HTMLElement {
        constructor() { super(); falla(); } }); document.createElement('x-y')"),
    ("/falla-import", "import('/modulo.js')"),
    ("/falla-modulo", "const s = document.createElement('script'); s.type = 'module';
        s.src = '/modulo.js'; document.body.append(s)"),
    // Con un `Worker` trabajando, que hay que parar antes de soltar la página.
    ("/falla-con-worker", "const w = new Worker('/sano.js'); w.onmessage = falla"),
    ("/falla-clonar", "structuredClone({ get x() { falla(); } })"),
];

fn responder(ruta: &str, puerto: u16, visitas: usize) -> (&'static str, String) {
    let pagina = |codigo: &str| format!("<!doctype html><title>{ruta}</title><body><script>{codigo}</script>");
    let falla = |modo: &str| pagina(&FALLA.replace("MODO", modo));
    match ruta {
        "/viva" => ("text/html", VIVA.to_owned()),
        "/falla-siempre" => ("text/html", falla("falla()")),
        "/falla-cargando" => ("text/html", pagina(FALLA_CARGANDO)),
        "/marco" | "/marco-cargando" => (
            "text/html",
            format!(
                "<!doctype html><script>
                    onload = () => fetch('/marco-cargado');
                    setInterval(() => fetch('/latido'), 200);
                </script><iframe src='http://localhost:{puerto}/{}'></iframe>",
                if ruta == "/marco" { "falla-siempre" } else { "falla-cargando" }
            ),
        ),
        "/trabajador" => (
            "text/html",
            pagina("new Worker('/trabajador.js').onerror = () => fetch('/aviso');
                setInterval(() => fetch('/latido'), 200);"),
        ),
        "/trabajador.js" => ("text/javascript", FALLA.replace("MODO", "falla()")),
        "/sano.js" => ("text/javascript", "setInterval(() => postMessage(1), 10)".to_owned()),
        "/modulo.js" => ("text/javascript", "ServoTestUtils.panic()".to_owned()),
        ruta => match MODOS.iter().find(|(modo, _)| *modo == ruta) {
            Some((_, codigo)) if visitas == 1 => ("text/html", falla(codigo)),
            Some(_) => ("text/html", pagina("fetch('/recuperada')")),
            None => ("text/plain", String::new()),
        },
    }
}

/// Un fallo suelto se arregla solo: la página vuelve a cargar y la otra pestaña no se entera.
#[test]
fn la_pagina_se_recupera_y_la_otra_pestana_sigue() {
    for (ruta, _) in MODOS {
        let mut navegador = Navegador::abrir(&ruta[1..], &["/viva", ruta], responder);
        navegador.esperar("/va-a-fallar", 1);
        navegador.esperar("/recuperada", 1);
        navegador.comprobar_latido();
        navegador.comprobar_abierto();
        assert_eq!(navegador.servidor.veces(ruta), 2);
        assert_eq!(navegador.servidor.veces("/viva"), 1, "la pestaña sana se ha recargado");
        navegador.cerrar();
    }
}

/// Si falla cada vez que carga, se deja de intentar en lugar de recargar sin fin.
#[test]
fn no_recarga_sin_fin() {
    let mut navegador = Navegador::abrir("siempre", &["/viva", "/falla-siempre"], responder);
    navegador.esperar("/va-a-fallar", 2);
    navegador.comprobar_latido();
    navegador.comprobar_latido();
    navegador.comprobar_abierto();
    assert_eq!(navegador.servidor.veces("/falla-siempre"), 2);
    navegador.cerrar();
}

/// Un marco de otro sitio (un anuncio) falla sin tocar la página que lo contiene. Si ocurre
/// mientras carga, la página tampoco se queda esperándolo: recibe su `load`.
#[test]
fn un_marco_no_tumba_la_pagina() {
    for ruta in ["/marco", "/marco-cargando"] {
        let mut navegador = Navegador::abrir(&ruta[1..], &[ruta], responder);
        navegador.esperar("/va-a-fallar", 1);
        navegador.esperar("/marco-cargado", 1);
        navegador.comprobar_latido();
        navegador.comprobar_abierto();
        assert_eq!(navegador.servidor.veces(ruta), 1, "se ha recargado la página entera");
        navegador.cerrar();
    }
}

/// Un `Worker` que falla no se lleva su página, que además se entera.
#[test]
fn un_worker_no_tumba_la_pagina() {
    let mut navegador = Navegador::abrir("trabajador", &["/trabajador"], responder);
    navegador.esperar("/va-a-fallar", 1);
    navegador.esperar("/aviso", 1);
    navegador.comprobar_latido();
    navegador.comprobar_abierto();
    assert_eq!(navegador.servidor.veces("/trabajador"), 1);
    navegador.cerrar();
}
