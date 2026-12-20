//! Los mandos de juego, con la interfaz de Windows para los de tipo Xbox (XInput).

use std::time::Duration;

use windows::Win32::UI::Input::XboxController::{
    XINPUT_GAMEPAD, XINPUT_STATE, XINPUT_VIBRATION, XInputGetState, XInputSetState,
};

/// Los que admite Windows a la vez.
const MANDOS: usize = 4;
/// Botones en el orden que espera la web; los gatillos (6 y 7) y el botón central (16) no
/// vienen en la máscara de Windows.
const BOTONES: [u16; 17] = [
    0x1000, 0x2000, 0x4000, 0x8000, 0x0100, 0x0200, 0, 0, 0x0020, 0x0010, 0x0040, 0x0080, 0x0001,
    0x0002, 0x0004, 0x0008, 0,
];

pub enum Cambio {
    Conectado,
    Desconectado,
    /// De -1 (izquierda o arriba) a 1.
    Eje(usize, f64),
    /// De 0 (suelto) a 1.
    Boton(usize, f64),
}

type Valores = ([f64; 4], [f64; 17]);

fn valores(mando: &XINPUT_GAMEPAD) -> Valores {
    let eje = |valor: i16| (valor as f64 / 32_767.).max(-1.);
    let ejes = [
        eje(mando.sThumbLX),
        -eje(mando.sThumbLY),
        eje(mando.sThumbRX),
        -eje(mando.sThumbRY),
    ];
    let mut botones =
        BOTONES.map(|mascara| f64::from(u8::from(mando.wButtons.0 & mascara != 0)));
    botones[6] = mando.bLeftTrigger as f64 / 255.;
    botones[7] = mando.bRightTrigger as f64 / 255.;
    (ejes, botones)
}

/// Vigila los mandos desde un hilo propio y cuenta lo que cambia, hasta que `avisar`
/// devuelva `false`.
pub fn vigilar(avisar: impl Fn(usize, Cambio) -> bool + Send + 'static) {
    let hilo = std::thread::Builder::new()
        .name("mandos".into())
        .spawn(move || {
            let mut mandos: [Option<(u32, Valores)>; MANDOS] = [None; MANDOS];
            let mut vuelta = 0u32;
            loop {
                let alguno = mandos.iter().any(Option::is_some);
                for (i, mando) in mandos.iter_mut().enumerate() {
                    // Preguntar por un mando que no está es lento: basta cada dos segundos.
                    if mando.is_none() && alguno && vuelta % 250 != 0 {
                        continue;
                    }
                    if !mirar(i, mando, &avisar) {
                        return;
                    }
                }
                vuelta = vuelta.wrapping_add(1);
                std::thread::sleep(if alguno {
                    Duration::from_millis(8)
                } else {
                    Duration::from_secs(2)
                });
            }
        });
    if let Err(error) = hilo {
        log::warn!("Sin mandos de juego: {error}");
    }
}

fn mirar(
    i: usize,
    mando: &mut Option<(u32, Valores)>,
    avisar: &impl Fn(usize, Cambio) -> bool,
) -> bool {
    let mut estado = XINPUT_STATE::default();
    // SAFETY: Windows rellena la estructura que se le pasa.
    if unsafe { XInputGetState(i as u32, &mut estado) } != 0 {
        return mando.take().is_none() || avisar(i, Cambio::Desconectado);
    }
    let (paquete, antes) = match *mando {
        Some(antes) => antes,
        None => {
            if !avisar(i, Cambio::Conectado) {
                return false;
            }
            (estado.dwPacketNumber.wrapping_sub(1), Default::default())
        },
    };
    if paquete == estado.dwPacketNumber {
        return true;
    }
    let ahora = valores(&estado.Gamepad);
    *mando = Some((estado.dwPacketNumber, ahora));
    for (eje, (antes, ahora)) in antes.0.iter().zip(ahora.0).enumerate() {
        if *antes != ahora && !avisar(i, Cambio::Eje(eje, ahora)) {
            return false;
        }
    }
    for (boton, (antes, ahora)) in antes.1.iter().zip(ahora.1).enumerate() {
        if *antes != ahora && !avisar(i, Cambio::Boton(boton, ahora)) {
            return false;
        }
    }
    true
}

/// Fuerza de los motores, de 0 a 1. Dice si el mando la ha aceptado.
pub fn vibrar(i: usize, fuerte: f64, suave: f64) -> bool {
    let fuerza = |valor: f64| (valor.clamp(0., 1.) * 65_535.) as u16;
    let orden = XINPUT_VIBRATION {
        wLeftMotorSpeed: fuerza(fuerte),
        wRightMotorSpeed: fuerza(suave),
    };
    // SAFETY: Windows solo lee la orden durante la llamada.
    i < MANDOS && unsafe { XInputSetState(i as u32, &orden) } == 0
}

#[cfg(test)]
mod pruebas {
    use windows::Win32::UI::Input::XboxController::XINPUT_GAMEPAD_BUTTON_FLAGS;

    use super::*;

    #[test]
    fn traduce_al_orden_de_la_web() {
        let (ejes, botones) = valores(&XINPUT_GAMEPAD {
            wButtons: XINPUT_GAMEPAD_BUTTON_FLAGS(0x1000 | 0x0008),
            bLeftTrigger: 255,
            sThumbLY: i16::MAX,
            sThumbRX: i16::MIN,
            ..Default::default()
        });
        assert_eq!(ejes, [0., -1., -1., 0.]);
        let pulsados: Vec<usize> = (0..17).filter(|i| botones[*i] == 1.).collect();
        assert_eq!(pulsados, [0, 6, 15]);
    }
}
