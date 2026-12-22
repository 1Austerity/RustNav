//! El navegador no gasta procesador cuando no pasa nada: la pestaña nueva solo se repinta para mover
//! el reloj, no por haberlo pedido para dentro de un minuto.
//!
//! `cargo test --release --features pruebas --test reposo`

#![cfg(windows)]

mod comun;

use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use comun::Navegador;

/// Segundos de procesador que lleva gastados un proceso.
fn gastado(id: u32) -> f64 {
    let orden = format!(
        "(Get-Process -Id {id}).TotalProcessorTime.TotalSeconds.ToString([cultureinfo]::InvariantCulture)"
    );
    let salida = Command::new("powershell").args(["-NoProfile", "-Command", &orden]).output().unwrap();
    String::from_utf8(salida.stdout).unwrap().trim().parse().unwrap()
}

#[test]
fn la_pestana_nueva_descansa() {
    let mut navegador = Navegador::abrir("reposo", &[], |_, _, _| ("text/plain", String::new()));
    // El fondo se calcula al abrir, en otro hilo.
    thread::sleep(Duration::from_secs(8));
    let (antes, inicio) = (gastado(navegador.id()), Instant::now());
    thread::sleep(Duration::from_secs(8));
    let parte = (gastado(navegador.id()) - antes) / inicio.elapsed().as_secs_f64();
    navegador.comprobar_abierto();
    println!("en reposo: {:.1} % de un núcleo", parte * 100.0);
    assert!(parte < 0.05, "gasta el {:.1} % de un núcleo sin hacer nada", parte * 100.0);
    navegador.cerrar();
}
