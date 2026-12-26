//! Colores, tipografías y estilo de la interfaz.
//!
//! La ventana es un casco de color profundo y la página, una hoja clara apoyada en él. Cada
//! tema parte de un tono y tiñe con él el casco entero, no solo los detalles.

use std::sync::Arc;
use std::time::Duration;

use egui::epaint::text::VariationCoords;
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Shadow, Stroke,
};

use crate::pestana::Contenido;

pub struct TemaColor {
    pub nombre: &'static str,
    tono: f32,
    /// Cuánto tiñe el tono las superficies; 0 es gris puro.
    tinte: f32,
    acento_oscuro: Color32,
    acento_claro: Color32,
}

pub const TEMAS: [TemaColor; 6] = [
    TemaColor {
        nombre: "Marea",
        tono: 200.0,
        tinte: 1.0,
        acento_oscuro: Color32::from_rgb(112, 200, 226),
        acento_claro: Color32::from_rgb(10, 104, 132),
    },
    TemaColor {
        nombre: "Índigo",
        tono: 232.0,
        tinte: 1.0,
        acento_oscuro: Color32::from_rgb(154, 174, 255),
        acento_claro: Color32::from_rgb(62, 80, 190),
    },
    TemaColor {
        nombre: "Baliza",
        tono: 326.0,
        tinte: 0.8,
        acento_oscuro: Color32::from_rgb(245, 148, 200),
        acento_claro: Color32::from_rgb(168, 36, 112),
    },
    TemaColor {
        nombre: "Coral",
        tono: 8.0,
        tinte: 0.7,
        acento_oscuro: Color32::from_rgb(255, 158, 142),
        acento_claro: Color32::from_rgb(170, 50, 38),
    },
    TemaColor {
        nombre: "Bosque",
        tono: 152.0,
        tinte: 0.9,
        acento_oscuro: Color32::from_rgb(122, 212, 166),
        acento_claro: Color32::from_rgb(18, 110, 70),
    },
    TemaColor {
        nombre: "Grafito",
        tono: 220.0,
        tinte: 0.12,
        acento_oscuro: Color32::from_rgb(206, 211, 220),
        acento_claro: Color32::from_rgb(66, 72, 84),
    },
];

/// Las ventanas privadas usan siempre este tono, para reconocerlas de un vistazo.
const TEMA_PRIVADO: TemaColor = TemaColor {
    nombre: "Privado",
    tono: 272.0,
    tinte: 1.15,
    acento_oscuro: Color32::from_rgb(203, 168, 255),
    acento_claro: Color32::from_rgb(112, 62, 188),
};

const PELIGRO_CLARO: Color32 = Color32::from_rgb(255, 144, 138);
/// Sobre el agua de la carta, que en los tonos verdes es más luminosa.
const PELIGRO_MARCO: Color32 = Color32::from_rgb(255, 166, 159);

/// Amarillo de las luces de una carta náutica: solo para marcadores.
pub const FARO: Color32 = Color32::from_rgb(244, 190, 72);

#[derive(Clone, Copy)]
pub struct Paleta {
    pub oscuro: bool,
    /// Lo que hay detrás de los controles: el casco de la ventana o, en la hoja, la hoja.
    pub marco: Color32,
    /// Agua de la carta de la pestaña nueva, un paso más clara que el casco.
    pub mar: Color32,
    /// La hoja de la pestaña activa cuando muestra una web.
    pub elevada: Color32,
    /// Fondo de las páginas internas.
    pub fondo: Color32,
    /// Menús y paneles flotantes.
    pub panel: Color32,
    pub texto: Color32,
    pub tenue: Color32,
    pub borde: Color32,
    pub resalte: Color32,
    pub acento: Color32,
    /// Texto sobre el color de acento.
    pub sobre_acento: Color32,
    pub peligro: Color32,
    /// Texto y acento sobre el casco, que es oscuro también en el tema claro.
    texto_marco: Color32,
    tenue_marco: Color32,
    borde_marco: Color32,
    acento_marco: Color32,
    sobre_acento_marco: Color32,
}

/// Tono en grados; saturación y luminosidad de 0 a 1.
fn hsl(tono: f32, saturacion: f32, luz: f32) -> Color32 {
    let s = saturacion.clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * luz - 1.0).abs()) * s;
    let canal = |desfase: f32| {
        let t = ((tono + desfase).rem_euclid(360.0) / 60.0 - 3.0).abs() - 1.0;
        ((luz - c / 2.0 + c * t.clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    Color32::from_rgb(canal(0.0), canal(240.0), canal(120.0))
}

impl Paleta {
    pub fn nueva(oscuro: bool, tema: usize, privado: bool) -> Self {
        let tema = if privado {
            &TEMA_PRIVADO
        } else {
            &TEMAS[tema.min(TEMAS.len() - 1)]
        };
        let c = |saturacion: f32, luz: f32| hsl(tema.tono, saturacion * tema.tinte, luz);
        let texto_marco = c(0.35, 0.96);
        let tenue_marco = c(0.24, 0.76);
        let acento_marco = tema.acento_oscuro;
        let sobre_acento_marco = c(0.45, 0.10);
        if oscuro {
            Self {
                oscuro,
                marco: c(0.42, 0.075),
                mar: c(0.42, 0.125),
                elevada: c(0.20, 0.205),
                fondo: c(0.24, 0.135),
                panel: c(0.21, 0.17),
                texto: c(0.20, 0.94),
                tenue: c(0.13, 0.68),
                borde: c(0.18, 0.25),
                resalte: Color32::from_white_alpha(20),
                acento: tema.acento_oscuro,
                sobre_acento: c(0.45, 0.10),
                peligro: PELIGRO_CLARO,
                texto_marco,
                tenue_marco,
                borde_marco: c(0.30, 0.20),
                acento_marco,
                sobre_acento_marco,
            }
        } else {
            Self {
                oscuro,
                marco: c(0.56, 0.17),
                mar: c(0.52, 0.225),
                elevada: Color32::WHITE,
                fondo: c(0.40, 0.982),
                panel: Color32::WHITE,
                texto: c(0.40, 0.13),
                tenue: c(0.15, 0.36),
                borde: c(0.24, 0.83),
                resalte: Color32::from_black_alpha(15),
                acento: tema.acento_claro,
                sobre_acento: Color32::WHITE,
                peligro: Color32::from_rgb(176, 28, 32),
                texto_marco,
                tenue_marco,
                borde_marco: c(0.38, 0.31),
                acento_marco,
                sobre_acento_marco,
            }
        }
    }

    /// Los mismos papeles para lo que se dibuja sobre el casco.
    pub fn sobre_marco(&self) -> Self {
        Self {
            oscuro: true,
            texto: self.texto_marco,
            tenue: self.tenue_marco,
            borde: self.borde_marco,
            resalte: Color32::from_white_alpha(26),
            acento: self.acento_marco,
            sobre_acento: self.sobre_acento_marco,
            peligro: PELIGRO_MARCO,
            ..*self
        }
    }

    /// Para los controles de la hoja, que tiene el color de lo que enseña y se funde con ello.
    pub fn hoja(&self, contenido: &Contenido) -> Self {
        match contenido {
            Contenido::Inicio => Self { marco: self.mar, ..self.sobre_marco() },
            Contenido::Web => Self { marco: self.elevada, ..*self },
            _ => Self { marco: self.fondo, ..*self },
        }
    }

    pub fn sombra(&self) -> Shadow {
        Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(if self.oscuro { 110 } else { 45 }),
        }
    }
}

/// Segoe UI Variable en seminegrita: títulos y lo que debe destacar.
pub fn semi(tamano: f32) -> FontId {
    FontId::new(tamano, FontFamily::Name("semi".into()))
}

/// Bahnschrift, la letra de las señales: títulos de página y cifras.
pub fn rotulo(tamano: f32) -> FontId {
    FontId::new(tamano, FontFamily::Name("rotulo".into()))
}

/// Sin ratón ni teclado durante este tiempo, el cursor de texto se queda fijo, como en Windows:
/// cada parpadeo repinta la ventana entera.
const DEJA_DE_PARPADEAR: Duration = Duration::from_secs(5);

pub fn aplicar(ctx: &egui::Context, p: &Paleta, sin_tocar: Duration) {
    ctx.set_theme(if p.oscuro {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.global_style_mut(|estilo| {
        let mut v = if p.oscuro {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.override_text_color = Some(p.texto);
        v.panel_fill = p.fondo;
        v.window_fill = p.panel;
        v.window_stroke = Stroke::new(1.0_f32, p.borde);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_shadow = p.sombra();
        v.popup_shadow = p.sombra();
        v.extreme_bg_color = p.fondo;
        v.text_edit_bg_color = Some(p.fondo);
        v.faint_bg_color = p.resalte;
        v.hyperlink_color = p.acento;
        v.selection.bg_fill = p.acento.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0_f32, p.acento);
        v.text_cursor.stroke = Stroke::new(1.5_f32, p.acento);
        v.text_cursor.blink = sin_tocar < DEJA_DE_PARPADEAR;
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
            &mut v.widgets.noninteractive,
        ] {
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.borde);
        v.widgets.inactive.weak_bg_fill = p.resalte;
        v.widgets.inactive.bg_fill = p.borde;
        // Solo lo usan los campos de texto y las casillas: sin él no se distinguen.
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.borde);
        v.widgets.hovered.weak_bg_fill = p.acento.gamma_multiply(0.20);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.tenue.gamma_multiply(0.6));
        v.widgets.active.weak_bg_fill = p.acento.gamma_multiply(0.32);
        v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.acento);
        v.widgets.open.weak_bg_fill = p.acento.gamma_multiply(0.20);
        v.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.acento);
        estilo.visuals = v;
        estilo.spacing.item_spacing = egui::vec2(8.0, 6.0);
        estilo.spacing.button_padding = egui::vec2(12.0, 6.0);
        estilo.spacing.interact_size.y = 30.0;
        estilo.spacing.menu_margin = egui::Margin::same(6);
        estilo.always_scroll_the_only_direction = true;
        estilo.interaction.selectable_labels = false;
        estilo.interaction.tooltip_delay = 0.45;
        for (nombre, fuente) in estilo.text_styles.iter_mut() {
            match nombre {
                egui::TextStyle::Small => fuente.size = 12.0,
                egui::TextStyle::Heading => *fuente = rotulo(30.0),
                egui::TextStyle::Monospace => fuente.size = 13.0,
                _ => fuente.size = 14.0,
            }
        }
    });
}

/// Tipografías que trae Windows. Si falta alguna, quedan las incluidas en egui.
pub fn cargar_fuentes(ctx: &egui::Context) {
    let mut fuentes = FontDefinitions::default();
    let carpeta = std::path::PathBuf::from(
        std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("Fonts");

    // Segoe UI queda baja respecto a los iconos: se sube para que compartan centro.
    let mut cargar = |nombre: &str, archivos: &[&str], peso: Option<f32>| -> Option<String> {
        let datos = archivos
            .iter()
            .find_map(|a| std::fs::read(carpeta.join(a)).ok())?;
        let mut fuente = FontData::from_owned(datos);
        if let Some(peso) = peso {
            let y_offset_factor = if nombre == "rotulo" { 0.13 } else { -0.07 };
            fuente = fuente.tweak(FontTweak {
                coords: VariationCoords::new([(b"wght", peso)]),
                y_offset_factor,
                ..Default::default()
            });
        }
        fuentes.font_data.insert(nombre.to_owned(), Arc::new(fuente));
        Some(nombre.to_owned())
    };
    let normal = cargar("normal", &["SegUIVar.ttf", "segoeui.ttf"], Some(400.0));
    let semi = cargar("semi", &["SegUIVar.ttf", "seguisb.ttf"], Some(600.0));
    let rotulo = cargar("rotulo", &["bahnschrift.ttf"], Some(500.0));
    let iconos = cargar("iconos", &["SegoeIcons.ttf", "segmdl2.ttf"], None);
    let simbolos = cargar("simbolos", &["seguisym.ttf"], None);
    let asiatica = cargar("asiatica", &["msyh.ttc"], None);

    let respaldo = fuentes
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let familia = |principal: Option<String>| -> Vec<String> {
        principal
            .into_iter()
            .chain(normal.clone())
            .chain(respaldo.clone())
            .chain(simbolos.clone())
            .chain(asiatica.clone())
            .collect()
    };
    let familias = [
        (FontFamily::Proportional, familia(None)),
        (FontFamily::Name("semi".into()), familia(semi)),
        (FontFamily::Name("rotulo".into()), familia(rotulo)),
        (FontFamily::Name("iconos".into()), familia(iconos)),
    ];
    fuentes.families.extend(familias);
    ctx.set_fonts(fuentes);
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn contraste(a: Color32, b: Color32) -> f32 {
        let luz = |c: Color32| {
            let l = egui::Rgba::from(c);
            0.2126 * l.r() + 0.7152 * l.g() + 0.0722 * l.b() + 0.05
        };
        let (a, b) = (luz(a), luz(b));
        a.max(b) / a.min(b)
    }

    /// Cuándo quiere egui volver a pintar un campo que tiene el teclado.
    fn proximo_repintado(sin_tocar: Duration) -> Duration {
        let ctx = egui::Context::default();
        let paleta = Paleta::nueva(false, 0, false);
        let mut espera = Duration::ZERO;
        // Los primeros fotogramas se piden enseguida, hasta que todo queda en su sitio.
        for _ in 0..5 {
            let entrada = egui::RawInput { focused: true, ..Default::default() };
            let salida = ctx.run_ui(entrada, |ui| {
                aplicar(ui.ctx(), &paleta, sin_tocar);
                ui.text_edit_singleline(&mut String::new()).request_focus();
            });
            espera = salida.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        espera
    }

    #[test]
    fn el_cursor_de_texto_deja_de_repintar() {
        assert!(proximo_repintado(Duration::ZERO) <= Duration::from_secs(1));
        assert!(proximo_repintado(DEJA_DE_PARPADEAR) > Duration::from_secs(3600));
    }

    #[test]
    fn todos_los_temas_se_leen() {
        for oscuro in [true, false] {
            for (tema, privado) in (0..TEMAS.len()).map(|i| (i, false)).chain([(0, true)]) {
                let p = Paleta::nueva(oscuro, tema, privado);
                let nombre = TEMAS[tema].nombre;
                let m = p.sobre_marco();
                for (p, fondos) in [
                    (&p, [p.elevada, p.fondo, p.panel]),
                    (&m, [p.marco, p.mar, p.mar]),
                ] {
                    for fondo in fondos {
                        for (color, minimo) in [
                            (p.texto, 7.0),
                            (p.tenue, 4.5),
                            (p.acento, 4.5),
                            (p.peligro, 4.5),
                        ] {
                            let c = contraste(color, fondo);
                            assert!(c >= minimo, "{nombre} (oscuro: {oscuro}): {c:.2} < {minimo}");
                        }
                    }
                    assert!(contraste(p.sobre_acento, p.acento) >= 4.5, "{nombre}");
                }
            }
        }
    }
}
