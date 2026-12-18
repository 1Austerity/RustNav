//! Fondo de la pestaña nueva: una carta náutica inventada, con sus curvas de
//! profundidad y su costa. Se genera en este equipo, sin descargar nada.

use std::sync::mpsc::{Receiver, channel};

use egui::{Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions, Ui, pos2, vec2};

use super::tema::Paleta;

const ANCHO: usize = 1600;
const ALTO: usize = 1000;
/// Franjas de profundidad entre la costa y el fondo más hondo.
const FRANJAS: f32 = 9.0;
/// Por encima de esta altura hay tierra.
const COSTA: f32 = 0.63;

#[derive(Default)]
pub struct Fondo {
    clave: Option<(u64, Color32, Color32)>,
    llegada: Option<Receiver<ColorImage>>,
    textura: Option<TextureHandle>,
}

impl Fondo {
    /// Pinta la carta cubriendo `zona`. La primera vez la calcula en segundo plano.
    pub fn pintar(&mut self, ui: &Ui, zona: Rect, p: &Paleta, semilla: u64) {
        let clave = (semilla, p.fondo, p.acento);
        if self.clave != Some(clave) {
            self.clave = Some(clave);
            let (envio, llegada) = channel();
            self.llegada = Some(llegada);
            let p = *p;
            std::thread::spawn(move || {
                // Si la ventana ya no existe, nadie espera el resultado.
                let _ = envio.send(generar(semilla, &p));
            });
        }
        if let Some(llegada) = &self.llegada {
            if let Ok(imagen) = llegada.try_recv() {
                self.textura = Some(ui.ctx().load_texture("carta", imagen, TextureOptions::LINEAR));
                self.llegada = None;
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(30));
            }
        }
        let visible = ui.ctx().animate_bool_with_time(
            ui.id().with("carta"),
            self.llegada.is_none(),
            0.25,
        );
        let Some(textura) = &self.textura else {
            return;
        };
        // Cubre la zona sin deformarse y centrada.
        let escala = (zona.width() / ANCHO as f32).max(zona.height() / ALTO as f32);
        let parte = vec2(
            zona.width() / (ANCHO as f32 * escala),
            zona.height() / (ALTO as f32 * escala),
        );
        ui.painter().image(
            textura.id(),
            zona,
            Rect::from_center_size(pos2(0.5, 0.5), parte),
            Color32::WHITE.gamma_multiply(visible),
        );
    }
}

/// Valor seudoaleatorio de 0 a 1 para un punto de la rejilla.
fn azar(x: i32, y: i32, semilla: u64) -> f32 {
    let mut n = semilla
        ^ (x as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u32 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    n = (n ^ (n >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((n ^ (n >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

fn ruido(x: f32, y: f32, semilla: u64) -> f32 {
    let (cx, cy) = (x.floor(), y.floor());
    // Suavizado de quinto grado: sin él, las curvas muestran la rejilla.
    let suave = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (tx, ty) = (suave(x - cx), suave(y - cy));
    let (ix, iy) = (cx as i32, cy as i32);
    let arriba = egui::lerp(azar(ix, iy, semilla)..=azar(ix + 1, iy, semilla), tx);
    let abajo = egui::lerp(azar(ix, iy + 1, semilla)..=azar(ix + 1, iy + 1, semilla), tx);
    egui::lerp(arriba..=abajo, ty)
}

fn altura(x: f32, y: f32, semilla: u64) -> f32 {
    // Se deforma el terreno con otro ruido: da costas con entrantes, no manchas.
    let dx = ruido(x * 1.3 + 7.0, y * 1.3, semilla ^ 1) - 0.5;
    let dy = ruido(x * 1.3, y * 1.3 + 7.0, semilla ^ 2) - 0.5;
    let (x, y) = (x + dx * 1.1, y + dy * 1.1);
    let (mut total, mut peso, mut amplitud, mut escala) = (0.0, 0.0, 1.0, 1.0);
    for octava in 0..4u64 {
        total += ruido(x * escala, y * escala, semilla.wrapping_add(octava * 31)) * amplitud;
        peso += amplitud;
        amplitud *= 0.42;
        escala *= 2.1;
    }
    total / peso
}

fn generar(semilla: u64, p: &Paleta) -> ColorImage {
    let ancho = ANCHO + 1;
    let mut alturas = Vec::with_capacity(ancho * (ALTO + 1));
    for y in 0..=ALTO {
        for x in 0..ancho {
            alturas.push(altura(x as f32 / 330.0, y as f32 / 330.0, semilla));
        }
    }

    let (hondo, orilla, fuerza) = if p.oscuro {
        (0.015, 0.17, 0.30)
    } else {
        (0.02, 0.24, 0.34)
    };
    let tierra = p.fondo.lerp_to_gamma(if p.oscuro { p.texto } else { p.tenue }, 0.10);
    let mut pixeles = Vec::with_capacity(ANCHO * ALTO);
    for y in 0..ALTO {
        for x in 0..ANCHO {
            let i = y * ancho + x;
            let h = alturas[i];
            let pendiente =
                ((alturas[i + 1] - h).powi(2) + (alturas[i + ancho] - h).powi(2)).sqrt().max(1e-6);
            let costa = ((h - COSTA).abs() / pendiente).min(10.0);
            let mut color = if h >= COSTA {
                tierra
            } else {
                // 0 en el fondo más hondo, 1 junto a la costa.
                let nivel = (h / COSTA).clamp(0.0, 1.0).powf(1.5) * FRANJAS;
                let franja = nivel.floor() / FRANJAS;
                let agua = p
                    .fondo
                    .lerp_to_gamma(p.acento, egui::lerp(hondo..=orilla, franja));
                // Distancia en píxeles a la curva más cercana.
                let cerca = nivel.round();
                let altura_curva = COSTA * (cerca / FRANJAS).powf(1.0 / 1.5);
                let distancia = (h - altura_curva).abs() / pendiente;
                let linea = (1.1 - distancia).clamp(0.0, 1.0);
                agua.lerp_to_gamma(p.acento, linea * fuerza * 0.55)
            };
            let linea_costa = (1.8 - costa).clamp(0.0, 1.0);
            color = color.lerp_to_gamma(p.acento, linea_costa * fuerza * 1.7);
            pixeles.push(color);
        }
    }
    ColorImage::new([ANCHO, ALTO], pixeles)
}

/// El dibujo del día: cambia cada jornada y con el botón «Otro fondo».
pub fn semilla_de_hoy(cambios: u64) -> u64 {
    use chrono::Datelike;
    let dia = chrono::Local::now().date_naive().num_days_from_ce();
    (dia as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(cambios.wrapping_mul(7919))
}

/// El mismo logotipo del ejecutable, dentro de la interfaz.
pub fn logotipo(ui: &Ui, centro: Pos2, lado: f32, textura: &mut Option<TextureHandle>) {
    let textura = textura.get_or_insert_with(|| {
        let pixeles = crate::logo::pixeles(128);
        ui.ctx().load_texture(
            "logotipo",
            ColorImage::from_rgba_unmultiplied([128, 128], &pixeles),
            TextureOptions::LINEAR,
        )
    });
    ui.painter().image(
        textura.id(),
        Rect::from_center_size(centro, vec2(lado, lado)),
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}
