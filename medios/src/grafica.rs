//! El dispositivo gráfico con el que se descodifica y se recogen los fotogramas.

use std::sync::{Mutex, PoisonError};

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Media::MediaFoundation::{IMFDXGIDeviceManager, MFCreateDXGIDeviceManager};
use windows::core::{Error, Interface, Result};

use crate::Libre;

pub(crate) struct Grafica {
    pub dispositivo: ID3D11Device,
    contexto: ID3D11DeviceContext,
    pub gestor: IMFDXGIDeviceManager,
    texturas: Option<(u32, u32, ID3D11Texture2D, ID3D11Texture2D)>,
}

impl Grafica {
    /// Todos los vídeos comparten dispositivo: uno por vídeo gastaría mucha memoria.
    pub fn nueva() -> Result<Self> {
        static COMUN: Mutex<Option<Libre<Grafica>>> = Mutex::new(None);
        let mut comun = COMUN.lock().unwrap_or_else(PoisonError::into_inner);
        // Puede perderse al actualizar el controlador de la tarjeta gráfica.
        let vale = comun
            .as_ref()
            .is_some_and(|g| unsafe { g.0.dispositivo.GetDeviceRemovedReason() }.is_ok());
        if !vale {
            *comun = Some(Libre(Self::crear()?));
        }
        let Some(Libre(comun)) = &*comun else {
            return Err(Error::empty());
        };
        Ok(Self {
            dispositivo: comun.dispositivo.clone(),
            contexto: comun.contexto.clone(),
            gestor: comun.gestor.clone(),
            texturas: None,
        })
    }

    fn crear() -> Result<Self> {
        let mut dispositivo = None;
        let mut contexto = None;
        let mut resultado = Err(Error::empty());
        for tipo in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            for video in [D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_CREATE_DEVICE_FLAG(0)] {
                resultado = unsafe {
                    D3D11CreateDevice(
                        None,
                        tipo,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT | video,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut dispositivo),
                        None,
                        Some(&mut contexto),
                    )
                };
                if resultado.is_ok() {
                    break;
                }
            }
            if resultado.is_ok() {
                break;
            }
        }
        resultado?;
        let (Some(dispositivo), Some(contexto)) = (dispositivo, contexto) else {
            return Err(Error::empty());
        };
        unsafe {
            // El descodificador de Windows usa el dispositivo desde sus propios hilos.
            let _ = contexto.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let mut ficha = 0;
            let mut gestor = None;
            MFCreateDXGIDeviceManager(&mut ficha, &mut gestor)?;
            let gestor = gestor.ok_or_else(Error::empty)?;
            gestor.ResetDevice(&dispositivo, ficha)?;
            Ok(Self {
                dispositivo,
                contexto,
                gestor,
                texturas: None,
            })
        }
    }

    fn textura(&self, ancho: u32, alto: u32, lectura: bool) -> Result<ID3D11Texture2D> {
        let descripcion = D3D11_TEXTURE2D_DESC {
            Width: ancho,
            Height: alto,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: if lectura {
                D3D11_USAGE_STAGING
            } else {
                D3D11_USAGE_DEFAULT
            },
            BindFlags: if lectura {
                0
            } else {
                D3D11_BIND_RENDER_TARGET.0 as u32
            },
            CPUAccessFlags: if lectura {
                D3D11_CPU_ACCESS_READ.0 as u32
            } else {
                0
            },
            MiscFlags: 0,
        };
        let mut textura = None;
        unsafe {
            self.dispositivo
                .CreateTexture2D(&descripcion, None, Some(&mut textura))?
        };
        textura.ok_or_else(Error::empty)
    }

    /// `pintar` deja el fotograma en la textura; se devuelve como BGRA.
    pub fn recoger(
        &mut self,
        ancho: u32,
        alto: u32,
        pintar: impl FnOnce(&ID3D11Texture2D) -> Result<()>,
    ) -> Result<Vec<u8>> {
        if !matches!(&self.texturas, Some((a, b, ..)) if (*a, *b) == (ancho, alto)) {
            self.texturas = Some((
                ancho,
                alto,
                self.textura(ancho, alto, false)?,
                self.textura(ancho, alto, true)?,
            ));
        }
        let Some((_, _, destino, lectura)) = &self.texturas else {
            return Err(Error::empty());
        };
        pintar(destino)?;
        let fila = ancho as usize * 4;
        let mut datos = Vec::with_capacity(fila * alto as usize);
        unsafe {
            self.contexto.CopyResource(lectura, destino);
            let mut mapa = D3D11_MAPPED_SUBRESOURCE::default();
            self.contexto
                .Map(lectura, 0, D3D11_MAP_READ, 0, Some(&mut mapa))?;
            for y in 0..alto as usize {
                // SAFETY: Direct3D garantiza `alto` filas de `RowPitch` bytes, y cada
                // una tiene al menos `ancho` píxeles de 4 bytes.
                let origen = (mapa.pData as *const u8).add(y * mapa.RowPitch as usize);
                datos.extend_from_slice(std::slice::from_raw_parts(origen, fila));
            }
            self.contexto.Unmap(lectura, 0);
        }
        // El vídeo es opaco: Windows deja el canal alfa sin rellenar.
        for pixel in datos.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
        Ok(datos)
    }
}
