//! Iconos (los Fluent que trae Windows) y los controles básicos de la interfaz.

use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Response, RichText,
    Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::tema::{self, Paleta};

#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
pub enum Icono {
    Atras = 0xE72B,
    Adelante = 0xE72A,
    Recargar = 0xE72C,
    Inicio = 0xE80F,
    Cerrar = 0xE711,
    Mas = 0xE710,
    Menos = 0xE738,
    Estrella = 0xE734,
    EstrellaLlena = 0xE735,
    Candado = 0xE72E,
    Aviso = 0xE7BA,
    Lupa = 0xE721,
    Descarga = 0xE896,
    Menu = 0xE700,
    Escudo = 0xEA18,
    Mundo = 0xE774,
    Arriba = 0xE70E,
    Abajo = 0xE70D,
    Privado = 0xE727,
    Papelera = 0xE74D,
    Ajustes = 0xE713,
    Historial = 0xE81C,
    Biblioteca = 0xE8F1,
    Editar = 0xE70F,
    Copiar = 0xE8C8,
    Camara = 0xE722,
    Imprimir = 0xE749,
    Guardar = 0xE74E,
    Codigo = 0xE943,
    PantallaCompleta = 0xE740,
    Minimizar = 0xE921,
    Maximizar = 0xE922,
    Restaurar = 0xE923,
    CerrarVentana = 0xE8BB,
    Carpeta = 0xE838,
    Archivo = 0xE8A5,
    Fijar = 0xE718,
    Desfijar = 0xE77A,
    Informacion = 0xE946,
    Lateral = 0xE90C,
    Salir = 0xE7E8,
    VentanaNueva = 0xE78B,
    Pincel = 0xE771,
    Rayo = 0xE945,
    Sincronizar = 0xE895,
    Cortar = 0xE8C6,
    Pegar = 0xE77F,
    /// Reserva el hueco del icono para alinear la entrada con sus vecinas.
    Nada = 0x20,
}

impl Icono {
    pub fn texto(self) -> String {
        char::from_u32(self as u32).unwrap_or(' ').to_string()
    }
}

pub fn pintar(pintor: &Painter, centro: Pos2, icono: Icono, tamano: f32, color: Color32) {
    pintor.text(
        centro,
        Align2::CENTER_CENTER,
        icono.texto(),
        FontId::new(tamano, FontFamily::Name("iconos".into())),
        color,
    );
}

/// Una línea de texto centrada en vertical, recortada a `ancho`. Devuelve lo que ocupa.
pub fn linea(
    pintor: &Painter,
    izquierda: Pos2,
    texto: &str,
    fuente: FontId,
    color: Color32,
    ancho: f32,
) -> f32 {
    let mut trabajo =
        egui::text::LayoutJob::simple_singleline(texto.to_owned(), fuente, color);
    trabajo.wrap = egui::text::TextWrapping::truncate_at_width(ancho.max(0.0));
    let galera = pintor.layout_job(trabajo);
    let medida = galera.size();
    pintor.galley(
        pos2(izquierda.x, izquierda.y - medida.y / 2.0),
        galera,
        color,
    );
    medida.x
}

/// Contorno que indica qué control tiene el teclado.
pub fn foco(ui: &Ui, p: &Paleta, respuesta: &Response, radio: f32) {
    if respuesta.has_focus() {
        ui.painter().rect_stroke(
            respuesta.rect,
            radio,
            Stroke::new(1.5_f32, p.acento),
            StrokeKind::Inside,
        );
    }
}

/// Marca de la fila elegida en una lista: una sola para toda la interfaz.
pub fn seleccion(ui: &Ui, p: &Paleta, zona: Rect) {
    ui.painter()
        .rect_filled(zona, 6.0, p.acento.gamma_multiply(0.14));
    let marca = Rect::from_center_size(
        pos2(zona.left() + 1.5, zona.center().y),
        vec2(3.0, zona.height() * 0.5),
    );
    ui.painter().rect_filled(marca, 1.5, p.acento);
}

/// Botón cuadrado con un icono.
pub fn boton(ui: &mut Ui, p: &Paleta, icono: Icono, ayuda: &str, activo: bool) -> Response {
    boton_medida(ui, p, icono, ayuda, activo, 34.0)
}

pub fn boton_medida(
    ui: &mut Ui,
    p: &Paleta,
    icono: Icono,
    ayuda: &str,
    activo: bool,
    lado: f32,
) -> Response {
    let sentido = if activo { Sense::click() } else { Sense::hover() };
    let (zona, respuesta) = ui.allocate_exact_size(vec2(lado, lado), sentido);
    let sobre = ui.ctx().animate_bool_with_time(
        respuesta.id.with("sobre"),
        activo && respuesta.hovered(),
        0.08,
    );
    let radio = 6.0;
    ui.painter()
        .rect_filled(zona, radio, p.resalte.gamma_multiply(sobre));
    let abierto =
        egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&respuesta));
    if abierto || respuesta.is_pointer_button_down_on() {
        ui.painter().rect_filled(zona, radio, p.resalte);
    }
    foco(ui, p, &respuesta, radio);
    let color = if !activo {
        p.tenue.gamma_multiply(0.45)
    } else if icono == Icono::EstrellaLlena {
        if p.oscuro { tema::FARO } else { p.acento }
    } else {
        p.texto
    };
    pintar(ui.painter(), zona.center(), icono, lado * 0.47, color);
    respuesta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, activo, ayuda)
    });
    if ayuda.is_empty() {
        respuesta
    } else {
        respuesta.on_hover_text(ayuda)
    }
}

/// Botón principal de un diálogo o panel: hace lo que el usuario vino a hacer.
pub fn boton_principal(ui: &mut Ui, p: &Paleta, texto: &str, activo: bool) -> Response {
    ui.add_enabled(
        activo,
        egui::Button::new(
            RichText::new(texto)
                .font(tema::semi(14.0))
                .color(p.sobre_acento),
        )
        .fill(p.acento)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(6)),
    )
}

/// Botón secundario, sin contorno.
pub fn boton_texto(ui: &mut Ui, texto: &str) -> Response {
    ui.add(
        egui::Button::new(texto)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(6)),
    )
}

/// Interruptor de encendido y apagado.
pub fn interruptor(ui: &mut Ui, p: &Paleta, valor: &mut bool, nombre: &str) -> Response {
    let (zona, mut respuesta) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if respuesta.clicked() {
        *valor = !*valor;
        respuesta.mark_changed();
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(respuesta.id, *valor, 0.12);
    let pintor = ui.painter();
    let apagado = p.tenue;
    pintor.rect_filled(zona, 11.0, p.acento.gamma_multiply(t));
    if t < 1.0 {
        pintor.rect_stroke(
            zona,
            11.0,
            Stroke::new(1.5_f32, apagado.gamma_multiply(1.0 - t)),
            StrokeKind::Inside,
        );
    }
    let centro = pos2(
        egui::lerp((zona.left() + 11.0)..=(zona.right() - 11.0), t),
        zona.center().y,
    );
    let radio = egui::lerp(5.5..=7.5, t);
    pintor.circle_filled(centro, radio, apagado.lerp_to_gamma(p.sobre_acento, t));
    if respuesta.has_focus() {
        pintor.rect_stroke(
            zona.expand(3.0),
            14.0,
            Stroke::new(1.5_f32, p.acento),
            StrokeKind::Inside,
        );
    }
    respuesta.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *valor, nombre)
    });
    respuesta
}

/// Fila con un texto y su interruptor. Pulsar cualquier parte la cambia.
pub fn fila_interruptor(ui: &mut Ui, p: &Paleta, texto: &str, valor: &mut bool) -> bool {
    ui.horizontal(|ui| {
        ui.set_height(32.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut cambio = interruptor(ui, p, valor, texto).changed();
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let etiqueta =
                    ui.add(
                        egui::Label::new(egui::RichText::new(texto).color(p.texto))
                            .truncate()
                            .sense(Sense::click()),
                    );
                if etiqueta.clicked() {
                    *valor = !*valor;
                    cambio = true;
                }
            });
            cambio
        })
        .inner
    })
    .inner
}

/// Fila de menú: icono, texto y atajo.
pub fn entrada_menu(
    ui: &mut Ui,
    p: &Paleta,
    icono: Option<Icono>,
    texto: &str,
    atajo: &str,
    activa: bool,
) -> Response {
    let ancho = ui.available_width();
    let sentido = if activa { Sense::click() } else { Sense::hover() };
    let (zona, respuesta) = ui.allocate_exact_size(vec2(ancho, 32.0), sentido);
    if activa && respuesta.hovered() {
        ui.painter().rect_filled(zona, 6.0, p.resalte);
    }
    foco(ui, p, &respuesta, 6.0);
    let opacidad = if activa { 1.0 } else { 0.45 };
    let y = zona.center().y;
    let mut x = zona.left() + 12.0;
    if let Some(icono) = icono {
        pintar(
            ui.painter(),
            pos2(x + 7.0, y),
            icono,
            15.0,
            p.tenue.gamma_multiply(opacidad),
        );
        x += 28.0;
    }
    let derecha = if atajo.is_empty() {
        zona.right()
    } else {
        ui.painter()
            .text(
                pos2(zona.right() - 12.0, y),
                Align2::RIGHT_CENTER,
                atajo,
                FontId::proportional(12.0),
                p.tenue,
            )
            .left()
    };
    linea(
        ui.painter(),
        pos2(x, y),
        texto,
        FontId::proportional(14.0),
        p.texto.gamma_multiply(opacidad),
        derecha - x - 10.0,
    );
    respuesta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, activa, texto)
    });
    respuesta
}

/// Línea fina entre grupos de un menú.
pub fn separador(ui: &mut Ui, p: &Paleta) {
    let (zona, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
    ui.painter().hline(
        zona.x_range().shrink(6.0),
        zona.center().y,
        Stroke::new(1.0_f32, p.borde),
    );
}

/// Icono de un sitio o, si aún no se conoce, su inicial.
pub fn sitio(
    pintor: &Painter,
    p: &Paleta,
    zona: Rect,
    icono: Option<&super::sitios::IconoSitio>,
    url: &str,
) {
    if let Some(icono) = icono {
        if icono.oscuro && p.oscuro {
            pintor.rect_filled(zona.expand(2.0), 4.0, p.texto);
        }
        pintor.image(
            icono.textura.id(),
            zona,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        return;
    }
    let inicial: String = crate::direccion::sitio(url)
        .and_then(|s| s.chars().next())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into());
    pintor.rect_filled(zona, zona.width() * 0.28, p.acento.gamma_multiply(0.22));
    pintor.text(
        zona.center(),
        Align2::CENTER_CENTER,
        inicial,
        tema::semi(zona.height() * 0.62),
        p.acento,
    );
}
