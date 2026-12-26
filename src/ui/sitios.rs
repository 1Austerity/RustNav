//! Iconos de los sitios visitados, guardados para accesos directos, marcadores e historial.

use std::collections::HashMap;
use std::path::PathBuf;

use egui::{ColorImage, TextureHandle, TextureOptions};

use crate::almacen::Almacen;

/// Icono de una web, ya en la tarjeta gráfica.
#[derive(Clone)]
pub struct IconoSitio {
    pub textura: TextureHandle,
    /// Casi negro: sobre un fondo oscuro no se vería sin algo claro detrás.
    pub oscuro: bool,
}

impl IconoSitio {
    pub fn nuevo(ctx: &egui::Context, nombre: String, imagen: ColorImage) -> Self {
        Self {
            oscuro: es_oscuro(&imagen),
            textura: ctx.load_texture(nombre, imagen, TextureOptions::LINEAR),
        }
    }
}

/// Mira solo lo que se ve: lo transparente no cuenta.
fn es_oscuro(imagen: &ColorImage) -> bool {
    let (mut luz, mut peso) = (0.0, 0.0);
    for pixel in &imagen.pixels {
        // Los colores ya vienen multiplicados por la opacidad.
        luz += 0.3 * pixel.r() as f32 + 0.59 * pixel.g() as f32 + 0.11 * pixel.b() as f32;
        peso += pixel.a() as f32;
    }
    peso > 0.0 && luz / peso < 0.28
}

#[derive(Default)]
pub struct Iconos {
    /// `None`: ya se buscó en disco y no hay.
    cargados: HashMap<String, Option<IconoSitio>>,
}

fn ruta(almacen: &Almacen, sitio: &str) -> PathBuf {
    let nombre: String = sitio
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();
    almacen.carpeta_iconos().join(format!("{nombre}.png"))
}

impl Iconos {
    pub fn de(
        &mut self,
        ctx: &egui::Context,
        almacen: &Almacen,
        url: &str,
    ) -> Option<IconoSitio> {
        let sitio = crate::direccion::sitio(url)?;
        if let Some(conocido) = self.cargados.get(&sitio) {
            return conocido.clone();
        }
        let icono = image::open(ruta(almacen, &sitio)).ok().map(|imagen| {
            let imagen = imagen.to_rgba8();
            let medida = [imagen.width() as usize, imagen.height() as usize];
            let imagen = ColorImage::from_rgba_unmultiplied(medida, imagen.as_raw());
            IconoSitio::nuevo(ctx, format!("sitio-{sitio}"), imagen)
        });
        self.cargados.insert(sitio, icono.clone());
        icono
    }

    pub fn guardar(
        &mut self,
        ctx: &egui::Context,
        almacen: &Almacen,
        sitio: &str,
        imagen: &ColorImage,
    ) {
        let icono = IconoSitio::nuevo(ctx, format!("sitio-{sitio}"), imagen.clone());
        self.cargados.insert(sitio.to_owned(), Some(icono));
        if almacen.privado {
            return;
        }
        let datos: Vec<u8> = imagen
            .pixels
            .iter()
            .flat_map(|c| c.to_srgba_unmultiplied())
            .collect();
        let guardado = std::fs::create_dir_all(almacen.carpeta_iconos()).is_ok()
            && image::save_buffer(
                ruta(almacen, sitio),
                &datos,
                imagen.size[0] as u32,
                imagen.size[1] as u32,
                image::ColorType::Rgba8,
            )
            .is_ok();
        if !guardado {
            log::warn!("No se pudo guardar el icono de {sitio}");
        }
    }

    pub fn vaciar(&mut self) {
        self.cargados.clear();
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use egui::Color32;

    #[test]
    fn reconoce_los_iconos_que_no_se_verian() {
        let icono = |color: Color32| {
            // La mitad, transparente, como en casi todos los logotipos.
            let mut imagen = ColorImage::filled([4, 4], Color32::TRANSPARENT);
            imagen.pixels[..8].fill(color);
            es_oscuro(&imagen)
        };
        assert!(icono(Color32::from_rgb(31, 35, 40)));
        assert!(!icono(Color32::from_rgb(255, 69, 0)));
        assert!(!icono(Color32::WHITE));
        assert!(!icono(Color32::TRANSPARENT));
    }
}
