//! La línea de la ventana: las pestañas y, dentro de la activa, su dirección y sus controles.
//! También la columna de pestañas, los marcadores y el buscador en la página.

use egui::{
    Align, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout, Margin, Mesh, Pos2,
    Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, TextEdit, Ui, UiBuilder, pos2,
    vec2,
};

use super::iconos::{self, Icono};
use super::tema::{self, Paleta};
use super::{Contexto, carta, paneles};
use crate::accion::Accion;
use crate::pestana::{Contenido, Pestana};

const ALTO_LINEA: f32 = 44.0;
const ALTO_FILA: f32 = 34.0;
const ANCHO_FIJADA: f32 = 42.0;
const ANCHO_PESTANA: f32 = 184.0;
/// Entre estos anchos se abre la pestaña activa.
const ANCHO_HOJA_MINIMO: f32 = 340.0;
const ANCHO_HOJA_MAXIMO: f32 = 640.0;
const ANCHO_BOTON_VENTANA: f32 = 46.0;
const ANCHO_LATERAL: f32 = 240.0;
const ANCHO_LATERAL_CONTRAIDA: f32 = 52.0;
/// Redondeo con el que la hoja se une a la página.
const RADIO_UNION: f32 = 8.0;
/// Dónde y cuándo se ha pulsado la última pestaña plegada.
const PULSADA: &str = "pestana-pulsada";

// ----- Ventana -----

/// Zona vacía que mueve la ventana, como una barra de título.
fn arrastre(ui: &mut Ui, c: &mut Contexto, zona: Rect, nombre: &str) {
    let respuesta = ui.interact(zona, Id::new(("arrastre", nombre)), Sense::click_and_drag());
    if respuesta.double_clicked() {
        c.acciones.push(Accion::Maximizar);
    } else if respuesta.drag_started_by(egui::PointerButton::Primary) {
        c.acciones.push(Accion::ArrastrarVentana);
    } else if respuesta.secondary_clicked() {
        c.acciones.push(Accion::MenuVentana);
    }
}

fn botones_de_ventana(ui: &mut Ui, c: &mut Contexto, p: &Paleta, zona: Rect) {
    let restaurar = if c.maximizada {
        (Icono::Restaurar, "Restaurar")
    } else {
        (Icono::Maximizar, "Maximizar")
    };
    let botones = [
        (Icono::Minimizar, "Minimizar", Accion::Minimizar),
        (restaurar.0, restaurar.1, Accion::Maximizar),
        (Icono::CerrarVentana, "Cerrar la ventana", Accion::CerrarVentana),
    ];
    for (i, (icono, nombre, accion)) in botones.into_iter().enumerate() {
        let boton = Rect::from_min_size(
            pos2(zona.left() + i as f32 * ANCHO_BOTON_VENTANA, zona.top()),
            vec2(ANCHO_BOTON_VENTANA, zona.height()),
        );
        let respuesta = ui.interact(boton, Id::new(("ventana", i)), Sense::click());
        let cerrar = icono == Icono::CerrarVentana;
        let mut color = p.texto;
        if respuesta.hovered() {
            let fondo = if cerrar {
                color = Color32::WHITE;
                Color32::from_rgb(196, 43, 28)
            } else {
                p.resalte
            };
            ui.painter().rect_filled(boton, 0.0, fondo);
        }
        iconos::foco(ui, p, &respuesta, 0.0);
        iconos::pintar(ui.painter(), boton.center(), icono, 10.0, color);
        respuesta.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, nombre)
        });
        if respuesta.clicked() {
            c.acciones.push(accion);
        }
    }
}

/// Rótulo de las ventanas privadas. Devuelve el ancho que ocupa.
fn rotulo_privado(ui: &Ui, p: &Paleta, derecha: Pos2) -> f32 {
    let galera = ui
        .painter()
        .layout_no_wrap("Privada".into(), tema::semi(12.5), p.acento);
    let ancho = galera.size().x + 26.0;
    let izquierda = derecha - vec2(ancho, 0.0);
    iconos::pintar(
        ui.painter(),
        izquierda + vec2(8.0, 0.0),
        Icono::Privado,
        14.0,
        p.acento,
    );
    let texto = pos2(izquierda.x + 22.0, izquierda.y - galera.size().y / 2.0);
    ui.painter().galley(texto, galera, p.acento);
    ancho
}

/// El logotipo lleva a la página de inicio.
fn boton_inicio(ui: &mut Ui, c: &mut Contexto, m: &Paleta, zona: Rect) {
    let respuesta = ui.interact(zona, Id::new("boton-inicio"), Sense::click());
    if respuesta.hovered() {
        ui.painter().rect_filled(zona.shrink2(vec2(4.0, 5.0)), 6.0, m.resalte);
    }
    iconos::foco(ui, m, &respuesta, 6.0);
    carta::logotipo(ui, zona.center(), 24.0, true, &mut c.estado.logotipos);
    let ayuda = "Inicio (Alt+Inicio)";
    respuesta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, ayuda)
    });
    if respuesta.on_hover_text(ayuda).clicked() {
        c.acciones.push(Accion::Inicio);
    }
}

// ----- La línea -----

/// A la izquierda, las páginas; a la derecha, lo que es del navegador y de la ventana.
pub fn linea(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    let m = p.sobre_marco();
    let verticales = c.almacen.ajustes.pestanas_verticales;
    egui::Panel::top("linea")
        .exact_size(ALTO_LINEA)
        .show_separator_line(false)
        .frame(Frame::new().fill(p.marco))
        .show_inside(ui, |ui| {
            let zona = ui.max_rect();
            arrastre(ui, c, zona, "linea");
            let botones = zona.with_min_x(zona.right() - 3.0 * ANCHO_BOTON_VENTANA);
            botones_de_ventana(ui, c, &m, botones);

            let mut derecha = ui.new_child(
                UiBuilder::new()
                    .id_salt("linea-derecha")
                    .max_rect(zona.with_max_x(botones.left() - 4.0))
                    .layout(Layout::right_to_left(Align::Center)),
            );
            derecha.spacing_mut().item_spacing.x = 2.0;
            paneles::menu_principal(&mut derecha, c, &m, p);
            paneles::descargas(&mut derecha, c, &m, p);
            paneles::buscador_de_pestanas(&mut derecha, c, &m, p);
            let mut fin = derecha.min_rect().left() - 6.0;
            if c.almacen.privado {
                fin -= rotulo_privado(ui, &m, pos2(fin, zona.center().y)) + 8.0;
            }

            // Siempre queda hueco para agarrar la ventana.
            let estrecha = zona.width() < 760.0;
            fin -= if estrecha { 20.0 } else { 56.0 };
            if verticales {
                let ancho = ancho_lateral(c);
                boton_inicio(ui, c, &m, zona.with_max_x(zona.left() + ANCHO_LATERAL_CONTRAIDA));
                let hoja_ = zona
                    .with_min_x(zona.left() + ancho)
                    .with_max_x(fin.min(zona.left() + ancho + 900.0));
                hoja(ui, c, p, c.activa, hoja_, false);
                return;
            }
            let mut inicio = zona.left() + if c.maximizada { 0.0 } else { 4.0 };
            if !estrecha {
                boton_inicio(ui, c, &m, zona.with_min_x(inicio).with_max_x(inicio + 44.0));
                inicio += 50.0;
            }
            tira(ui, c, p, zona.with_min_x(inicio).with_max_x(fin));
        });
}

fn tira(ui: &mut Ui, c: &mut Contexto, p: &Paleta, zona: Rect) {
    let m = p.sobre_marco();
    let mut ui = ui.new_child(
        UiBuilder::new()
            .max_rect(zona)
            .layout(Layout::left_to_right(Align::Min)),
    );
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    ui.spacing_mut().interact_size.y = ALTO_LINEA;
    let libre = zona.width() - 38.0;
    let otras = || c.pestanas.iter().enumerate().filter(|(i, _)| *i != c.activa);
    let total = otras().count() as f32;
    let fijadas = otras().filter(|(_, x)| x.fijada).count() as f32;
    // En una ventana estrecha solo cabe la activa: las demás están en el botón que las cuenta.
    let sola = libre < ANCHO_HOJA_MINIMO + (total * ANCHO_FIJADA).min(3.0 * ANCHO_FIJADA);
    let abierta = if sola {
        libre
    } else {
        let resto = (total * ANCHO_FIJADA).min(libre * 0.5);
        (libre * 0.54)
            .clamp(ANCHO_HOJA_MINIMO, ANCHO_HOJA_MAXIMO)
            .min(libre - resto)
    };
    let ancho = ((libre - abierta - fijadas * ANCHO_FIJADA) / (total - fijadas).max(1.0))
        .clamp(ANCHO_FIJADA, ANCHO_PESTANA);
    ScrollArea::horizontal()
        .id_salt("tira")
        .max_width(libre)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .scroll_source(egui::scroll_area::ScrollSource {
            drag: false,
            ..Default::default()
        })
        .show(&mut ui, |ui| {
            ui.horizontal(|ui| {
                if sola {
                    let hueco = ui.allocate_space(vec2(abierta, ALTO_LINEA)).1;
                    hoja(ui, c, p, c.activa, hueco, true);
                } else {
                    lista_de_pestanas(ui, c, p, ancho, Some(abierta));
                }
            });
        });
    let mas = Rect::from_center_size(
        pos2(ui.min_rect().right() + 20.0, zona.center().y),
        vec2(32.0, 32.0),
    );
    let mut ui = ui.new_child(UiBuilder::new().max_rect(mas));
    if iconos::boton_medida(&mut ui, &m, Icono::Mas, "Nueva pestaña (Ctrl+T)", true, 32.0).clicked()
    {
        c.acciones.push(Accion::NuevaPestana);
    }
}

// ----- La hoja: la pestaña activa -----

/// Un borde redondeado hacia dentro, para que la hoja y la página sean una sola pieza.
fn union(ui: &Ui, esquina: Pos2, hacia: f32, color: Color32) {
    const PASOS: u32 = 8;
    let centro = esquina + vec2(hacia, -1.0) * RADIO_UNION;
    let mut malla = Mesh::default();
    malla.colored_vertex(esquina, color);
    for i in 0..=PASOS {
        let angulo = i as f32 / PASOS as f32 * std::f32::consts::FRAC_PI_2;
        let punto = centro + vec2(-hacia * angulo.cos(), angulo.sin()) * RADIO_UNION;
        malla.colored_vertex(punto, color);
        if i > 0 {
            malla.add_triangle(0, i, i + 1);
        }
    }
    ui.painter().add(Shape::mesh(malla));
}

/// La pestaña activa, abierta: todo lo que se refiere a su página está aquí.
fn hoja(ui: &mut Ui, c: &mut Contexto, p: &Paleta, i: usize, zona: Rect, en_tira: bool) -> Response {
    let id = c.pestanas[i].id;
    let h = p.hoja(&c.pestanas[i].contenido);
    c.estado.hoja = zona;
    if c.pestanas[i].contenido != Contenido::Inicio {
        c.estado.zona_campo = zona;
    }
    // Debajo de los botones: pulsar abre el campo; arrastrar mueve la pestaña o la ventana.
    let respuesta = ui.interact(zona, Id::new(("pestana", id)), Sense::click_and_drag());
    if c.estado.campo_abierto {
        // El campo ocupa su lugar: asomaría por detrás.
        return respuesta;
    }
    ui.painter().rect_filled(zona, 0.0, h.marco);
    // Pegada al borde de la página no hay esquina que unir.
    if en_tira && zona.left() > 2.0 * RADIO_UNION + 4.0 {
        union(ui, zona.left_bottom(), -1.0, h.marco);
    }
    union(ui, zona.right_bottom(), 1.0, h.marco);

    let pestana = &c.pestanas[i];
    let (volver, avanzar) = (pestana.puede_volver(), pestana.puede_avanzar());
    let (es_web, fijada, zoom) = (
        pestana.contenido == Contenido::Web && !pestana.url.is_empty(),
        pestana.fijada,
        pestana.zoom,
    );
    let recargable = matches!(
        pestana.contenido,
        Contenido::Web | Contenido::Fallo(_) | Contenido::SinCifrar(_)
    );
    let titulo = pestana.titulo_visible();
    let direccion = pestana.direccion_visible();
    let sitio = crate::direccion::sitio(&pestana.url)
        .filter(|_| !matches!(pestana.contenido, Contenido::Codigo(_)) && recargable);
    let amplia = zona.width() > 330.0;

    let mut izquierda = ui.new_child(
        UiBuilder::new()
            .id_salt("hoja-izquierda")
            .max_rect(zona.shrink2(vec2(7.0, 0.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    izquierda.spacing_mut().item_spacing.x = 1.0;
    let ui_ = &mut izquierda;
    // En las páginas propias, solo si llevan a algún sitio. «Adelante» casi nunca tiene a dónde ir.
    if (recargable || volver)
        && iconos::boton_medida(ui_, &h, Icono::Atras, "Atrás (Alt+←)", volver, 30.0).clicked()
    {
        c.acciones.push(Accion::Atras);
    }
    if avanzar
        && iconos::boton_medida(ui_, &h, Icono::Adelante, "Adelante (Alt+→)", true, 30.0).clicked()
    {
        c.acciones.push(Accion::Adelante);
    }
    if recargable
        && iconos::boton_medida(ui_, &h, Icono::Recargar, "Recargar (F5)", true, 30.0).clicked()
    {
        c.acciones.push(Accion::Recargar);
    }
    if es_web {
        paneles::sitio(ui_, c, &h, p, &direccion);
    }
    let inicio = izquierda.min_rect().right() + 4.0;

    let mut derecha = ui.new_child(
        UiBuilder::new()
            .id_salt("hoja-derecha")
            .max_rect(zona.shrink2(vec2(7.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    derecha.spacing_mut().item_spacing.x = 1.0;
    let ui_ = &mut derecha;
    if en_tira && !fijada {
        let cerrar = "Cerrar la pestaña (Ctrl+W)";
        if iconos::boton_medida(ui_, &h, Icono::Cerrar, cerrar, true, 26.0).clicked() {
            c.acciones.push(Accion::CerrarPestana(id));
        }
        ui_.add_space(3.0);
    }
    if es_web {
        if amplia {
            let marcada = c.almacen.es_marcador(&c.pestanas[i].url);
            let (icono, ayuda) = if marcada {
                (Icono::EstrellaLlena, "Quitar de marcadores (Ctrl+D)")
            } else {
                (Icono::Estrella, "Guardar en marcadores (Ctrl+D)")
            };
            if iconos::boton_medida(ui_, &h, icono, ayuda, true, 30.0).clicked() {
                c.acciones.push(Accion::AlternarMarcador);
            }
        }
        paneles::escudo(ui_, c, &h, p);
        if (zoom - c.almacen.ajustes.zoom_predeterminado).abs() > 0.001 {
            let texto = RichText::new(format!("{:.0} %", zoom * 100.0)).font(tema::rotulo(12.5));
            let boton = egui::Button::new(texto)
                .stroke(Stroke::NONE)
                .min_size(vec2(0.0, 24.0));
            let boton = ui_.add(boton).on_hover_text("Volver al tamaño normal (Ctrl+0)");
            if boton.clicked() {
                c.acciones.push(Accion::ZoomNormal);
            }
        }
    }
    let fin = derecha.min_rect().left() - 6.0;

    // El nombre del sitio, primero y destacado: dice dónde estás. Detrás, el título.
    let y = zona.center().y;
    let campo = Rect::from_min_max(pos2(inicio, y - 15.0), pos2(fin, y + 15.0));
    let sobre = respuesta.hovered()
        && ui.input(|i| i.pointer.hover_pos().is_some_and(|x| campo.contains(x)));
    if sobre {
        ui.painter().rect_filled(campo, 6.0, h.resalte);
        if !respuesta.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
    }
    iconos::foco(ui, &h, &respuesta, 6.0);
    let icono = Rect::from_center_size(pos2(campo.left() + 16.0, y), vec2(16.0, 16.0));
    icono_de_pestana(ui, &h, &c.pestanas[i], icono);
    let mut x = campo.left() + 32.0;
    if let Some(sitio) = &sitio {
        let hasta = campo.right() - 8.0 - x;
        x += iconos::linea(ui.painter(), pos2(x, y), sitio, tema::semi(13.5), h.texto, hasta) + 8.0;
    }
    let (fuente, color) = if sitio.is_some() {
        (FontId::proportional(13.0), h.tenue)
    } else {
        (tema::semi(13.5), h.texto)
    };
    // Mientras no hay título se muestra la dirección, y el sitio ya está escrito.
    let resto = campo.right() - 8.0 - x;
    if sitio.is_none() || (titulo != c.pestanas[i].url && resto > 48.0) {
        iconos::linea(ui.painter(), pos2(x, y), &titulo, fuente, color, resto);
    }

    if c.pestanas[i].cargando {
        progreso(ui, zona, &h);
    }
    // La pestaña se abre donde se ha pulsado, y el segundo golpe de un doble clic caería en uno de
    // sus botones, quizá el de cerrar: ese punto no responde durante un momento.
    if let Some((punto, cuando)) = ui.data(|d| d.get_temp::<(Pos2, f64)>(Id::new(PULSADA)))
        && ui.input(|i| i.time) - cuando < 0.5
    {
        let golpe = Rect::from_center_size(punto, vec2(8.0, 8.0));
        ui.interact(golpe, Id::new("segundo-golpe"), Sense::click());
    }
    respuesta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{titulo}, {direccion}"))
    });
    if respuesta.clicked() {
        c.estado.pedir_foco = true;
    }
    if !en_tira && respuesta.drag_started_by(egui::PointerButton::Primary) {
        c.acciones.push(Accion::ArrastrarVentana);
    }
    if respuesta.middle_clicked() {
        c.acciones.push(Accion::CerrarPestana(id));
    }
    menu_de_pestana(c, p, &respuesta, i, !en_tira);
    if !respuesta.dragged() && sobre {
        respuesta.clone().on_hover_ui(|ui| {
            ui.set_max_width(420.0);
            ui.label(RichText::new(&titulo).font(tema::semi(13.0)));
            if !direccion.is_empty() {
                ui.add(egui::Label::new(RichText::new(&direccion).color(p.tenue)).wrap());
            }
        });
    }
    respuesta
}

/// Línea que recorre el pie de la hoja mientras la página carga.
fn progreso(ui: &Ui, zona: Rect, p: &Paleta) {
    let t = ui.ctx().input(|i| i.time) as f32;
    let ancho = zona.width() * 0.32;
    let inicio = zona.left() - ancho + (t * 0.6).fract() * (zona.width() + ancho);
    let tramo = Rect::from_min_size(pos2(inicio, zona.bottom() - 2.0), vec2(ancho, 2.0));
    ui.painter().rect_filled(tramo.intersect(zona), 0.0, p.acento);
    ui.ctx().request_repaint();
}

// ----- Pestañas -----

fn ancho_lateral(c: &Contexto) -> f32 {
    if c.almacen.ajustes.lateral_contraida { ANCHO_LATERAL_CONTRAIDA } else { ANCHO_LATERAL }
}

/// Pestañas en una columna a la izquierda de la página.
pub fn lateral(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    let contraida = c.almacen.ajustes.lateral_contraida;
    let m = p.sobre_marco();
    egui::Panel::left("lateral")
        .exact_size(ancho_lateral(c))
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::new().fill(p.marco).inner_margin(Margin {
            left: 6,
            right: 0,
            top: 2,
            bottom: 6,
        }))
        .show_inside(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            let nueva = "Nueva pestaña (Ctrl+T)";
            if fila_de_columna(ui, &m, Icono::Mas, "Nueva pestaña", nueva, contraida) {
                c.acciones.push(Accion::NuevaPestana);
            }
            ui.add_space(4.0);
            let ancho = ui.available_width();
            ScrollArea::vertical()
                .id_salt("lateral")
                .auto_shrink([false, false])
                .max_height(ui.available_height() - ALTO_FILA - 6.0)
                .scroll_source(egui::scroll_area::ScrollSource {
                    drag: false,
                    ..Default::default()
                })
                .show(ui, |ui| lista_de_pestanas(ui, c, p, ancho, None));
            ui.add_space(4.0);
            let ayuda = if contraida {
                "Mostrar los títulos de las pestañas"
            } else {
                "Mostrar solo los iconos de las pestañas"
            };
            if fila_de_columna(ui, &m, Icono::Lateral, "Contraer", ayuda, contraida) {
                c.almacen.ajustes.lateral_contraida = !contraida;
                c.almacen.marcar_ajustes();
            }
        });
}

fn fila_de_columna(
    ui: &mut Ui,
    m: &Paleta,
    icono: Icono,
    texto: &str,
    ayuda: &str,
    contraida: bool,
) -> bool {
    let medida = vec2(ui.available_width() - 6.0, ALTO_FILA);
    let (zona, respuesta) = ui.allocate_exact_size(medida, Sense::click());
    if respuesta.hovered() {
        ui.painter().rect_filled(zona, 6.0, m.resalte);
    }
    iconos::foco(ui, m, &respuesta, 6.0);
    let y = zona.center().y;
    iconos::pintar(ui.painter(), pos2(zona.left() + 20.0, y), icono, 14.0, m.tenue);
    if !contraida {
        iconos::linea(
            ui.painter(),
            pos2(zona.left() + 38.0, y),
            texto,
            FontId::proportional(13.0),
            m.tenue,
            zona.width() - 46.0,
        );
    }
    respuesta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, ayuda)
    });
    respuesta.on_hover_text(ayuda).clicked()
}

/// `abierta`: ancho de la pestaña activa cuando van en línea; sin él, van en columna.
fn lista_de_pestanas(
    ui: &mut Ui,
    c: &mut Contexto,
    p: &Paleta,
    ancho: f32,
    abierta: Option<f32>,
) {
    let mut zonas: Vec<(u64, Rect)> = Vec::new();
    let mut arrastrada: Option<u64> = None;
    for i in 0..c.pestanas.len() {
        let pestana = &c.pestanas[i];
        let id = pestana.id;
        let cerrada = if pestana.fijada && abierta.is_some() { ANCHO_FIJADA } else { ancho };
        let zona = if let Some(abierta) = abierta {
            // Al cambiar de pestaña, una se pliega mientras la otra se abre.
            let t = ui
                .ctx()
                .animate_bool_with_time(Id::new(("abierta", id)), i == c.activa, 0.12);
            let ancho = egui::lerp(cerrada..=abierta, egui::emath::easing::cubic_out(t));
            ui.allocate_space(vec2(ancho, ALTO_LINEA)).1
        } else {
            ui.allocate_space(vec2(cerrada, ALTO_FILA)).1
        };
        if i == c.activa {
            let anterior = Id::new("pestana-activa");
            if ui.ctx().data(|d| d.get_temp::<u64>(anterior)) != Some(id) {
                ui.ctx().data_mut(|d| d.insert_temp(anterior, id));
                // Con las vecinas a la vista: se nota que hay más y el borde no queda difuminado.
                let vecinas = if abierta.is_some() { 2.0 * ANCHO_FIJADA } else { 0.0 };
                ui.scroll_to_rect(zona.expand2(vec2(vecinas, 0.0)), None);
            }
        }
        let respuesta = if abierta.is_some() && i == c.activa {
            hoja(ui, c, p, i, zona, true)
        } else {
            una_pestana(ui, c, p, i, zona, abierta.is_none())
        };
        if respuesta.dragged() {
            arrastrada = Some(id);
        }
        zonas.push((id, zona));
    }

    // Reordenar arrastrando.
    if let Some(id) = arrastrada
        && let Some(puntero) = ui.ctx().input(|i| i.pointer.interact_pos())
        && let Some(destino) = zonas.iter().position(|(otra, z)| {
            let encima = if abierta.is_none() {
                z.y_range().contains(puntero.y)
            } else {
                z.x_range().contains(puntero.x)
            };
            *otra != id && encima
        })
    {
        c.acciones.push(Accion::Mover { id, destino });
    }
}

/// Icono de lo que muestra la pestaña.
pub fn icono_de_pestana(ui: &Ui, p: &Paleta, pestana: &Pestana, zona: Rect) {
    if pestana.cargando {
        egui::Spinner::new()
            .color(p.acento)
            .paint_at(ui, zona.shrink(1.0));
        return;
    }
    if pestana.icono.is_some() {
        iconos::sitio(ui.painter(), p, zona, pestana.icono.as_ref(), &pestana.url);
        return;
    }
    let icono = match pestana.contenido {
        Contenido::Historial => Icono::Historial,
        Contenido::Marcadores => Icono::Estrella,
        Contenido::Descargas => Icono::Descarga,
        Contenido::Ajustes => Icono::Ajustes,
        Contenido::Codigo(_) => Icono::Codigo,
        Contenido::Fallo(_) | Contenido::SinCifrar(_) => Icono::Aviso,
        _ => Icono::Mundo,
    };
    iconos::pintar(ui.painter(), zona.center(), icono, 14.0, p.tenue);
}

/// Una pestaña plegada, o cualquiera de las de la columna.
fn una_pestana(
    ui: &mut Ui,
    c: &mut Contexto,
    p: &Paleta,
    i: usize,
    zona: Rect,
    vertical: bool,
) -> Response {
    let id = c.pestanas[i].id;
    // Una pestaña restaurada aún no tiene su icono, pero puede estar guardado.
    if c.pestanas[i].icono.is_none() && c.pestanas[i].contenido == Contenido::Web {
        let url = &c.pestanas[i].url;
        c.pestanas[i].icono = c.estado.iconos.de(ui.ctx(), c.almacen, url);
    }
    // Identidad propia, no por posición: al reordenar, el arrastre sigue a la pestaña.
    let respuesta = ui.interact(zona, Id::new(("pestana", id)), Sense::click_and_drag());
    let pestana = &c.pestanas[i];
    let activa = i == c.activa;
    let fijada = pestana.fijada;
    let titulo = pestana.titulo_visible();
    let sobre = ui.rect_contains_pointer(zona);
    let solo_icono = zona.width() < 72.0;
    let dormida = pestana.contenido == Contenido::Web && pestana.vista.is_none();
    let m = if activa { p.hoja(&pestana.contenido) } else { p.sobre_marco() };

    let cuerpo = if vertical {
        zona.with_max_x(zona.right() - if activa { 0.0 } else { 6.0 })
    } else {
        zona.shrink2(vec2(2.0, 6.0))
    };
    if activa {
        // Llega hasta la página: es la misma hoja.
        let radios = CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 };
        ui.painter().rect_filled(cuerpo, radios, m.marco);
    } else if sobre {
        ui.painter().rect_filled(cuerpo, 6.0, m.resalte);
    } else if !vertical && i + 1 != c.activa && i + 1 < c.pestanas.len() {
        // Separa dos pestañas plegadas; junto a la hoja sobra.
        ui.painter().vline(
            zona.right(),
            zona.y_range().shrink(15.0),
            Stroke::new(1.0_f32, m.borde),
        );
    }
    iconos::foco(ui, &m, &respuesta, 6.0);

    let y = zona.center().y;
    // Solo con el icono no hay sitio: pulsarlo tiene que abrirla, no cerrarla.
    let con_cerrar = !fijada && !solo_icono && (sobre || (vertical && activa));
    let x_icono = if solo_icono { cuerpo.center().x } else { cuerpo.left() + 20.0 };
    let x_icono = if vertical { zona.left() + 20.0 } else { x_icono };
    let zona_icono = Rect::from_center_size(pos2(x_icono, y), vec2(16.0, 16.0));
    // Las que están en reposo se ven apagadas hasta que se abren.
    let opacidad = ui.opacity();
    if dormida && !activa {
        ui.set_opacity(opacidad * 0.55);
    }
    icono_de_pestana(ui, &m, &c.pestanas[i], zona_icono);
    ui.set_opacity(opacidad);

    if !solo_icono {
        let inicio = x_icono + 17.0;
        let hay_boton = con_cerrar || (vertical && fijada);
        let derecha = cuerpo.right() - if hay_boton { 30.0 } else { 8.0 };
        iconos::linea(
            ui.painter(),
            pos2(inicio, y),
            &titulo,
            if activa { tema::semi(13.0) } else { FontId::proportional(13.0) },
            if sobre || activa { m.texto } else { m.tenue },
            derecha - inicio,
        );
        if vertical && fijada {
            let centro = pos2(cuerpo.right() - 16.0, y);
            iconos::pintar(ui.painter(), centro, Icono::Fijar, 11.0, m.tenue);
        }
    }

    let mut cerrar = false;
    if con_cerrar {
        let centro = pos2(cuerpo.right() - 16.0, y);
        let zona_cerrar = Rect::from_center_size(centro, vec2(22.0, 22.0));
        let boton = ui.interact(zona_cerrar, Id::new(("cerrar", id)), Sense::click());
        if boton.hovered() {
            ui.painter().rect_filled(zona_cerrar, 5.0, m.resalte);
        }
        iconos::foco(ui, &m, &boton, 5.0);
        iconos::pintar(ui.painter(), centro, Icono::Cerrar, 10.0, m.texto);
        boton.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Cerrar pestaña")
        });
        cerrar = boton.clicked();
    }

    respuesta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &titulo)
    });
    if cerrar || respuesta.middle_clicked() {
        c.acciones.push(Accion::CerrarPestana(id));
    } else if respuesta.clicked() || respuesta.drag_started() {
        c.acciones.push(Accion::Seleccionar(id));
        if let Some(punto) = respuesta.interact_pointer_pos() {
            let ahora = ui.input(|i| i.time);
            ui.data_mut(|d| d.insert_temp(Id::new(PULSADA), (punto, ahora)));
        }
    }
    menu_de_pestana(c, p, &respuesta, i, vertical);

    let sitio = crate::direccion::sitio(&c.pestanas[i].url);
    if !respuesta.dragged() {
        respuesta.clone().on_hover_ui(|ui| {
            ui.set_max_width(280.0);
            ui.label(RichText::new(&titulo).font(tema::semi(13.0)));
            if let Some(sitio) = sitio {
                ui.label(RichText::new(sitio).color(p.tenue));
            }
            if dormida {
                ui.label(RichText::new("En reposo: se carga al abrirla").color(p.tenue));
            }
        });
    }
    respuesta
}

fn menu_de_pestana(c: &mut Contexto, p: &Paleta, respuesta: &Response, i: usize, vertical: bool) {
    let id = c.pestanas[i].id;
    let fijada = c.pestanas[i].fijada;
    let hay_cerradas = !c.cerradas.is_empty();
    let otras = c.pestanas.len() > 1;
    let siguientes = c.pestanas[i + 1..].iter().any(|x| !x.fijada);
    respuesta.context_menu(|ui| {
        ui.set_width(250.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut entrada = |ui: &mut Ui, icono, texto: &str, atajo: &str, activa, accion| {
            if iconos::entrada_menu(ui, p, icono, texto, atajo, activa).clicked() {
                c.acciones.push(accion);
                ui.close();
            }
        };
        entrada(ui, Some(Icono::Mas), "Nueva pestaña", "Ctrl+T", true, Accion::NuevaPestana);
        entrada(ui, Some(Icono::Copiar), "Duplicar", "", true, Accion::Duplicar(id));
        let fijar = if fijada {
            (Icono::Desfijar, "Dejar de fijar")
        } else {
            (Icono::Fijar, "Fijar")
        };
        entrada(ui, Some(fijar.0), fijar.1, "", true, Accion::Fijar(id));
        iconos::separador(ui, p);
        entrada(ui, Some(Icono::Cerrar), "Cerrar", "Ctrl+W", true, Accion::CerrarPestana(id));
        entrada(ui, Some(Icono::Nada), "Cerrar las demás", "", otras, Accion::CerrarOtras(id));
        let texto = if vertical { "Cerrar las de abajo" } else { "Cerrar las de la derecha" };
        entrada(ui, Some(Icono::Nada), texto, "", siguientes, Accion::CerrarSiguientes(id));
        entrada(
            ui,
            Some(Icono::Historial),
            "Reabrir la última",
            "Ctrl+Mayús+T",
            hay_cerradas,
            Accion::ReabrirPestana,
        );
        iconos::separador(ui, p);
        let texto = if vertical { "Pestañas arriba" } else { "Pestañas en el lateral" };
        entrada(ui, Some(Icono::Lateral), texto, "", true, Accion::AlternarVerticales);
    });
}

// ----- Marcadores -----

/// Cabecera de la hoja, del mismo color que ella.
pub fn marcadores(ui: &mut Ui, c: &mut Contexto, p: &Paleta, margen: Margin, radios: CornerRadius) {
    let h = p.hoja(&c.pestana().contenido);
    egui::Panel::top("marcadores")
        .exact_size(34.0)
        .show_separator_line(false)
        .frame(Frame::new().fill(p.marco).inner_margin(Margin { top: 0, bottom: 0, ..margen }))
        .show_inside(ui, |ui| {
            let zona = ui.max_rect();
            ui.painter().rect_filled(zona, radios, h.marco);
            ui.painter()
                .hline(zona.x_range(), zona.bottom() - 0.5, Stroke::new(1.0_f32, h.borde));
            let mut ui = ui.new_child(UiBuilder::new().max_rect(zona.shrink2(vec2(6.0, 0.0))));
            let ui = &mut ui;
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let total = c.almacen.marcadores.len();
                for i in 0..total {
                    let (titulo, url) = {
                        let m = &c.almacen.marcadores[i];
                        let titulo = if m.titulo.is_empty() { &m.url } else { &m.titulo };
                        (titulo.clone(), m.url.clone())
                    };
                    let galera = ui.painter().layout_no_wrap(
                        titulo.clone(),
                        FontId::proportional(12.5),
                        h.texto,
                    );
                    let ancho = (galera.size().x + 40.0).min(170.0);
                    if ui.available_width() < ancho + 40.0 {
                        let ayuda = format!("Ver los {total} marcadores");
                        if iconos::boton_medida(ui, &h, Icono::Biblioteca, &ayuda, true, 26.0)
                            .clicked()
                        {
                            c.acciones
                                .push(Accion::MostrarPagina(Contenido::Marcadores));
                        }
                        break;
                    }
                    un_marcador(ui, c, &h, p, &titulo, &url, ancho);
                }
            });
        });
}

fn un_marcador(
    ui: &mut Ui,
    c: &mut Contexto,
    h: &Paleta,
    p: &Paleta,
    titulo: &str,
    url: &str,
    ancho: f32,
) {
    let (zona, respuesta) = ui.allocate_exact_size(vec2(ancho, 26.0), Sense::click());
    if respuesta.hovered() {
        ui.painter().rect_filled(zona, 6.0, h.resalte);
    }
    iconos::foco(ui, h, &respuesta, 6.0);
    let y = zona.center().y;
    let textura = c.estado.iconos.de(ui.ctx(), c.almacen, url);
    let zona_icono = Rect::from_center_size(pos2(zona.left() + 16.0, y), vec2(15.0, 15.0));
    iconos::sitio(ui.painter(), h, zona_icono, textura.as_ref(), url);
    iconos::linea(
        ui.painter(),
        pos2(zona.left() + 30.0, y),
        titulo,
        FontId::proportional(12.5),
        h.texto,
        ancho - 38.0,
    );
    respuesta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, titulo)
    });
    super::paginas::abrir_al_pulsar(ui, c, &respuesta, url);
    respuesta.context_menu(|ui| {
        ui.set_width(230.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        super::paginas::menu_de_enlace(ui, c, p, url);
        iconos::separador(ui, p);
        if iconos::entrada_menu(ui, p, Some(Icono::Papelera), "Quitar marcador", "", true)
            .clicked()
        {
            c.almacen.alternar_marcador(titulo, url);
            ui.close();
        }
    });
    respuesta.on_hover_text(url);
}

// ----- Buscar en la página -----

/// Flota en la esquina de la página para no moverla al abrirse.
pub fn busqueda(ctx: &egui::Context, c: &mut Contexto, p: &Paleta) {
    let zona = c.estado.zona_web;
    let Some(barra) = &mut c.estado.busqueda else {
        return;
    };
    let acciones = &mut *c.acciones;
    egui::Area::new(Id::new("buscar"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(zona.right_top() + vec2(-20.0, 8.0))
        .show(ctx, |ui| {
            Frame::popup(ui.style())
                .corner_radius(CornerRadius::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.add_space(6.0);
                        let respuesta = ui.add(
                            TextEdit::singleline(&mut barra.texto)
                                .hint_text("Buscar en la página")
                                .frame(Frame::NONE)
                                .vertical_align(Align::Center)
                                .min_size(vec2(0.0, 30.0))
                                .desired_width(210.0),
                        );
                        let cuenta = match barra.resultado.as_str() {
                            _ if barra.texto.is_empty() => "",
                            "0/0" => "Nada",
                            otra => otra,
                        };
                        let (hueco, _) = ui.allocate_exact_size(vec2(62.0, 30.0), Sense::hover());
                        ui.painter().text(
                            hueco.right_center() - vec2(8.0, 0.0),
                            egui::Align2::RIGHT_CENTER,
                            cuenta,
                            FontId::proportional(13.0),
                            if cuenta == "Nada" { p.peligro } else { p.tenue },
                        );
                        let hay = !barra.texto.is_empty();
                        if iconos::boton_medida(
                            ui,
                            p,
                            Icono::Arriba,
                            "Anterior (Mayús+Intro)",
                            hay,
                            30.0,
                        )
                        .clicked()
                        {
                            acciones.push(Accion::BuscarSiguiente(-1));
                        }
                        if iconos::boton_medida(ui, p, Icono::Abajo, "Siguiente (Intro)", hay, 30.0)
                            .clicked()
                        {
                            acciones.push(Accion::BuscarSiguiente(1));
                        }
                        if iconos::boton_medida(ui, p, Icono::Cerrar, "Cerrar (Esc)", true, 30.0)
                            .clicked()
                        {
                            acciones.push(Accion::CerrarBusqueda);
                        }
                        if std::mem::take(&mut barra.enfocar) {
                            respuesta.request_focus();
                        }
                        if respuesta.changed() {
                            acciones.push(if barra.texto.is_empty() {
                                Accion::BuscarSiguiente(0)
                            } else {
                                Accion::BuscarSiguiente(1)
                            });
                        }
                        if respuesta.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            let atras = ui.input(|i| i.modifiers.shift);
                            acciones.push(Accion::BuscarSiguiente(if atras { -1 } else { 1 }));
                            respuesta.request_focus();
                        }
                    });
                });
        });
}
