/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Platform abstraction for the Screen Wake Lock API.
//!
//! Defines [`WakeLockDelegate`], a trait for acquiring and releasing OS-level
//! wake locks, and [`DefaultWakeLockDelegate`], which implements it on Windows.
//! On other platforms it does nothing.
//!
//! <https://w3c.github.io/screen-wake-lock/>
use std::error::Error;

use embedder_traits::{WakeLockDelegate, WakeLockType};

/// Cambio local de Oxido: en Windows la pantalla se queda encendida de verdad. El permiso va con el
/// hilo que lo pide (el de la constelación, siempre el mismo) y Windows lo retira si el programa
/// termina.
#[cfg(windows)]
fn keep_screen_on(on: bool) -> Result<(), Box<dyn Error>> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    const CONTINUOUS: u32 = 0x8000_0000;
    const SYSTEM_REQUIRED: u32 = 1;
    const DISPLAY_REQUIRED: u32 = 2;

    let flags = if on { CONTINUOUS | SYSTEM_REQUIRED | DISPLAY_REQUIRED } else { CONTINUOUS };
    // SAFETY: solo recibe un número y no guarda nada nuestro.
    if unsafe { SetThreadExecutionState(flags) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(not(windows))]
fn keep_screen_on(_on: bool) -> Result<(), Box<dyn Error>> {
    Ok(())
}

/// The [`WakeLockDelegate`] for the current platform.
pub struct DefaultWakeLockDelegate;

impl WakeLockDelegate for DefaultWakeLockDelegate {
    fn acquire(&self, _type_: WakeLockType) -> Result<(), Box<dyn Error>> {
        keep_screen_on(true)
    }

    fn release(&self, _type_: WakeLockType) -> Result<(), Box<dyn Error>> {
        keep_screen_on(false)
    }
}
