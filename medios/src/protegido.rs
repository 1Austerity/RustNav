//! El vídeo protegido no se puede copiar: solo Windows puede dibujarlo. El motor de páginas pinta en
//! su sitio un color (`HUECO`), la aplicación deja transparente lo que tenga ese color, y aquí se pone
//! el vídeo debajo. Así los botones que la página dibuja encima se siguen viendo.

use std::collections::BTreeMap;
use std::sync::PoisonError;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::UI::WindowsAndMessaging::SetPropW;
use windows::core::{Interface, Result, w};
use windows_numerics::Matrix3x2;

use crate::MOTORES;
use crate::grafica::Grafica;

/// Rojo, verde y azul del hueco. Casi negro, para que no se note mientras aparece el vídeo.
pub const HUECO: [u8; 3] = [3, 1, 4];

/// La imagen de un vídeo, tal como la comparte Windows.
pub(crate) struct Manilla(pub HANDLE);

// SAFETY: es un número de Windows, válido en todo el proceso.
unsafe impl Send for Manilla {}
unsafe impl Sync for Manilla {}

impl Drop for Manilla {
    fn drop(&mut self) {
        // SAFETY: la manilla es nuestra y no se usa después.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Dónde está un vídeo dentro de su página, en píxeles de la pantalla.
#[derive(Clone, Debug, PartialEq)]
pub struct Sitio {
    /// La página que lo enseña.
    pub vista: String,
    pub x: f32,
    pub y: f32,
    pub ancho: f32,
    pub alto: f32,
}

/// Los vídeos protegidos que hay debajo de una ventana.
pub struct Escenario {
    dispositivo: IDCompositionDevice,
    _ventana: IDCompositionTarget,
    fondo: IDCompositionVisual,
    puestos: BTreeMap<usize, Puesto>,
    _grafica: Grafica,
}

struct Puesto {
    visual: IDCompositionVisual,
    manilla: isize,
    lugar: [f32; 4],
}

impl Escenario {
    /// `ventana` es su `HWND`.
    pub fn nuevo(ventana: isize) -> Result<Self> {
        let grafica = Grafica::nueva()?;
        // SAFETY: llamadas normales a DirectComposition con objetos que siguen vivos.
        unsafe {
            let dispositivo: IDCompositionDevice =
                DCompositionCreateDevice(&grafica.dispositivo.cast::<IDXGIDevice>()?)?;
            // Debajo de lo que dibuja la aplicación.
            let destino = dispositivo.CreateTargetForHwnd(HWND(ventana as *mut _), false)?;
            let fondo = dispositivo.CreateVisual()?;
            destino.SetRoot(&fondo)?;
            dispositivo.Commit()?;
            Ok(Self {
                dispositivo,
                _ventana: destino,
                fondo,
                puestos: BTreeMap::new(),
                _grafica: grafica,
            })
        }
    }

    /// Coloca los vídeos de `vista`, cuya esquina está en `(x, y)`. Devuelve si hay alguno.
    pub fn colocar(&mut self, vista: &str, x: f32, y: f32) -> Result<bool> {
        let mut cambia = false;
        let mut vistos = Vec::new();
        let motores: Vec<_> = MOTORES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter_map(|(id, motor)| Some((*id, motor.upgrade()?)))
            .collect();
        for (id, motor) in motores {
            let Some((manilla, sitio)) = motor.protegido(vista) else {
                continue;
            };
            vistos.push(id);
            let lugar = [x + sitio.x, y + sitio.y, sitio.ancho, sitio.alto];
            let nueva = manilla.0.0 as isize;
            // SAFETY: la manilla sigue abierta mientras dura `manilla`.
            unsafe {
                if self.puestos.get(&id).is_none_or(|puesto| puesto.manilla != nueva) {
                    self.quitar(id)?;
                    let superficie = self.dispositivo.CreateSurfaceFromHandle(manilla.0)?;
                    let visual = self.dispositivo.CreateVisual()?;
                    visual.SetContent(&superficie)?;
                    self.fondo.AddVisual(&visual, true, None)?;
                    let puesto = Puesto { visual, manilla: nueva, lugar: [f32::NAN; 4] };
                    self.puestos.insert(id, puesto);
                }
                if let Some(puesto) = self.puestos.get_mut(&id) &&
                    puesto.lugar != lugar
                {
                    puesto.lugar = lugar;
                    puesto.visual.SetTransform2(&Matrix3x2::translation(lugar[0], lugar[1]))?;
                    cambia = true;
                }
            }
        }
        let sobran: Vec<_> = self.puestos.keys().copied().filter(|id| !vistos.contains(id)).collect();
        for id in sobran {
            self.quitar(id)?;
            cambia = true;
        }
        if cambia {
            // SAFETY: no recibe nada.
            unsafe { self.dispositivo.Commit()? };
        }
        Ok(!self.puestos.is_empty())
    }

    fn quitar(&mut self, id: usize) -> Result<()> {
        if let Some(puesto) = self.puestos.remove(&id) {
            // SAFETY: el visual se añadió a `fondo` al crearlo.
            unsafe { self.fondo.RemoveVisual(&puesto.visual)? };
        }
        Ok(())
    }
}

/// Pide a ANGLE (vendor/mozangle, `wantsTransparency`) que la ventana admita transparencia.
pub fn ventana_transparente(ventana: isize) {
    // SAFETY: solo anota una propiedad; si la ventana ya no existe, falla sin más.
    let puesta = unsafe {
        SetPropW(
            HWND(ventana as *mut _),
            w!("RustNav.Transparente"),
            Some(HANDLE(std::ptr::without_provenance_mut(1))),
        )
    };
    if let Err(error) = puesta {
        log::warn!("La ventana no admite transparencia: {error}");
    }
}

/// Dice dónde está ahora el vídeo del reproductor `id`, o que no se ve. Devuelve si ha cambiado.
pub fn situar(id: usize, sitio: Option<Sitio>) -> bool {
    crate::motor(id).is_some_and(|motor| motor.situar(sitio))
}

/// Si el reproductor `id` tiene un vídeo que solo puede dibujar Windows.
pub fn es_protegido(id: usize) -> bool {
    crate::motor(id).is_some_and(|motor| motor.es_protegido())
}

/// Si hay algún vídeo protegido abierto.
pub fn alguno() -> bool {
    let motores = MOTORES.lock().unwrap_or_else(PoisonError::into_inner);
    motores
        .values()
        .filter_map(std::sync::Weak::upgrade)
        .any(|motor| motor.es_protegido())
}

/// Si `vista` enseña algún vídeo protegido.
pub fn hay(vista: &str) -> bool {
    let motores = MOTORES.lock().unwrap_or_else(PoisonError::into_inner);
    motores
        .values()
        .filter_map(std::sync::Weak::upgrade)
        .any(|motor| motor.protegido(vista).is_some())
}
