//! Marca el ritmo de las animaciones de las páginas. El temporizador de Servo va siempre
//! al máximo, aunque nadie esté mirando, y cada fotograma rehace la página entera.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use servo::RefreshDriver;

const FLUIDO: Duration = Duration::from_micros(1_000_000 / 60);
const AHORRO: Duration = Duration::from_micros(1_000_000 / 30);
/// Tiempo sin ratón ni teclado a partir del cual se ahorra.
const SIN_TOCAR: Duration = Duration::from_secs(10);

/// Separación entre fotogramas según se esté usando la ventana. `mirando` es que hay un
/// vídeo en marcha o la página está a pantalla completa: no hace falta tocar nada.
pub fn separacion(con_foco: bool, sin_tocar: Duration, mirando: bool) -> Duration {
    if con_foco && (mirando || sin_tocar < SIN_TOCAR) {
        FLUIDO
    } else {
        AHORRO
    }
}

/// El reloj de Windows avanza por defecto a saltos de 15 ms: un juego que se cita cada 16 ms
/// acababa dibujando cada 28. Mientras se usa la ventana se pide de 1 ms, y se devuelve
/// después, porque gasta batería.
#[cfg(windows)]
fn reloj_fino(activar: bool) {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn timeBeginPeriod(milisegundos: u32) -> u32;
        fn timeEndPeriod(milisegundos: u32) -> u32;
    }
    // SAFETY: son llamadas sin punteros. Windows lleva la cuenta de las peticiones y
    // `Ritmo` empareja cada activación con su desactivación.
    unsafe {
        if activar {
            timeBeginPeriod(1);
        } else {
            timeEndPeriod(1);
        }
    }
}

#[cfg(not(windows))]
fn reloj_fino(_activar: bool) {}

type Aviso = Box<dyn Fn() + Send + 'static>;

pub struct Ritmo {
    avisos: Sender<Aviso>,
    micros: Arc<AtomicU64>,
    fino: Cell<bool>,
}

impl Ritmo {
    pub fn nuevo() -> std::io::Result<Self> {
        let (avisos, llegada) = channel::<Aviso>();
        let micros = Arc::new(AtomicU64::new(FLUIDO.as_micros() as u64));
        let compartido = micros.clone();
        // Termina solo cuando se destruye la ventana y se cierra el canal.
        std::thread::Builder::new()
            .name("Ritmo".into())
            .spawn(move || {
                let mut ultimo = Instant::now();
                while let Ok(primero) = llegada.recv() {
                    let separacion = Duration::from_micros(compartido.load(Ordering::Relaxed));
                    let ahora = Instant::now();
                    let siguiente = ultimo + separacion;
                    if siguiente > ahora {
                        std::thread::sleep(siguiente - ahora);
                    }
                    ultimo = siguiente.max(ahora);
                    primero();
                    while let Ok(otro) = llegada.try_recv() {
                        otro();
                    }
                }
            })?;
        reloj_fino(true);
        Ok(Self { avisos, micros, fino: Cell::new(true) })
    }

    pub fn fijar(&self, separacion: Duration) {
        self.micros
            .store(separacion.as_micros() as u64, Ordering::Relaxed);
        let fino = separacion <= FLUIDO;
        if self.fino.replace(fino) != fino {
            reloj_fino(fino);
        }
    }
}

impl Drop for Ritmo {
    fn drop(&mut self) {
        if self.fino.get() {
            reloj_fino(false);
        }
    }
}

impl RefreshDriver for Ritmo {
    fn observe_next_frame(&self, aviso: Aviso) {
        let _ = self.avisos.send(aviso);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_va_al_maximo_cuando_se_usa() {
        let poco = Duration::from_secs(1);
        let mucho = Duration::from_secs(60);
        assert_eq!(separacion(true, poco, false), FLUIDO);
        assert_eq!(separacion(true, mucho, false), AHORRO);
        assert_eq!(separacion(true, mucho, true), FLUIDO);
        assert_eq!(separacion(false, poco, false), AHORRO);
        assert_eq!(separacion(false, poco, true), AHORRO);
    }

    #[test]
    fn avisa_a_todos_y_respeta_la_separacion() {
        let ritmo = Ritmo::nuevo().unwrap();
        ritmo.fijar(Duration::from_millis(20));
        let (tx, rx) = channel();
        let inicio = Instant::now();
        for _ in 0..5 {
            let a = tx.clone();
            ritmo.observe_next_frame(Box::new(move || a.send(1).unwrap()));
            let b = tx.clone();
            ritmo.observe_next_frame(Box::new(move || b.send(2).unwrap()));
            // Sin límite fijo en la suma: puede repartirse en uno o dos fotogramas.
            let suma: i32 = rx.recv().unwrap() + rx.recv().unwrap();
            assert_eq!(suma, 3);
        }
        assert!(inicio.elapsed() >= Duration::from_millis(80));
    }
}
