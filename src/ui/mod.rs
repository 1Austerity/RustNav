//! La interfaz del navegador (egui) alrededor de la página web.

mod barra;
mod carta;
mod destino;
mod dialogos;
pub mod iconos;
mod paginas;
mod paneles;
pub mod sitios;
pub mod tema;

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Color32, ColorImage, CornerRadius, CursorIcon, Frame, Margin, Mesh, Pos2, Rect, Shape, Stroke,
    Ui, vec2,
};
use servo::{
    Cursor, EmbedderControlId, OffscreenRenderingContext, PixelFormat, RenderingContext,
};
use winit::dpi::PhysicalSize;

use crate::accion::Accion;
use crate::almacen::{Almacen, PestanaGuardada};
use crate::bloqueador::Bloqueador;
use crate::descargas::{Descarga, Oferta};
use crate::pestana::{Contenido, Pestana};
use self::tema::Paleta;

/// Radio de las esquinas de la hoja dentro de la ventana, arriba y abajo.
const RADIO_ARRIBA: u8 = 8;
const RADIO_ABAJO: u8 = 5;
const DURACION_AVISO: Duration = Duration::from_millis(3500);

#[derive(Default)]
struct BarraBusqueda {
    texto: String,
    resultado: String,
    enfocar: bool,
}

/// Estado propio de la interfaz, separado del de las pestañas.
#[derive(Clone, Copy)]
pub enum AvanceImpresion {
    Preparando,
    Hoja { numero: usize, total: usize },
}

pub struct EstadoUi {
    /// Zona que ocupa la página web, en puntos de egui.
    pub zona_web: Rect,
    puntos_por_pixel: f32,

    /// Lo escrito en el campo de destino.
    direccion: String,
    /// El campo está desplegado sobre la página.
    campo_abierto: bool,
    /// Lo escrito ha cambiado desde que se abrió el campo.
    editando: bool,
    pedir_foco: bool,
    sugerencia: Option<usize>,
    /// De dónde sale el campo o, en la pestaña nueva, dónde está.
    zona_campo: Rect,
    /// La pestaña activa en la línea de la ventana.
    hoja: Rect,

    busqueda: Option<BarraBusqueda>,
    filtro_pestanas: String,
    enfocar_filtro_pestanas: bool,
    pub iconos: sitios::Iconos,
    fondo: carta::Fondo,
    logotipos: carta::Logotipos,
    pub(crate) seccion_ajustes: usize,
    pub(crate) filtro: String,
    pub(crate) url_descarga: String,
    /// Descarga que espera el permiso del usuario.
    pub(crate) confirmar_descarga: Option<Oferta>,
    pub(crate) marcador_editado: Option<(usize, String, String)>,
    pub(crate) borrar_datos: Option<(bool, bool, bool)>,
    /// La página está preparada para el papel: hay que dibujarla, pero no se puede enseñar.
    pub(crate) imprimiendo: Option<AvanceImpresion>,

    aviso: Option<(String, Instant)>,
    ayuda: Option<(EmbedderControlId, String)>,
    entrada: Option<EmbedderControlId>,
}

impl Default for EstadoUi {
    fn default() -> Self {
        Self {
            zona_web: Rect::NOTHING,
            puntos_por_pixel: 1.0,
            direccion: String::new(),
            campo_abierto: false,
            editando: false,
            pedir_foco: false,
            sugerencia: None,
            zona_campo: Rect::NOTHING,
            hoja: Rect::NOTHING,
            busqueda: None,
            filtro_pestanas: String::new(),
            enfocar_filtro_pestanas: false,
            iconos: sitios::Iconos::default(),
            fondo: carta::Fondo::default(),
            logotipos: carta::Logotipos::default(),
            seccion_ajustes: 0,
            filtro: String::new(),
            url_descarga: String::new(),
            confirmar_descarga: None,
            marcador_editado: None,
            borrar_datos: None,
            imprimiendo: None,
            aviso: None,
            ayuda: None,
            entrada: None,
        }
    }
}

impl EstadoUi {
    /// Hay un diálogo propio abierto: el teclado es suyo, no de la página.
    pub fn hay_dialogo(&self) -> bool {
        self.confirmar_descarga.is_some()
            || self.marcador_editado.is_some()
            || self.borrar_datos.is_some()
            || self.imprimiendo.is_some()
    }

    pub fn avisar(&mut self, texto: impl Into<String>) {
        self.aviso = Some((texto.into(), Instant::now()));
    }

    pub fn al_cambiar_pestana(&mut self) {
        self.cerrar_campo();
        self.pedir_foco = false;
        self.busqueda = None;
        self.filtro.clear();
        self.marcador_editado = None;
        self.ayuda = None;
    }

    pub fn enfocar_direccion(&mut self) {
        self.pedir_foco = true;
    }

    pub fn abrir_buscador_pestanas(&mut self, ctx: &egui::Context) {
        self.filtro_pestanas.clear();
        self.enfocar_filtro_pestanas = true;
        egui::Popup::open_id(ctx, paneles::id_buscador());
    }

    fn cerrar_campo(&mut self) {
        self.campo_abierto = false;
        self.editando = false;
        self.sugerencia = None;
        self.direccion.clear();
    }

    pub fn soltar_direccion(&mut self, ctx: &egui::Context) {
        self.cerrar_campo();
        self.pedir_foco = false;
        ctx.memory_mut(|m| m.stop_text_input());
    }

    pub fn abrir_busqueda(&mut self) {
        self.busqueda.get_or_insert_with(BarraBusqueda::default).enfocar = true;
    }

    pub fn cerrar_busqueda(&mut self) {
        self.busqueda = None;
    }

    pub fn busqueda_abierta(&self) -> bool {
        self.busqueda.is_some()
    }

    pub fn consulta_buscada(&self) -> Option<String> {
        self.busqueda
            .as_ref()
            .map(|b| b.texto.clone())
            .filter(|t| !t.is_empty())
    }

    pub fn resultado_busqueda(&mut self, resultado: String) {
        if let Some(busqueda) = &mut self.busqueda {
            busqueda.resultado = resultado;
        }
    }

    pub fn mostrar_ayuda(&mut self, id: EmbedderControlId, texto: String) {
        self.ayuda = Some((id, texto));
    }

    pub fn teclado_de_entrada(&mut self, id: EmbedderControlId) {
        self.entrada = Some(id);
    }

    /// Devuelve `true` si el control era el teclado de entrada (IME).
    pub fn ocultar_ayuda(&mut self, id: EmbedderControlId) -> bool {
        if self.ayuda.as_ref().is_some_and(|(a, _)| *a == id) {
            self.ayuda = None;
        }
        if self.entrada == Some(id) {
            self.entrada = None;
            return true;
        }
        false
    }

    pub fn ocultar_ayuda_actual(&mut self) {
        self.ayuda = None;
    }

    /// Esquina superior izquierda de la página, en píxeles físicos.
    pub fn origen_web_px(&self) -> (f64, f64) {
        (
            (self.zona_web.min.x * self.puntos_por_pixel).round() as f64,
            (self.zona_web.min.y * self.puntos_por_pixel).round() as f64,
        )
    }
}

/// Todo lo que la interfaz necesita para dibujar un fotograma.
pub struct Contexto<'a> {
    pub pestanas: &'a mut Vec<Pestana>,
    pub activa: usize,
    pub estado: &'a mut EstadoUi,
    pub almacen: &'a mut Almacen,
    pub bloqueador: &'a Bloqueador,
    pub descargas: &'a mut Vec<Arc<Descarga>>,
    pub lienzo: &'a Rc<OffscreenRenderingContext>,
    pub oscuro: bool,
    pub pantalla_completa: bool,
    pub maximizada: bool,
    /// Cursor para cambiar el tamaño, si el puntero está en el borde de la ventana.
    pub cursor_borde: Option<CursorIcon>,
    pub cerradas: &'a [PestanaGuardada],
    pub acciones: &'a mut Vec<Accion>,
    /// Desde la última vez que se usó el ratón o el teclado.
    pub sin_tocar: Duration,
}

impl Contexto<'_> {
    pub fn pestana(&self) -> &Pestana {
        &self.pestanas[self.activa]
    }
}

pub fn dibujar(ui: &mut Ui, c: &mut Contexto) {
    let paleta = Paleta::nueva(c.oscuro, c.almacen.ajustes.color_acento, c.almacen.privado);
    tema::aplicar(ui.ctx(), &paleta, c.sin_tocar);
    c.estado.puntos_por_pixel = ui.ctx().pixels_per_point();

    // Nadie limpia el fotograma anterior: sin este fondo, los huecos entre paneles
    // conservan restos de lo que hubo antes.
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0.0, paleta.marco);

    let verticales = c.almacen.ajustes.pestanas_verticales;
    // Maximizada, la página llega a los bordes, para que la barra de desplazamiento quede en
    // el límite de la pantalla. Si no, el casco asoma lo justo para poder agarrarlo.
    let suelta = !c.pantalla_completa && !c.maximizada;
    let borde = if suelta { 4 } else { 0 };
    let margen = Margin {
        left: if verticales { 0 } else { borde },
        right: borde,
        top: 0,
        bottom: borde,
    };
    let abajo = if suelta { RADIO_ABAJO } else { 0 };
    let mut radios = CornerRadius { nw: 0, ne: 0, sw: abajo, se: abajo };
    if !c.pantalla_completa {
        barra::linea(ui, c, &paleta);
        if verticales {
            barra::lateral(ui, c, &paleta);
        }
        // Si la hoja empieza donde la página, esa esquina no existe.
        let pegada = !c.estado.campo_abierto
            && (verticales || c.estado.hoja.left() < borde as f32 + 2.0 * RADIO_ARRIBA as f32);
        let arriba = CornerRadius {
            nw: if pegada { 0 } else { RADIO_ARRIBA },
            ne: RADIO_ARRIBA,
            sw: 0,
            se: 0,
        };
        // La pestaña nueva ya los tiene a la vista.
        let en_inicio = c.pestana().contenido == Contenido::Inicio;
        let hay = c.almacen.ajustes.barra_marcadores && !c.almacen.marcadores.is_empty();
        if hay && !en_inicio {
            barra::marcadores(ui, c, &paleta, margen, arriba);
        } else {
            radios.nw = arriba.nw;
            radios.ne = arriba.ne;
        }
    }
    egui::CentralPanel::default()
        .frame(Frame::new().fill(paleta.marco).inner_margin(margen))
        .show_inside(ui, |ui| {
            use egui::emath::GuiRounding;
            let zona = ui.max_rect().round_to_pixels(ui.pixels_per_point());
            c.estado.zona_web = zona;
            let es_web = c.pestana().contenido == Contenido::Web;
            // Blanco bajo una web que aún no ha dibujado nada: es lo que mostrará.
            let blanco = es_web && c.estado.imprimiendo.is_none();
            let fondo = if blanco { Color32::WHITE } else { paleta.fondo };
            ui.painter().rect_filled(zona, radios, fondo);
            if es_web {
                pagina_web(ui, c, zona);
            } else {
                paginas::dibujar(ui, c, &paleta, zona);
            }
            esquinas(ui, zona, radios, &paleta);
        });

    if !c.pantalla_completa {
        barra::busqueda(ui.ctx(), c, &paleta);
    }
    destino::dibujar(ui.ctx(), c, &paleta);
    superpuestos(ui.ctx(), c, &paleta);
    dialogos::dibujar(ui.ctx(), c, &paleta);
    if let Some(cursor) = c.cursor_borde {
        ui.ctx().set_cursor_icon(cursor);
    }
}

/// La página se copia en rectángulo: se tapan sus esquinas con el color de la ventana.
fn esquinas(ui: &Ui, zona: Rect, radios: CornerRadius, p: &Paleta) {
    let mut malla = Mesh::default();
    let mut arcos = Vec::new();
    let mut tapar = |esquina: Pos2, radio: u8, hacia: egui::Vec2| {
        if radio == 0 {
            return;
        }
        let radio = radio as f32;
        let centro = esquina + hacia * radio;
        let base = malla.vertices.len() as u32;
        malla.colored_vertex(esquina, p.marco);
        const PASOS: u32 = 12;
        let mut arco = Vec::with_capacity(PASOS as usize + 1);
        for i in 0..=PASOS {
            let angulo = i as f32 / PASOS as f32 * std::f32::consts::FRAC_PI_2;
            let punto = centro - vec2(angulo.cos() * hacia.x, angulo.sin() * hacia.y) * radio;
            malla.colored_vertex(punto, p.marco);
            arco.push(punto);
            if i > 0 {
                malla.add_triangle(base, base + i, base + i + 1);
            }
        }
        arcos.push(arco);
    };
    tapar(zona.left_top(), radios.nw, vec2(1.0, 1.0));
    tapar(zona.right_top(), radios.ne, vec2(-1.0, 1.0));
    tapar(zona.left_bottom(), radios.sw, vec2(1.0, -1.0));
    tapar(zona.right_bottom(), radios.se, vec2(-1.0, -1.0));
    ui.painter().add(Shape::mesh(malla));
    for arco in arcos {
        // Suaviza el corte, que en la malla sale dentado.
        ui.painter()
            .add(Shape::line(arco, Stroke::new(1.0_f32, p.marco)));
    }
}

fn pagina_web(ui: &mut Ui, c: &mut Contexto, zona: Rect) {
    let ppp = ui.ctx().pixels_per_point();
    let Some(vista) = c.pestana().vista.clone() else {
        return;
    };
    if c.estado.imprimiendo.is_some() {
        vista.paint();
        return;
    }
    let ancho = (zona.width() * ppp).round().max(1.0) as u32;
    let alto = (zona.height() * ppp).round().max(1.0) as u32;
    let actual = c.lienzo.size();
    if actual.width != ancho || actual.height != alto {
        vista.resize(PhysicalSize::new(ancho, alto));
    }
    vista.paint();

    if let Some(copiar) = c.lienzo.render_to_parent_callback() {
        ui.painter().add(egui::PaintCallback {
            rect: zona,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, pintor| {
                // La zona exacta: el recorte de egui la supera en unos píxeles.
                let recorte = info.viewport_in_pixels();
                let destino = euclid::default::Rect::new(
                    euclid::default::Point2D::new(recorte.left_px, recorte.from_bottom_px),
                    euclid::default::Size2D::new(recorte.width_px, recorte.height_px),
                );
                copiar(pintor.gl(), destino);
            })),
        });
    }

    if ui.rect_contains_pointer(zona) {
        ui.ctx().set_cursor_icon(cursor(vista.cursor()));
    }
}

/// Elementos que flotan sobre la página: enlace, ayudas emergentes y avisos.
fn superpuestos(ctx: &egui::Context, c: &mut Contexto, paleta: &Paleta) {
    let zona = c.estado.zona_web;
    let marco = Frame::new()
        .fill(paleta.panel)
        .stroke(Stroke::new(1.0_f32, paleta.borde))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 5));

    let pestana = c.pestana();
    if pestana.contenido == Contenido::Web
        && let Some(texto) = pestana.estado.clone()
    {
        egui::Area::new(egui::Id::new("estado"))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(zona.left_bottom() + egui::vec2(6.0, -6.0))
            .show(ctx, |ui| {
                marco.show(ui, |ui| {
                    ui.set_max_width(zona.width() * 0.6);
                    ui.add(egui::Label::new(texto).truncate());
                });
            });
    }

    if let Some((_, texto)) = c.estado.ayuda.clone()
        && let Some(puntero) = ctx.input(|i| i.pointer.latest_pos())
    {
        egui::Area::new(egui::Id::new("ayuda"))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .fixed_pos(puntero + egui::vec2(12.0, 16.0))
            .show(ctx, |ui| {
                marco.show(ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.add(egui::Label::new(texto).wrap());
                });
            });
    }

    if let Some((texto, desde)) = c.estado.aviso.clone() {
        let pasado = desde.elapsed();
        if pasado >= DURACION_AVISO {
            c.estado.aviso = None;
        } else {
            ctx.request_repaint_after(DURACION_AVISO - pasado);
            egui::Area::new(egui::Id::new("aviso"))
                .order(egui::Order::Foreground)
                .interactable(false)
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
                .show(ctx, |ui| {
                    // Invertido: se distingue de cualquier página y de los paneles.
                    Frame::new()
                        .fill(paleta.texto)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(16, 10))
                        .shadow(paleta.sombra())
                        .show(ui, |ui| {
                            ui.set_max_width(460.0);
                            let texto = egui::RichText::new(texto).color(paleta.fondo);
                            ui.add(egui::Label::new(texto).wrap());
                        });
                });
        }
    }
}

fn cursor(cursor: Cursor) -> CursorIcon {
    match cursor {
        Cursor::None => CursorIcon::None,
        Cursor::Default => CursorIcon::Default,
        Cursor::Pointer => CursorIcon::PointingHand,
        Cursor::ContextMenu => CursorIcon::ContextMenu,
        Cursor::Help => CursorIcon::Help,
        Cursor::Progress => CursorIcon::Progress,
        Cursor::Wait => CursorIcon::Wait,
        Cursor::Cell => CursorIcon::Cell,
        Cursor::Crosshair => CursorIcon::Crosshair,
        Cursor::Text => CursorIcon::Text,
        Cursor::VerticalText => CursorIcon::VerticalText,
        Cursor::Alias => CursorIcon::Alias,
        Cursor::Copy => CursorIcon::Copy,
        Cursor::Move => CursorIcon::Move,
        Cursor::NoDrop => CursorIcon::NoDrop,
        Cursor::NotAllowed => CursorIcon::NotAllowed,
        Cursor::Grab => CursorIcon::Grab,
        Cursor::Grabbing => CursorIcon::Grabbing,
        Cursor::EResize => CursorIcon::ResizeEast,
        Cursor::NResize => CursorIcon::ResizeNorth,
        Cursor::NeResize => CursorIcon::ResizeNorthEast,
        Cursor::NwResize => CursorIcon::ResizeNorthWest,
        Cursor::SResize => CursorIcon::ResizeSouth,
        Cursor::SeResize => CursorIcon::ResizeSouthEast,
        Cursor::SwResize => CursorIcon::ResizeSouthWest,
        Cursor::WResize => CursorIcon::ResizeWest,
        Cursor::EwResize => CursorIcon::ResizeHorizontal,
        Cursor::NsResize => CursorIcon::ResizeVertical,
        Cursor::NeswResize => CursorIcon::ResizeNeSw,
        Cursor::NwseResize => CursorIcon::ResizeNwSe,
        Cursor::ColResize => CursorIcon::ResizeColumn,
        Cursor::RowResize => CursorIcon::ResizeRow,
        Cursor::AllScroll => CursorIcon::AllScroll,
        Cursor::ZoomIn => CursorIcon::ZoomIn,
        Cursor::ZoomOut => CursorIcon::ZoomOut,
    }
}

/// Convierte el icono de un sitio a una imagen de egui.
pub fn imagen_de_icono(imagen: &servo::Image) -> Option<ColorImage> {
    let (ancho, alto) = (imagen.width as usize, imagen.height as usize);
    let pixeles = ancho.checked_mul(alto)?;
    if pixeles == 0 || ancho > 1024 || alto > 1024 {
        return None;
    }
    let datos = imagen.data();
    let colores: Vec<Color32> = match imagen.format {
        PixelFormat::RGBA8 => datos
            .chunks_exact(4)
            .take(pixeles)
            .map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
            .collect(),
        PixelFormat::BGRA8 => datos
            .chunks_exact(4)
            .take(pixeles)
            .map(|p| Color32::from_rgba_unmultiplied(p[2], p[1], p[0], p[3]))
            .collect(),
        PixelFormat::RGB8 => datos
            .chunks_exact(3)
            .take(pixeles)
            .map(|p| Color32::from_rgb(p[0], p[1], p[2]))
            .collect(),
        PixelFormat::K8 => datos
            .iter()
            .take(pixeles)
            .map(|&g| Color32::from_gray(g))
            .collect(),
        PixelFormat::KA8 => datos
            .chunks_exact(2)
            .take(pixeles)
            .map(|p| Color32::from_rgba_unmultiplied(p[0], p[0], p[0], p[1]))
            .collect(),
    };
    if colores.len() != pixeles {
        return None;
    }
    Some(reducir(ColorImage::new([ancho, alto], colores)))
}

/// Los iconos se ven a 16 o 24 puntos: más grandes, al encogerlos saldrían dentados.
fn reducir(imagen: ColorImage) -> ColorImage {
    const MAXIMO: usize = 64;
    let [ancho, alto] = imagen.size;
    let mayor = ancho.max(alto);
    if mayor <= MAXIMO {
        return imagen;
    }
    let datos: Vec<u8> = imagen.pixels.iter().flat_map(|c| c.to_array()).collect();
    let Some(origen) = image::RgbaImage::from_raw(ancho as u32, alto as u32, datos) else {
        return imagen;
    };
    let medida = |lado: usize| (lado * MAXIMO / mayor).max(1) as u32;
    let chica = image::imageops::resize(
        &origen,
        medida(ancho),
        medida(alto),
        image::imageops::FilterType::Triangle,
    );
    ColorImage::from_rgba_premultiplied(
        [chica.width() as usize, chica.height() as usize],
        chica.as_raw(),
    )
}
