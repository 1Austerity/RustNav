//! Endurecimiento del proceso en Windows. Se aplica antes de cargar nada más.

/// Activa mitigaciones del sistema contra la inyección de código ajeno.
/// Si alguna no está disponible, el navegador sigue funcionando sin ella.
#[cfg(windows)]
pub fn endurecer_proceso() {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetProcessMitigationPolicy(politica: i32, datos: *const c_void, largo: usize) -> i32;
        fn SetDefaultDllDirectories(indicadores: u32) -> i32;
    }

    /// Carpeta de la aplicación, System32 y las añadidas explícitamente; ni el
    /// directorio actual ni el PATH (evita el secuestro de DLL).
    const SOLO_CARPETAS_SEGURAS: u32 = 0x0000_1000;
    /// Impide las DLL que se inyectan mediante ganchos globales antiguos.
    const SIN_PUNTOS_DE_EXTENSION: i32 = 6;
    /// Restringe desde dónde se pueden cargar imágenes ejecutables.
    const CARGA_DE_IMAGENES: i32 = 10;

    let politicas: [(i32, u32); 2] = [
        (SIN_PUNTOS_DE_EXTENSION, 0b001),
        // Sin imágenes remotas ni de baja integridad, y System32 primero.
        (CARGA_DE_IMAGENES, 0b111),
    ];

    // SAFETY: se pasan los indicadores documentados, con el tamaño exacto de un u32,
    // que es lo que esperan ambas políticas. Las funciones no guardan el puntero.
    unsafe {
        SetDefaultDllDirectories(SOLO_CARPETAS_SEGURAS);
        for (politica, indicadores) in politicas {
            SetProcessMitigationPolicy(
                politica,
                (&raw const indicadores).cast::<c_void>(),
                size_of::<u32>(),
            );
        }
    }
}

#[cfg(not(windows))]
pub fn endurecer_proceso() {}
