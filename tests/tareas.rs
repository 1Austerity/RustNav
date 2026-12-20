//! `scheduler`: tareas con prioridad, en la página y en los *workers*.
//!
//! `cargo test --release --features pruebas --test tareas`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("tareas.js");

#[test]
fn reparte_segun_la_norma() {
    let responder = |ruta: &str, _: u16, visitas: usize| casos::pagina(CASOS, ruta, visitas);
    casos::probar_a_la_vista("tareas", CASOS, responder, &[]);
}
