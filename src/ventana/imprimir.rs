//! La impresión de la página que se está viendo.
//!
//! El motor la reparte en hojas y la deja quieta (`printing.rs` de `servo-script`); aquí se le
//! da a la superficie donde se dibuja el tamaño del papel, se captura hoja a hoja y se manda a
//! la impresora. Mientras tanto, la interfaz tapa la página.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use euclid::Scale;
use servo::{
    DeviceIndependentPixel, DevicePixel, PipelineId, PrintCommand, PrintLayout, PrintSettings, RenderingContext,
    ViewportDetails, WebView, WebViewId,
};
use winit::dpi::PhysicalSize;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::{Nucleo, Respuesta, Ventana};
use crate::impresora::{Hoja, ImagenDeHoja, Rotulos, Suceso, Trabajo};
use crate::pestana::Contenido;
use crate::ui::AvanceImpresion;

/// Lo que se espera a imágenes y letras que no terminan de llegar.
const PACIENCIA: Duration = Duration::from_secs(10);
/// Hojas capturadas que la impresora aún no ha aceptado: cada una son decenas de megas.
const EN_COLA: usize = 2;
/// Una página más ancha que el papel se encoge, pero no hasta que no se pueda leer.
const ENSANCHE_MAXIMO: f32 = 2.0;

pub(super) struct Impresion {
    vista: WebView,
    escala_de_pantalla: Scale<f32, DeviceIndependentPixel, DevicePixel>,
    /// El marco que pidió imprimirse, si no es la página entera.
    documento: Option<PipelineId>,
    trabajo: Trabajo,
    fase: Fase,
    /// Lo que las páginas han pedido imprimir mientras la impresora terminaba con esto.
    despues: VecDeque<(WebViewId, PipelineId)>,
}

enum Fase {
    Eligiendo,
    /// El motor reparte la página en hojas.
    Repartiendo(Montaje),
    Capturando {
        montaje: Montaje,
        /// Las hojas que se imprimen: número, y dónde empieza y acaba cada una.
        hojas: Vec<(usize, f32, f32)>,
        total: usize,
        pedidas: usize,
        hechas: usize,
        capturando: bool,
    },
    /// La página ya está como antes; la impresora sigue con lo suyo.
    Enviando,
}

#[derive(Clone)]
struct Montaje {
    hoja: Hoja,
    rangos: Vec<(usize, usize)>,
    /// Lo que mide la hoja para la página, en píxeles CSS.
    css: (f32, f32),
    /// Lo que medía la superficie.
    antes: PhysicalSize<u32>,
    zoom_tactil: f32,
    desde: Instant,
    ya_no_espera: bool,
}

impl Ventana {
    /// Empieza a imprimir la página activa, o solo uno de sus marcos.
    pub(super) fn imprimir(&mut self, nucleo: &Nucleo, documento: Option<PipelineId>) {
        if let Some(impresion) = &self.impresion {
            if matches!(impresion.fase, Fase::Enviando) {
                self.estado.avisar("La impresora todavía está con lo anterior");
            }
            return;
        }
        let pestana = self.pestana();
        let Some(vista) = pestana
            .vista
            .clone()
            .filter(|_| pestana.contenido == Contenido::Web)
        else {
            self.estado.avisar("Abre una página web para imprimirla");
            return;
        };
        let Ok(RawWindowHandle::Win32(manilla)) =
            self.ventana.window_handle().map(|m| m.as_raw())
        else {
            return;
        };
        let nombre = if pestana.titulo.is_empty() {
            pestana.url.clone()
        } else {
            pestana.titulo.clone()
        };
        let rotulos = nucleo
            .almacen
            .ajustes
            .imprimir_encabezado
            .then(|| Rotulos {
                titulo: pestana.titulo.clone(),
                direccion: pestana.url.clone(),
                fecha: chrono::Local::now().format("%d/%m/%Y %H:%M").to_string(),
            });
        let proxy = Mutex::new(nucleo.proxy.clone());
        let avisar = move || {
            if let Ok(proxy) = proxy.lock() {
                let _ = proxy.send_event(super::Evento::Despertar);
            }
        };
        self.impresion = Some(Impresion {
            vista,
            escala_de_pantalla: Scale::new(self.ventana.scale_factor() as f32),
            documento,
            trabajo: Trabajo::nuevo(manilla.hwnd.get(), nombre, rotulos, Arc::new(avisar)),
            fase: Fase::Eligiendo,
            despues: VecDeque::new(),
        });
    }

    /// Una página llama a `window.print()`.
    pub(super) fn imprimir_a_peticion(
        &mut self,
        nucleo: &Nucleo,
        vista: WebViewId,
        documento: PipelineId,
    ) {
        let Some(i) = self.indice_vista(vista) else {
            return;
        };
        // Muchas páginas lo hacen al cargarse, así que no necesita un clic; volver a pedirlo después
        // de que el usuario haya dicho que no, sí.
        let puede = self.delegado.consumir_gesto(vista) || !self.pestanas[i].no_quiso_imprimir;
        if i == self.activa && puede {
            match &mut self.impresion {
                None => self.imprimir(nucleo, Some(documento)),
                // Para la página, lo anterior ya está impreso.
                Some(Impresion {
                    fase: Fase::Enviando,
                    despues,
                    ..
                }) => {
                    despues.push_back((vista, documento));
                    return;
                },
                Some(_) => {},
            }
        }
        if self.impresion.as_ref().is_none_or(|t| t.vista.id() != vista) {
            self.no_se_imprime(vista);
        }
    }

    /// La impresora ha terminado: le toca a lo que se pidió entretanto.
    fn imprimir_lo_siguiente(
        &mut self,
        nucleo: &Nucleo,
        mut despues: VecDeque<(WebViewId, PipelineId)>,
    ) {
        while let Some((vista, documento)) = despues.pop_front() {
            if self.indice_vista(vista) == Some(self.activa) {
                self.imprimir(nucleo, Some(documento));
                if let Some(impresion) = &mut self.impresion {
                    impresion.despues = despues;
                    return;
                }
            }
            self.no_se_imprime(vista);
        }
    }

    /// La página espera a que se imprima lo que ha pedido, y mientras no puede pedir otra cosa.
    fn no_se_imprime(&self, vista: WebViewId) {
        let pestana = self.indice_vista(vista).map(|i| &self.pestanas[i]);
        if let Some(vista) = pestana.and_then(|pestana| pestana.vista.as_ref()) {
            vista.print(PrintCommand::Finish);
        }
    }

    /// La página está en la superficie con el tamaño del papel, así que no se puede enseñar.
    pub(super) fn ocupada_imprimiendo(&self) -> bool {
        self.impresion.as_ref().is_some_and(|impresion| {
            matches!(
                impresion.fase,
                Fase::Repartiendo(_) | Fase::Capturando { .. }
            )
        })
    }

    pub(super) fn cancelar_impresion(&mut self) {
        // Al soltar el trabajo, la impresora lo descarta.
        if let Some(impresion) = self.impresion.take() {
            impresion.restaurar();
            for (vista, _) in impresion.despues {
                self.no_se_imprime(vista);
            }
        }
        self.estado.imprimiendo = None;
        self.ventana.request_redraw();
    }

    fn fallo_al_imprimir(&mut self, motivo: &str) {
        self.cancelar_impresion();
        self.estado.avisar(format!("No se ha impreso. {motivo}"));
    }

    /// Lo que cuenta la impresora y lo que tarda la página.
    pub(super) fn avanzar_impresion(&mut self, nucleo: &Nucleo) {
        // Otra pestaña no cabe en una superficie con el tamaño del papel.
        if self.ocupada_imprimiendo()
            && let Some(impresion) = &self.impresion
            && self.pestana().vista.as_ref().map(WebView::id) != Some(impresion.vista.id())
        {
            self.cancelar_impresion();
            return;
        }
        while let Some(suceso) = self.impresion.as_ref().and_then(|i| i.trabajo.suceso()) {
            match suceso {
                Suceso::Descartado => {
                    let pedida = self.impresion.as_ref().filter(|i| i.documento.is_some());
                    if let Some(i) = pedida.and_then(|i| self.indice_vista(i.vista.id())) {
                        self.pestanas[i].no_quiso_imprimir = true;
                    }
                    self.cancelar_impresion();
                },
                Suceso::Fallo(motivo) => self.fallo_al_imprimir(&motivo),
                Suceso::Elegida(hoja, rangos) => {
                    let superficie = self.delegado.lienzo.size();
                    let fondos = nucleo.almacen.ajustes.imprimir_fondos;
                    if let Some(impresion) = &mut self.impresion {
                        let zoom_tactil = impresion.vista.pinch_zoom();
                        impresion.fase = Fase::Repartiendo(Montaje {
                            hoja,
                            rangos,
                            css: hoja.css,
                            antes: superficie,
                            zoom_tactil,
                            desde: Instant::now(),
                            ya_no_espera: false,
                        });
                        impresion.repartir(fondos);
                    }
                },
                Suceso::HojaHecha => {
                    if let Some(Impresion {
                        fase: Fase::Capturando { hechas, .. },
                        ..
                    }) = &mut self.impresion
                    {
                        *hechas += 1;
                    }
                },
                Suceso::Terminado => {
                    let despues = self.impresion.take().map(|i| i.despues);
                    self.estado.avisar("Impresión enviada");
                    self.imprimir_lo_siguiente(nucleo, despues.unwrap_or_default());
                },
            }
            self.ventana.request_redraw();
        }
        self.pedir_hoja();

        if let Some(Impresion {
            vista,
            fase: Fase::Repartiendo(montaje) | Fase::Capturando { montaje, .. },
            ..
        }) = &mut self.impresion
        {
            // Minimizada no se redibuja, y sin dibujar no hay capturas.
            if self.minimizada {
                vista.paint();
            }
            if montaje.desde.elapsed() > PACIENCIA {
                if montaje.ya_no_espera {
                    self.fallo_al_imprimir("La página no termina de prepararse");
                    return;
                }
                montaje.ya_no_espera = true;
                montaje.desde = Instant::now();
                vista.print(PrintCommand::StopWaiting);
            }
        }
        self.estado.imprimiendo = self.impresion.as_ref().and_then(Impresion::avance);
    }

    /// El motor ya sabe dónde empieza cada hoja.
    pub(super) fn hojas_repartidas(
        &mut self,
        nucleo: &Nucleo,
        vista: WebViewId,
        reparto: PrintLayout,
    ) {
        let Some(impresion) = self.impresion.as_mut().filter(|i| i.vista.id() == vista) else {
            return;
        };
        let Fase::Repartiendo(montaje) = &mut impresion.fase else {
            return;
        };
        // Un reparto con las medidas anteriores.
        if (reparto.viewport.width - montaje.css.0).abs() > 0.5 {
            return;
        }
        let sobra = reparto.content.width / montaje.hoja.css.0;
        if reparto.content.width > montaje.css.0 + 1.0 && montaje.css == montaje.hoja.css {
            let ensanche = sobra.min(ENSANCHE_MAXIMO);
            montaje.css = (
                montaje.hoja.css.0 * ensanche,
                montaje.hoja.css.1 * ensanche,
            );
            montaje.desde = Instant::now();
            impresion.repartir(nucleo.almacen.ajustes.imprimir_fondos);
            return;
        }

        let alto = reparto.content.height;
        let total = reparto.sheets.len();
        let elegida = |numero: usize| {
            montaje.rangos.is_empty()
                || montaje
                    .rangos
                    .iter()
                    .any(|(desde, hasta)| (*desde..=*hasta).contains(&numero))
        };
        let hojas: Vec<_> = (0..total)
            .filter(|i| elegida(i + 1))
            .map(|i| {
                let desde = reparto.sheets[i];
                let hasta = reparto.sheets.get(i + 1).copied().unwrap_or(alto);
                (i + 1, desde, hasta)
            })
            .collect();
        if hojas.is_empty() {
            self.fallo_al_imprimir(&match total {
                1 => "La página solo ocupa una hoja".to_owned(),
                _ => format!("La página ocupa {total} hojas"),
            });
            return;
        }
        impresion.fase = Fase::Capturando {
            montaje: Montaje {
                desde: Instant::now(),
                ..montaje.clone()
            },
            hojas,
            total,
            pedidas: 0,
            hechas: 0,
            capturando: false,
        };
        self.pedir_hoja();
    }

    /// Captura la hoja siguiente, si la impresora no va por detrás.
    fn pedir_hoja(&mut self) {
        let Some(Impresion {
            vista,
            fase:
                Fase::Capturando {
                    montaje,
                    hojas,
                    pedidas,
                    hechas,
                    capturando,
                    ..
                },
            ..
        }) = &mut self.impresion
        else {
            return;
        };
        if *capturando || *pedidas == hojas.len() || *pedidas - *hechas >= EN_COLA {
            // El tiempo se cuenta para la página, no para la impresora.
            if !*capturando {
                montaje.desde = Instant::now();
            }
            return;
        }
        *capturando = true;
        vista.print(PrintCommand::ShowPosition(hojas[*pedidas].1));
        let respuestas = self.respuestas.clone();
        let ventana = self.ventana.clone();
        vista.take_screenshot(None, move |resultado| {
            respuestas
                .borrow_mut()
                .push(Respuesta::Hoja(resultado.map_err(|e| format!("{e:?}"))));
            ventana.request_redraw();
        });
        self.ventana.request_redraw();
    }

    pub(super) fn hoja_capturada(&mut self, imagen: Result<image::RgbaImage, String>) {
        let Some(impresion) = &mut self.impresion else {
            return;
        };
        let Fase::Capturando {
            montaje,
            hojas,
            total,
            pedidas,
            capturando,
            ..
        } = &mut impresion.fase
        else {
            return;
        };
        let imagen = match imagen {
            Ok(imagen) => imagen,
            Err(motivo) => {
                self.fallo_al_imprimir(&motivo);
                return;
            },
        };
        let (numero, desde, hasta) = hojas[*pedidas];
        // Lo que no se podía partir está también al principio de la hoja siguiente. La última se
        // deja entera, con el fondo y lo que esté fijo abajo.
        let escala = imagen.height() as f32 / montaje.css.1;
        let alto = ((hasta - desde) * escala).round().max(1.0) as u32;
        let imagen = if numero == *total || alto >= imagen.height() {
            imagen
        } else {
            image::imageops::crop_imm(&imagen, 0, 0, imagen.width(), alto).to_image()
        };
        impresion.trabajo.imprimir(ImagenDeHoja {
            imagen,
            numero,
            total: *total,
        });
        *pedidas += 1;
        *capturando = false;
        montaje.desde = Instant::now();
        if *pedidas == hojas.len() {
            impresion.trabajo.terminar();
            impresion.restaurar();
            impresion.fase = Fase::Enviando;
        }
    }
}

impl Impresion {
    /// Pide al motor que reparta la página en hojas y le da a la superficie su tamaño.
    fn repartir(&self, fondos: bool) {
        let Fase::Repartiendo(montaje) = &self.fase else {
            return;
        };
        let (ancho, alto) = montaje.hoja.pixeles;
        let escala = ancho as f32 / montaje.css.0;
        // Antes que nada, para que la página no se entere de lo demás.
        self.vista.print(PrintCommand::Prepare(PrintSettings {
            document: self.documento,
            viewport: ViewportDetails {
                size: euclid::Size2D::new(montaje.css.0, montaje.css.1),
                hidpi_scale_factor: Scale::new(escala),
                device_size: euclid::Size2D::<f32, DevicePixel>::new(ancho as f32, alto as f32),
            },
            backgrounds: fondos,
        }));
        let zoom = self.vista.page_zoom();
        self.vista.set_hidpi_scale_factor(Scale::new(escala / zoom));
        self.ajustar_zoom_tactil(1.0);
        self.vista.resize(PhysicalSize::new(ancho, alto));
    }

    fn ajustar_zoom_tactil(&self, zoom: f32) {
        let actual = self.vista.pinch_zoom();
        if (actual - zoom).abs() > 0.001 {
            self.vista
                .adjust_pinch_zoom(zoom / actual, euclid::Point2D::origin());
        }
    }

    /// Deja la página como estaba en la pantalla.
    fn restaurar(&self) {
        if let Fase::Repartiendo(montaje) | Fase::Capturando { montaje, .. } = &self.fase {
            self.vista.set_hidpi_scale_factor(self.escala_de_pantalla);
            self.vista.resize(montaje.antes);
            self.ajustar_zoom_tactil(montaje.zoom_tactil);
        }
        if !matches!(self.fase, Fase::Enviando) {
            self.vista.print(PrintCommand::Finish);
        }
    }

    fn avance(&self) -> Option<AvanceImpresion> {
        match &self.fase {
            Fase::Eligiendo | Fase::Enviando => None,
            Fase::Repartiendo(_) => Some(AvanceImpresion::Preparando),
            Fase::Capturando { hojas, pedidas, .. } => Some(AvanceImpresion::Hoja {
                numero: (*pedidas + 1).min(hojas.len()),
                total: hojas.len(),
            }),
        }
    }
}
