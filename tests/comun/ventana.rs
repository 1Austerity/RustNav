//! La ventana del navegador, vista desde Windows.

use std::ffi::c_void;
use std::thread;
use std::time::{Duration, Instant};

pub type Ventana = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(cada: extern "system" fn(Ventana, isize) -> i32, dato: isize) -> i32;
    fn GetWindowThreadProcessId(ventana: Ventana, proceso: *mut u32) -> u32;
    fn IsWindowVisible(ventana: Ventana) -> i32;
    fn GetWindowTextLengthW(ventana: Ventana) -> i32;
    fn GetDpiForWindow(ventana: Ventana) -> u32;
    fn PostMessageW(ventana: Ventana, aviso: u32, w: usize, l: isize) -> i32;
    fn MapVirtualKeyW(codigo: u32, tipo: u32) -> u32;
    fn AttachThreadInput(uno: u32, otro: u32, unir: i32) -> i32;
    fn SetKeyboardState(teclas: *const u8) -> i32;
    fn GetForegroundWindow() -> Ventana;
    fn SetForegroundWindow(ventana: Ventana) -> i32;
    fn ClientToScreen(ventana: Ventana, punto: *mut Punto) -> i32;
    fn GetCursorPos(punto: *mut Punto) -> i32;
    fn SetCursorPos(x: i32, y: i32) -> i32;
    fn mouse_event(que: u32, x: i32, y: i32, dato: u32, extra: usize);
    fn SendMessageTimeoutW(
        ventana: Ventana,
        aviso: u32,
        w: usize,
        l: isize,
        modo: u32,
        plazo: u32,
        respuesta: *mut usize,
    ) -> isize;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

pub const RETROCESO: u32 = 0x08;
pub const INTRO: u32 = 0x0D;
pub const MAYUSCULAS: u32 = 0x10;
pub const CONTROL: u32 = 0x11;
pub const ESCAPE: u32 = 0x1B;
pub const FIN: u32 = 0x23;
pub const INICIO: u32 = 0x24;
pub const IZQUIERDA: u32 = 0x25;
pub const ARRIBA: u32 = 0x26;
pub const DERECHA: u32 = 0x27;
pub const ABAJO: u32 = 0x28;
pub const SUPRIMIR: u32 = 0x2E;
pub const F9: u32 = 0x78;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Punto {
    x: i32,
    y: i32,
}

/// La ventana visible de un proceso. Las órdenes se le envían a ella, así que la prueba no toca el
/// teclado ni el ratón de quien esté usando el equipo.
pub fn ventana(proceso: u32) -> Ventana {
    struct Busca {
        proceso: u32,
        hallada: Ventana,
    }
    extern "system" fn mirar(ventana: Ventana, dato: isize) -> i32 {
        // SAFETY: `dato` es la dirección de `busca`, que vive mientras dura `EnumWindows`.
        let busca = unsafe { &mut *(dato as *mut Busca) };
        let mut proceso = 0;
        // SAFETY: Windows acaba de dar esta ventana, y `proceso` es una variable propia.
        let visible = unsafe {
            GetWindowThreadProcessId(ventana, &mut proceso);
            // La que usa winit por dentro también figura como visible, pero no tiene título.
            IsWindowVisible(ventana) != 0 && GetWindowTextLengthW(ventana) > 0
        };
        if proceso == busca.proceso && visible {
            busca.hallada = ventana;
        }
        i32::from(busca.hallada.is_null())
    }
    let inicio = Instant::now();
    loop {
        let mut busca = Busca { proceso, hallada: std::ptr::null_mut() };
        // SAFETY: `busca` sigue viva hasta que la llamada termina.
        unsafe { EnumWindows(mirar, &raw mut busca as isize) };
        if !busca.hallada.is_null() {
            return busca.hallada;
        }
        assert!(inicio.elapsed() < Duration::from_secs(20), "no aparece la ventana");
        thread::sleep(Duration::from_millis(50));
    }
}

pub fn avisar(ventana: Ventana, aviso: u32, w: usize, l: isize) {
    // SAFETY: solo deja un aviso en la cola de la ventana, sin punteros.
    unsafe { PostMessageW(ventana, aviso, w, l) };
}

/// Espera a que la ventana atienda lo que tenga entre manos.
fn esperar_turno(ventana: Ventana) {
    let mut respuesta = 0;
    // SAFETY: es un aviso vacío, y `respuesta` vive hasta que la llamada termina.
    unsafe { SendMessageTimeoutW(ventana, 0, 0, 0, 0, 2000, &mut respuesta) };
}

/// Espera a que la ventana conteste enseguida diez veces seguidas: al arrancar tarda más.
pub fn esperar_calma(ventana: Ventana) {
    let inicio = Instant::now();
    let mut seguidas = 0;
    while seguidas < 10 {
        assert!(inicio.elapsed() < Duration::from_secs(20), "la ventana no contesta");
        let pregunta = Instant::now();
        esperar_turno(ventana);
        seguidas = if pregunta.elapsed() < Duration::from_millis(30) { seguidas + 1 } else { 0 };
        thread::sleep(Duration::from_millis(100));
    }
}

/// Pulsa y suelta. Windows añade la letra al final de la cola, no detrás de la tecla como hace con
/// un teclado de verdad: sin pausa se perderían letras.
pub fn tecla(ventana: Ventana, codigo: u32) {
    esperar_turno(ventana);
    // SAFETY: función pura.
    let fisica = (unsafe { MapVirtualKeyW(codigo, 0) } << 16) as isize;
    avisar(ventana, 0x100, codigo as usize, fisica | 1);
    thread::sleep(Duration::from_millis(90));
    avisar(ventana, 0x101, codigo as usize, fisica | 0xC000_0001);
    thread::sleep(Duration::from_millis(90));
}

/// Pulsa una tecla con otras sujetas, que solo lo están para esta ventana.
pub fn atajo(ventana: Ventana, sujetas: &[u32], codigo: u32) {
    let mut teclas = [0u8; 256];
    for sujeta in sujetas {
        teclas[*sujeta as usize] = 0x80;
        // La de la izquierda: Windows distingue las dos.
        teclas[(0xA0 + (sujeta - MAYUSCULAS) * 2) as usize] = 0x80;
    }
    // SAFETY: `teclas` tiene los 256 bytes que se leen, y los hilos se separan antes de volver.
    unsafe {
        let suyo = GetWindowThreadProcessId(ventana, std::ptr::null_mut());
        let mio = GetCurrentThreadId();
        assert!(AttachThreadInput(mio, suyo, 1) != 0, "no se puede sujetar una tecla");
        SetKeyboardState(teclas.as_ptr());
        tecla(ventana, codigo);
        SetKeyboardState([0u8; 256].as_ptr());
        AttachThreadInput(mio, suyo, 0);
    }
}

pub fn escribir(ventana: Ventana, texto: &str) {
    for letra in texto.to_uppercase().bytes() {
        tecla(ventana, letra.into());
    }
}

/// Un punto de la ventana, dado en píxeles de una pantalla sin ampliar, como lo quieren los avisos.
pub fn punto(ventana: Ventana, x: f32, y: f32) -> isize {
    // SAFETY: la ventana es del navegador, que sigue abierto.
    let escala = unsafe { GetDpiForWindow(ventana) } as f32 / 96.0;
    ((y * escala) as isize) << 16 | (x * escala) as isize
}

pub fn clic(ventana: Ventana, punto: isize) {
    // Un movimiento al mismo punto que el anterior no cuenta, y el clic se quedaría sin lugar.
    avisar(ventana, 0x200, 0, punto + 1);
    avisar(ventana, 0x200, 0, punto);
    avisar(ventana, 0x201, 1, punto);
    avisar(ventana, 0x202, 0, punto);
}

/// El puntero de verdad, puesto sobre la ventana, que pasa delante de las demás. Hace falta para lo
/// que Windows solo cuenta a la ventana que se está usando. Al soltarlo vuelve a su sitio.
pub struct Raton(Punto);

impl Raton {
    pub fn sobre(ventana: Ventana, punto: isize) -> Self {
        let (mut antes, mut aqui) = (Punto::default(), Punto {
            x: (punto & 0xFFFF) as i32,
            y: (punto >> 16) as i32,
        });
        // SAFETY: la ventana es del navegador, que sigue abierto, y los puntos son variables propias.
        unsafe {
            GetCursorPos(&mut antes);
            SetForegroundWindow(ventana);
            ClientToScreen(ventana, &mut aqui);
            SetCursorPos(aqui.x, aqui.y);
            thread::sleep(Duration::from_millis(300));
            assert!(GetForegroundWindow() == ventana, "otro programa no deja pasar la ventana delante");
        }
        Self(antes)
    }

    /// Lo mueve como si se empujara el ratón.
    pub fn empujar(&self, x: i32, y: i32) {
        // SAFETY: función sin punteros.
        unsafe { mouse_event(1, x, y, 0, 0) };
        thread::sleep(Duration::from_millis(20));
    }
}

impl Drop for Raton {
    fn drop(&mut self) {
        // SAFETY: función sin punteros.
        unsafe { SetCursorPos(self.0.x, self.0.y) };
    }
}
