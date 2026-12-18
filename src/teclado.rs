//! Traducción de los eventos de teclado de winit a los de Servo.

use std::str::FromStr;

use keyboard_types::{Code, Key, KeyState, KeyboardEvent, Location, Modifiers, NamedKey};
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key as TeclaWinit, KeyLocation, ModifiersState, PhysicalKey};

pub fn modificadores(estado: ModifiersState) -> Modifiers {
    let mut salida = Modifiers::empty();
    salida.set(Modifiers::CONTROL, estado.control_key());
    salida.set(Modifiers::SHIFT, estado.shift_key());
    salida.set(Modifiers::ALT, estado.alt_key());
    salida.set(Modifiers::META, estado.super_key());
    salida
}

fn tecla(evento: &KeyEvent, estado: ModifiersState) -> Key {
    match &evento.logical_key {
        TeclaWinit::Named(winit::keyboard::NamedKey::Space) => Key::Character(" ".into()),
        TeclaWinit::Named(nombre) => {
            let nombre = format!("{nombre:?}");
            let nombre = if nombre == "Super" { "Meta" } else { &nombre };
            Key::Named(NamedKey::from_str(nombre).unwrap_or(NamedKey::Unidentified))
        },
        TeclaWinit::Character(caracter) => {
            // Con teclas muertas (á, é, ü…) el texto compuesto llega en `text`.
            match &evento.text {
                Some(texto)
                    if !estado.control_key() && !texto.chars().any(char::is_control) =>
                {
                    Key::Character(texto.to_string())
                },
                _ => Key::Character(caracter.to_string()),
            }
        },
        TeclaWinit::Dead(_) => Key::Named(NamedKey::Dead),
        // Texto insertado por otros programas: panel de emojis, dictado…
        TeclaWinit::Unidentified(_) => match &evento.text {
            Some(texto) if !texto.is_empty() && !texto.chars().any(char::is_control) => {
                Key::Character(texto.to_string())
            },
            _ => Key::Named(NamedKey::Unidentified),
        },
    }
}

fn codigo(evento: &KeyEvent) -> Code {
    let PhysicalKey::Code(codigo) = evento.physical_key else {
        return Code::Unidentified;
    };
    let nombre = format!("{codigo:?}");
    let nombre = match nombre.as_str() {
        "SuperLeft" => "MetaLeft",
        "SuperRight" => "MetaRight",
        otro => otro,
    };
    Code::from_str(nombre).unwrap_or(Code::Unidentified)
}

pub fn evento(evento: &KeyEvent, estado: ModifiersState) -> servo::KeyboardEvent {
    let mut salida = KeyboardEvent::default();
    salida.state = match evento.state {
        ElementState::Pressed => KeyState::Down,
        ElementState::Released => KeyState::Up,
    };
    salida.key = tecla(evento, estado);
    salida.code = codigo(evento);
    salida.location = match evento.location {
        KeyLocation::Standard => Location::Standard,
        KeyLocation::Left => Location::Left,
        KeyLocation::Right => Location::Right,
        KeyLocation::Numpad => Location::Numpad,
    };
    salida.modifiers = modificadores(estado);
    salida.repeat = evento.repeat;
    servo::KeyboardEvent::new(salida)
}
