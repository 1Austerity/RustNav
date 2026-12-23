//! `caches`: lo que una página guarda para no volver a pedirlo.
//!
//! `cargo test --release --features pruebas --test almacen`

mod comun;

use comun::{Navegador, casos};

const CASOS: &str = include_str!("almacen.js");

const AISLADA: &str = "<script>
    const cuenta = (que) => parent.postMessage(que, '*');
    try { caches.open('x').then(() => cuenta('bien'), (e) => cuenta(e.name)); } catch (e) { cuenta(e.name); }
</script>";

#[test]
fn guardan_respuestas_y_las_encuentran() {
    casos::probar("almacen", CASOS, |ruta, _, visitas| match ruta {
        "/aislada" => ("text/html", AISLADA.to_owned()),
        dato if dato.starts_with("/dato/") => ("text/plain", dato.to_owned()),
        _ => casos::pagina(CASOS, ruta, visitas),
    });
}

/// Todo lo que una web puede dejar guardado, y lo que encuentra de ello en otra visita.
const DATOS: &str = r#"<!doctype html><script>
    const base = (nombre) => new Promise((bien, mal) => {
        const peticion = indexedDB.open(nombre, 1);
        let estaba = true;
        peticion.onupgradeneeded = () => { estaba = false; };
        peticion.onsuccess = () => { peticion.result.close(); bien(estaba); };
        peticion.onerror = () => mal(peticion.error);
    });
    const borra = (nombre) => new Promise((bien, mal) => {
        const peticion = indexedDB.deleteDatabase(nombre);
        peticion.onsuccess = (e) => bien(e.oldVersion);
        peticion.onerror = () => mal(peticion.error);
    });
    const guarda = async () => {
        await (await caches.open("a")).put("/x", new Response("hola"));
        await base("a");
        await base("b");
        localStorage.a = "b";
        document.cookie = "a=b; max-age=1000";
        await fetch("/guardado");
    };
    const mira = async () => {
        const copia = await caches.match("/x");
        const hay = [copia ? await copia.text() : "nada", localStorage.a, document.cookie];
        // Las bases de datos se conocen y se borran aunque nadie las haya abierto en esta visita.
        hay.push((await indexedDB.databases()).map((d) => d.name + d.version).sort().join("+"));
        hay.push(await borra("b"), await base("b"), await base("a"));
        await fetch(`/hay/${hay}`);
    };
    (location.pathname === "/guarda" ? guarda() : mira()).catch((e) => fetch(`/mal/${e}`));
</script>"#;

#[test]
fn lo_guardado_sigue_al_reabrir_y_se_borra_al_pedirlo() {
    let mut navegador = Navegador::abrir("datos", &["/guarda"], |_, _, _| ("text/html", DATOS.to_owned()));
    navegador.esperar("/guardado", 1);
    navegador.reabrir(&["/mira"], &[]);
    navegador.esperar("/hay/hola,b,a=b,a1+b1,1,false,true", 1);
    navegador.reabrir(&["/mira"], &[("RUSTNAV_BORRA", "1")]);
    navegador.esperar("/hay/nada,,,,0,false,false", 1);
    navegador.cerrar();
}
