//! `navigator.clipboard`: copiar exige una pulsación y leer se niega siempre.
//!
//! `cargo test --release --features pruebas --test portapapeles`

mod comun;

use comun::casos;

const CASOS: &str = include_str!("portapapeles.js");

#[test]
fn copiar_con_pulsacion_y_no_leer() {
    let copiado = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("copiado.txt");
    let _ = std::fs::remove_file(&copiado);
    casos::probar_a_la_vista(
        "portapapeles",
        CASOS,
        |ruta, _, visitas| casos::pagina(CASOS, ruta, visitas),
        &[("RUSTNAV_PORTAPAPELES", copiado.to_str().unwrap()), ("RUSTNAV_PULSA", "1")],
    );
    assert_eq!(std::fs::read_to_string(&copiado).unwrap(), "uno ñ\ndos\ntres\n");
}
