//! Iconos de los sitios visitados, guardados para accesos directos, marcadores e historial.

use std::collections::HashMap;
use std::path::PathBuf;

use egui::{ColorImage, TextureHandle, TextureOptions};

use crate::almacen::Almacen;

#[derive(Default)]
pub struct Iconos {
    /// `None`: ya se buscó en disco y no hay.
    cargados: HashMap<String, Option<TextureHandle>>,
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
    ) -> Option<TextureHandle> {
        let sitio = crate::direccion::sitio(url)?;
        if let Some(conocido) = self.cargados.get(&sitio) {
            return conocido.clone();
        }
        let textura = image::open(ruta(almacen, &sitio)).ok().map(|imagen| {
            let imagen = imagen.to_rgba8();
            let medida = [imagen.width() as usize, imagen.height() as usize];
            let imagen = ColorImage::from_rgba_unmultiplied(medida, imagen.as_raw());
            ctx.load_texture(format!("sitio-{sitio}"), imagen, TextureOptions::LINEAR)
        });
        self.cargados.insert(sitio, textura.clone());
        textura
    }

    pub fn guardar(
        &mut self,
        ctx: &egui::Context,
        almacen: &Almacen,
        sitio: &str,
        imagen: &ColorImage,
    ) {
        let textura = ctx.load_texture(
            format!("sitio-{sitio}"),
            imagen.clone(),
            TextureOptions::LINEAR,
        );
        self.cargados.insert(sitio.to_owned(), Some(textura));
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
