//! Con «Aislar los sitios», cada uno funciona encerrado en su propio proceso. Si ese proceso se
//! acaba de golpe, el resto sigue y la página se recupera, y al cerrar el navegador no queda ninguno.
//!
//! `cargo test --release --features pruebas --test aislado`

#![cfg(windows)]

mod comun;

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use comun::Navegador;

type Asa = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(que: u32, proceso: u32) -> Asa;
    fn Process32FirstW(lista: Asa, entrada: *mut Entrada) -> i32;
    fn Process32NextW(lista: Asa, entrada: *mut Entrada) -> i32;
    fn OpenProcess(permiso: u32, heredar: i32, proceso: u32) -> Asa;
    fn TerminateProcess(proceso: Asa, salida: u32) -> i32;
    fn CloseHandle(asa: Asa) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(proceso: Asa, permiso: u32, ficha: *mut Asa) -> i32;
    fn GetTokenInformation(ficha: Asa, que: i32, dato: *mut u32, largo: u32, hecho: *mut u32) -> i32;
}

/// `PROCESSENTRY32W`.
#[repr(C)]
struct Entrada {
    largo: u32,
    usos: u32,
    proceso: u32,
    monton: usize,
    modulo: u32,
    hilos: u32,
    padre: u32,
    prioridad: i32,
    opciones: u32,
    nombre: [u16; 260],
}

/// Los procesos que ha abierto otro.
fn hijos(padre: u32) -> Vec<u32> {
    let mut hallados = vec![];
    // SAFETY: `entrada` lleva su tamaño, como pide Windows, y todo es de esta función.
    unsafe {
        let lista = CreateToolhelp32Snapshot(2, 0);
        let mut entrada: Entrada = std::mem::zeroed();
        entrada.largo = size_of::<Entrada>() as u32;
        let mut hay = Process32FirstW(lista, &mut entrada);
        while hay != 0 {
            if entrada.padre == padre {
                hallados.push(entrada.proceso);
            }
            hay = Process32NextW(lista, &mut entrada);
        }
        CloseHandle(lista);
    }
    hallados
}

/// Espera a que haya esa cantidad de páginas y las devuelve.
fn paginas(navegador: &Navegador, cuantas: usize) -> Vec<u32> {
    let inicio = Instant::now();
    loop {
        let hallados = hijos(navegador.id());
        if hallados.len() == cuantas {
            return hallados;
        }
        assert!(inicio.elapsed() < Duration::from_secs(20), "{hallados:?} en vez de {cuantas}");
        thread::sleep(Duration::from_millis(100));
    }
}

/// Si está dentro de un contenedor de aplicación.
fn encerrado(proceso: u32) -> bool {
    let (mut ficha, mut dentro, mut largo) = (std::ptr::null_mut(), 0, 0);
    // SAFETY: los punteros son de variables propias. 29 es `TokenIsAppContainer`, un `u32`.
    unsafe {
        let asa = OpenProcess(0x1000, 0, proceso);
        assert_ne!(OpenProcessToken(asa, 8, &mut ficha), 0);
        assert_ne!(GetTokenInformation(ficha, 29, &mut dentro, 4, &mut largo), 0);
        CloseHandle(ficha);
        CloseHandle(asa);
    }
    dentro == 1
}

/// Lo termina sin que se entere, como si hubiera fallado algo grave.
fn matar(proceso: u32) {
    // SAFETY: es un proceso de esta prueba.
    unsafe {
        let asa = OpenProcess(1, 0, proceso);
        assert_ne!(TerminateProcess(asa, 9), 0);
        CloseHandle(asa);
    }
}

/// El portal pone el marco cuando la prueba quiere, para saber qué proceso es el suyo.
static PONER_MARCO: AtomicBool = AtomicBool::new(false);

fn responder(ruta: &str, puerto: u16, _: usize) -> (&'static str, String) {
    match ruta {
        "/portal" => ("text/html", format!(r#"<!doctype html><title>Portal</title><body><script>
            setInterval(() => fetch("/latido"), 200);
            const mirar = setInterval(async () => {{
              if (await (await fetch("/orden")).text() !== "si") return;
              clearInterval(mirar);
              const marco = document.createElement("iframe");
              marco.src = "http://localhost:{puerto}/marco";
              document.body.append(marco);
            }}, 100);
            </script>"#)),
        "/marco" => (
            "text/html",
            "<!doctype html><script>onload = () => fetch('/marco/listo')</script>".to_owned(),
        ),
        "/orden" if PONER_MARCO.load(Ordering::Relaxed) => ("text/plain", "si".to_owned()),
        _ => ("text/plain", String::new()),
    }
}

#[test]
fn cada_sitio_va_por_su_cuenta() {
    let entorno = [("RUSTNAV_PROCESOS", "caja")];
    let mut navegador = Navegador::abrir_con("aislado", &["/portal"], responder, &entorno);
    navegador.esperar("/latido", 3);
    let portal = paginas(&navegador, 1)[0];
    PONER_MARCO.store(true, Ordering::Relaxed);
    navegador.esperar("/marco/listo", 1);
    let todas = paginas(&navegador, 2);
    let marco = *todas.iter().find(|pagina| **pagina != portal).unwrap();
    assert!(todas.iter().all(|pagina| encerrado(*pagina)));
    assert!(!encerrado(navegador.id()));

    // Sin su marco, el portal sigue.
    matar(marco);
    assert_eq!(paginas(&navegador, 1), [portal]);
    navegador.comprobar_latido();
    assert_eq!(navegador.servidor.veces("/portal"), 1);

    // El portal se carga otra vez, con su marco.
    matar(portal);
    navegador.esperar("/portal", 2);
    navegador.esperar("/marco/listo", 2);
    navegador.comprobar_latido();

    let quedan = paginas(&navegador, 2);
    navegador.cerrar();
    let inicio = Instant::now();
    // SAFETY: función sin punteros. Los números no se repiten en tan poco tiempo.
    while quedan.iter().any(|pagina| unsafe {
        let asa = OpenProcess(0x10_0000, 0, *pagina);
        !asa.is_null() && CloseHandle(asa) != 0
    }) {
        assert!(inicio.elapsed() < Duration::from_secs(10), "quedan páginas abiertas");
        thread::sleep(Duration::from_millis(100));
    }
}
