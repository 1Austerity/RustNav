/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido.

use js::panic::wrap_panic;

/// Para las funciones a las que llama directamente el motor de JavaScript. Un fallo no puede
/// atravesar ese código: Rust terminaría el proceso entero. Aquí se aparca, se devuelve
/// `on_panic` para que el motor deje de ejecutar, y sigue su camino al volver a Rust con
/// [`js::panic::maybe_resume_unwind`].
pub(crate) fn park_panics<T>(on_panic: T, function: impl FnOnce() -> T) -> T {
    let mut function = Some(function);
    let mut result = None;
    wrap_panic(&mut || result = function.take().map(|function| function()));
    result.unwrap_or(on_panic)
}
