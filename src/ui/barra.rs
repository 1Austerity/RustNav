//! Pestañas (arriba o en el lateral), barra de herramientas, dirección, marcadores y
//! buscador en la página.

use egui::text::{CCursor, CCursorRange};
use egui::{
    Align, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout, Margin, Modifiers,
    Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2,
    pos2, vec2,
};

use super::iconos::{self, Icono};
use super::tema::{self, Paleta};
use super::{Contexto, paneles};
use crate::accion::Accion;
use crate::almacen::Almacen;
use crate::pestana::{Contenido, Pestana};

const ID_DIRECCION: &str = "direccion";
const ALTO_PESTANA: f32 = 34.0;
const ANCHO_FIJADA: f32 = 42.0;
const ANCHO_BOTON_VENTANA: f32 = 46.0;
const ANCHO_DIRECCION: f32 = 860.0;
const MAX_SUGERENCIAS: usize = 8;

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

fn zona_de_botones(zona: Rect) -> Rect {
    Rect::from_min_max(
        pos2(zona.right() - 3.0 * ANCHO_BOTON_VENTANA, zona.top()),
        zona.right_bottom(),
    )
}

/// Rótulo de las ventanas privadas. Devuelve el ancho que ocupa.
fn rotulo_privado(ui: &Ui, p: &Paleta, derecha: Pos2) -> f32 {
    let galera = ui
        .painter()
        .layout_no_wrap("Privada".into(), tema::semi(12.5), p.sobre_acento);
    let zona = Rect::from_min_max(
        derecha - vec2(galera.size().x + 34.0, 12.0),
        derecha + vec2(0.0, 12.0),
    );
    ui.painter().rect_filled(zona, 12.0, p.acento);
    iconos::pintar(
        ui.painter(),
        zona.left_center() + vec2(14.0, 0.0),
        Icono::Privado,
        12.0,
        p.sobre_acento,
    );
    let texto = pos2(zona.left() + 25.0, zona.center().y - galera.size().y / 2.0);
    ui.painter().galley(texto, galera, p.sobre_acento);
    zona.width()
}

// ----- Pestañas -----

pub fn tira_de_pestanas(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    egui::Panel::top("pestanas")
        .exact_size(44.0)
        .show_separator_line(false)
        .frame(Frame::new().fill(p.marco))
        .show_inside(ui, |ui| {
            let zona = ui.max_rect();
            arrastre(ui, c, zona, "pestanas");
            let botones = Rect::from_min_max(
                pos2(zona.right() - 3.0 * ANCHO_BOTON_VENTANA, zona.top()),
                pos2(zona.right(), zona.top() + 36.0),
            );
            botones_de_ventana(ui, c, p, botones);
            let mut derecha = botones.left() - 10.0;
            if c.almacen.privado {
                derecha -= rotulo_privado(ui, p, pos2(derecha, zona.center().y)) + 8.0;
            }

            let util = Rect::from_min_max(
                pos2(zona.left() + 6.0, zona.top() + 6.0),
                pos2(derecha, zona.bottom() - 4.0),
            );
            let mut ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(util)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            ui.spacing_mut().item_spacing.x = 2.0;
            paneles::buscador_de_pestanas(&mut ui, c, p);
            ui.add_space(4.0);

            let fijadas = c.pestanas.iter().filter(|x| x.fijada).count() as f32;
            let sueltas = c.pestanas.len() as f32 - fijadas;
            // Queda siempre hueco para el botón «+» y para agarrar la ventana.
            let libre = ui.available_width() - 34.0 - 40.0;
            let ancho = ((libre - fijadas * (ANCHO_FIJADA + 2.0)) / sueltas.max(1.0) - 2.0)
                .clamp(ANCHO_FIJADA, 232.0);
            ScrollArea::horizontal()
                .id_salt("tira")
                .max_width(libre.max(60.0))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .scroll_source(egui::scroll_area::ScrollSource {
                    drag: false,
                    ..Default::default()
                })
                .show(&mut ui, |ui| {
                    ui.horizontal(|ui| lista_de_pestanas(ui, c, p, ancho, false));
                });
            if iconos::boton(&mut ui, p, Icono::Mas, "Nueva pestaña (Ctrl+T)", true).clicked() {
                c.acciones.push(Accion::NuevaPestana);
            }
        });
}

/// Pestañas en una columna a la izquierda de la página.
pub fn lateral(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    let contraida = c.almacen.ajustes.lateral_contraida;
    let ancho = if contraida { 54.0 } else { 236.0 };
    egui::Panel::left("lateral")
        .exact_size(ancho)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::new().fill(p.marco).inner_margin(Margin {
            left: 8,
            right: 4,
            top: 0,
            bottom: 8,
        }))
        .show_inside(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            if fila_nueva_pestana(ui, p, contraida) {
                c.acciones.push(Accion::NuevaPestana);
            }
            ui.add_space(4.0);
            let ancho = ui.available_width();
            ScrollArea::vertical()
                .id_salt("lateral")
                .auto_shrink([false, false])
                .scroll_source(egui::scroll_area::ScrollSource {
                    drag: false,
                    ..Default::default()
                })
                .show(ui, |ui| lista_de_pestanas(ui, c, p, ancho, true));
        });
}

fn fila_nueva_pestana(ui: &mut Ui, p: &Paleta, contraida: bool) -> bool {
    let medida = vec2(ui.available_width(), ALTO_PESTANA);
    let (zona, respuesta) = ui.allocate_exact_size(medida, Sense::click());
    if respuesta.hovered() {
        ui.painter().rect_filled(zona, 9.0, p.resalte);
    }
    iconos::foco(ui, p, &respuesta, 9.0);
    let x = if contraida { zona.center().x } else { zona.left() + 19.0 };
    iconos::pintar(ui.painter(), pos2(x, zona.center().y), Icono::Mas, 14.0, p.texto);
    if !contraida {
        iconos::linea(
            ui.painter(),
            pos2(zona.left() + 36.0, zona.center().y),
            "Nueva pestaña",
            FontId::proportional(13.0),
            p.texto,
            zona.width() - 44.0,
        );
    }
    respuesta.on_hover_text("Nueva pestaña (Ctrl+T)").clicked()
}

fn lista_de_pestanas(ui: &mut Ui, c: &mut Contexto, p: &Paleta, ancho: f32, vertical: bool) {
    let mut zonas: Vec<(u64, Rect)> = Vec::new();
    let mut arrastrada: Option<u64> = None;
    for i in 0..c.pestanas.len() {
        let medida = if c.pestanas[i].fijada && !vertical {
            vec2(ANCHO_FIJADA, ALTO_PESTANA)
        } else {
            vec2(ancho, ALTO_PESTANA)
        };
        let zona = una_pestana(ui, c, p, i, medida, vertical, &mut arrastrada);
        zonas.push((c.pestanas[i].id, zona));
    }

    // Reordenar arrastrando.
    if let Some(id) = arrastrada
        && let Some(puntero) = ui.ctx().input(|i| i.pointer.interact_pos())
        && let Some(destino) = zonas.iter().position(|(otra, z)| {
            let encima = if vertical {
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
    if let Some(textura) = &pestana.icono {
        iconos::sitio(ui.painter(), p, zona, Some(textura), &pestana.url);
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

fn una_pestana(
    ui: &mut Ui,
    c: &mut Contexto,
    p: &Paleta,
    i: usize,
    medida: Vec2,
    vertical: bool,
    arrastrada: &mut Option<u64>,
) -> Rect {
    let id = c.pestanas[i].id;
    // Una pestaña restaurada aún no tiene su icono, pero puede estar guardado.
    if c.pestanas[i].icono.is_none() && c.pestanas[i].contenido == Contenido::Web {
        let url = &c.pestanas[i].url;
        c.pestanas[i].icono = c.estado.iconos.de(ui.ctx(), c.almacen, url);
    }
    // Identidad propia, no por posición: al reordenar, el arrastre sigue a la pestaña.
    let (_, zona) = ui.allocate_space(medida);
    let respuesta = ui.interact(zona, Id::new(("pestana", id)), Sense::click_and_drag());
    let pestana = &c.pestanas[i];
    let activa = i == c.activa;
    let fijada = pestana.fijada;
    let titulo = pestana.titulo_visible();
    let sobre = ui.rect_contains_pointer(zona);
    let solo_icono = medida.x < 64.0;

    let anterior = Id::new("pestana-activa");
    if activa && ui.ctx().data(|d| d.get_temp::<u64>(anterior)) != Some(id) {
        ui.ctx().data_mut(|d| d.insert_temp(anterior, id));
        ui.scroll_to_rect(zona, None);
    }

    if activa {
        ui.painter().rect_filled(zona, 9.0, p.elevada);
        if !p.oscuro {
            ui.painter().rect_stroke(
                zona,
                9.0,
                Stroke::new(1.0_f32, p.borde),
                StrokeKind::Inside,
            );
        }
    } else if sobre {
        ui.painter().rect_filled(zona, 9.0, p.resalte);
    } else if !vertical && i + 1 != c.activa && i + 1 < c.pestanas.len() {
        // Separa dos pestañas en reposo; junto a la activa sobra.
        ui.painter().vline(
            zona.right() + 1.0,
            zona.y_range().shrink(10.0),
            Stroke::new(1.0_f32, p.tenue.gamma_multiply(0.35)),
        );
    }
    iconos::foco(ui, p, &respuesta, 9.0);

    let y = zona.center().y;
    // En el lateral contraído nunca: pulsar el icono de la activa la cerraría.
    let con_cerrar = !fijada
        && if solo_icono { activa && sobre && !vertical } else { activa || sobre };
    let centro_icono = if solo_icono {
        zona.center()
    } else {
        pos2(zona.left() + 19.0, y)
    };
    if !(solo_icono && con_cerrar) {
        let zona_icono = Rect::from_center_size(centro_icono, vec2(16.0, 16.0));
        icono_de_pestana(ui, p, pestana, zona_icono);
        if solo_icono && fijada && !activa && pestana.vista.is_some() {
            // Fijada y cargada: puede avisar de algo, a diferencia de una dormida.
            ui.painter()
                .circle_filled(pos2(zona.center().x, zona.bottom() - 4.0), 1.5, p.acento);
        }
    }

    if !solo_icono {
        let inicio = zona.left() + 36.0;
        let hay_boton = con_cerrar || (vertical && fijada);
        let derecha = zona.right() - if hay_boton { 32.0 } else { 10.0 };
        iconos::linea(
            ui.painter(),
            pos2(inicio, y),
            &titulo,
            FontId::proportional(13.0),
            if activa { p.texto } else { p.tenue },
            derecha - inicio,
        );
        if vertical && fijada {
            let centro = pos2(zona.right() - 17.0, y);
            iconos::pintar(ui.painter(), centro, Icono::Fijar, 11.0, p.tenue);
        }
    }

    let mut cerrar = false;
    if con_cerrar {
        let centro = if solo_icono {
            zona.center()
        } else {
            pos2(zona.right() - 17.0, y)
        };
        let zona_cerrar = Rect::from_center_size(centro, vec2(22.0, 22.0));
        let boton = ui.interact(zona_cerrar, Id::new(("cerrar", id)), Sense::click());
        if boton.hovered() {
            ui.painter().rect_filled(zona_cerrar, 6.0, p.resalte);
        }
        iconos::foco(ui, p, &boton, 6.0);
        iconos::pintar(ui.painter(), centro, Icono::Cerrar, 10.0, p.texto);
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
    }
    if respuesta.dragged() {
        *arrastrada = Some(id);
    }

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

    let pestana = &c.pestanas[i];
    let sitio = crate::direccion::sitio(&pestana.url);
    let dormida = pestana.contenido == Contenido::Web && pestana.vista.is_none();
    if !respuesta.dragged() {
        respuesta.on_hover_ui(|ui| {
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
    zona
}

// ----- Barra de herramientas -----

pub fn herramientas(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    let verticales = c.almacen.ajustes.pestanas_verticales;
    egui::Panel::top("herramientas")
        .exact_size(if verticales { 50.0 } else { 44.0 })
        .show_separator_line(false)
        .frame(Frame::new().fill(p.marco))
        .show_inside(ui, |ui| {
            let zona = ui.max_rect();
            arrastre(ui, c, zona, "herramientas");
            let mut derecha = zona.right() - 8.0;
            if verticales {
                let botones = zona_de_botones(zona);
                botones_de_ventana(ui, c, p, botones);
                derecha = botones.left() - 6.0;
                if c.almacen.privado {
                    derecha -= rotulo_privado(ui, p, pos2(derecha, zona.center().y)) + 8.0;
                }
            }
            // Los botones se apoyan en la pestaña de encima: el aire va debajo.
            let abajo = if verticales { 8.0 } else { 7.0 };
            let util = Rect::from_min_max(
                pos2(zona.left() + 6.0, zona.top() + if verticales { 8.0 } else { 1.0 }),
                pos2(derecha, zona.bottom() - abajo),
            );

            let mut izquierda = ui.new_child(
                UiBuilder::new()
                    .max_rect(util)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            izquierda.spacing_mut().item_spacing.x = 2.0;
            navegacion(&mut izquierda, c, p, verticales);
            let inicio = izquierda.min_rect().right() + 10.0;

            let mut final_ = ui.new_child(
                UiBuilder::new()
                    .id_salt("herramientas-derecha")
                    .max_rect(util)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            final_.spacing_mut().item_spacing.x = 2.0;
            paneles::menu_principal(&mut final_, c, p);
            paneles::descargas(&mut final_, c, p);
            paneles::escudo(&mut final_, c, p);
            let fin = final_.min_rect().left() - 10.0;

            // Centrada y con tope de ancho: en pantallas grandes, una dirección de
            // extremo a extremo no se lee mejor.
            let ancho = (fin - inicio).min(ANCHO_DIRECCION);
            let campo = Rect::from_center_size(
                pos2((inicio + fin) / 2.0, util.center().y),
                vec2(ancho.max(80.0), 34.0),
            );
            campo_direccion(ui, c, p, campo);
        });
}

fn navegacion(ui: &mut Ui, c: &mut Contexto, p: &Paleta, verticales: bool) {
    if verticales {
        let contraida = c.almacen.ajustes.lateral_contraida;
        let ayuda = if contraida {
            "Mostrar los títulos de las pestañas"
        } else {
            "Mostrar solo los iconos de las pestañas"
        };
        if iconos::boton(ui, p, Icono::Lateral, ayuda, true).clicked() {
            c.almacen.ajustes.lateral_contraida = !contraida;
            c.almacen.marcar_ajustes();
        }
        paneles::buscador_de_pestanas(ui, c, p);
    }
    let pestana = c.pestana();
    let (volver, avanzar) = (pestana.puede_volver(), pestana.puede_avanzar());
    let recargable = matches!(
        pestana.contenido,
        Contenido::Web | Contenido::Fallo(_) | Contenido::SinCifrar(_)
    );
    if iconos::boton(ui, p, Icono::Atras, "Atrás (Alt+←)", volver).clicked() {
        c.acciones.push(Accion::Atras);
    }
    if iconos::boton(ui, p, Icono::Adelante, "Adelante (Alt+→)", avanzar).clicked() {
        c.acciones.push(Accion::Adelante);
    }
    if iconos::boton(ui, p, Icono::Recargar, "Recargar (F5)", recargable).clicked() {
        c.acciones.push(Accion::Recargar);
    }
    if iconos::boton(ui, p, Icono::Inicio, "Inicio (Alt+Inicio)", true).clicked() {
        c.acciones.push(Accion::Inicio);
    }
}

// ----- Dirección y sugerencias -----

/// Lo que ofrece la lista que cuelga de la barra de direcciones.
enum Opcion {
    /// Ir a lo escrito, sea dirección o búsqueda.
    Escrito { texto: String, url: url::Url },
    Pestana { id: u64, titulo: String, url: String },
    Visitada { titulo: String, url: String, marcada: bool },
}

fn opciones(texto: &str, pestanas: &[Pestana], activa: usize, almacen: &Almacen) -> Vec<Opcion> {
    let mut salida = Vec::new();
    let Some(url) = crate::direccion::interpretar(texto, almacen.ajustes.buscador) else {
        return salida;
    };
    salida.push(Opcion::Escrito {
        texto: texto.trim().to_owned(),
        url,
    });
    let consulta = texto.trim().to_lowercase();
    let abiertas = pestanas.iter().enumerate().filter(|(i, x)| {
        *i != activa
            && x.contenido == Contenido::Web
            && (x.titulo.to_lowercase().contains(&consulta)
                || x.url.to_lowercase().contains(&consulta))
    });
    salida.extend(abiertas.take(2).map(|(_, x)| Opcion::Pestana {
        id: x.id,
        titulo: x.titulo_visible(),
        url: x.url.clone(),
    }));
    for (titulo, url, marcada) in almacen.sugerencias(texto, MAX_SUGERENCIAS) {
        let repetida = salida
            .iter()
            .any(|o| matches!(o, Opcion::Pestana { url: u, .. } if *u == url));
        if salida.len() < MAX_SUGERENCIAS && !repetida {
            salida.push(Opcion::Visitada {
                titulo,
                url,
                marcada,
            });
        }
    }
    salida
}

impl Opcion {
    fn accion(self) -> Accion {
        match self {
            Opcion::Escrito { texto, .. } => Accion::Ir(texto),
            Opcion::Pestana { id, .. } => Accion::Seleccionar(id),
            Opcion::Visitada { url, .. } => Accion::Ir(url),
        }
    }
}

/// En reposo, el sitio destaca sobre el resto de la dirección: es lo que dice dónde estás.
fn direccion_resaltada(texto: &str, p: &Paleta, editando: bool) -> egui::text::LayoutJob {
    let fuente = FontId::proportional(14.0);
    let formato = |color| egui::TextFormat::simple(fuente.clone(), color);
    let mut trabajo = egui::text::LayoutJob::default();
    trabajo.wrap.max_rows = 1;
    trabajo.wrap.max_width = f32::INFINITY;
    let corte = texto
        .find("://")
        .filter(|_| !editando)
        .map(|i| i + 3)
        .map(|inicio| {
            let fin = texto[inicio..]
                .find(['/', '?', '#'])
                .map_or(texto.len(), |i| inicio + i);
            (inicio, fin)
        });
    if let Some((inicio, fin)) = corte {
        trabajo.append(&texto[..inicio], 0.0, formato(p.tenue));
        trabajo.append(&texto[inicio..fin], 0.0, formato(p.texto));
        trabajo.append(&texto[fin..], 0.0, formato(p.tenue));
    } else {
        trabajo.append(texto, 0.0, formato(p.texto));
    }
    trabajo
}

fn campo_direccion(ui: &mut Ui, c: &mut Contexto, p: &Paleta, zona: Rect) {
    let id = Id::new(ID_DIRECCION);
    let ctx = ui.ctx().clone();
    let tenia_foco = ctx.memory(|m| m.has_focus(id));
    c.estado.zona_campo = zona;

    let pestana = c.pestana();
    let visible = pestana.direccion_visible();
    let zoom = pestana.zoom;
    let es_web = pestana.contenido == Contenido::Web;
    if !c.estado.editando && !tenia_foco {
        c.estado.direccion.clone_from(&visible);
    }

    // Teclas de la lista de sugerencias, antes de que las tome el campo de texto.
    let mut enviar = false;
    if tenia_foco {
        let total = opciones(&c.estado.direccion, c.pestanas, c.activa, c.almacen).len();
        ctx.input_mut(|i| {
            let actual = c.estado.sugerencia.unwrap_or(0);
            if total > 0 && i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                c.estado.sugerencia = Some((actual + 1) % total);
                c.estado.editando = true;
            }
            if total > 0 && i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                c.estado.sugerencia = Some((actual + total - 1) % total);
                c.estado.editando = true;
            }
            enviar = i.key_pressed(Key::Enter);
        });
    }

    let fondo = ui.interact(zona, id.with("fondo"), Sense::click());
    let encendido = ctx.animate_bool_with_time(id.with("foco"), tenia_foco, 0.10);
    ui.painter().rect_filled(zona, 10.0, p.elevada);
    let contorno = if tenia_foco || !p.oscuro { p.borde } else { p.elevada };
    ui.painter().rect_stroke(
        zona,
        10.0,
        Stroke::new(
            1.0 + 0.8 * encendido,
            contorno.lerp_to_gamma(p.acento, encendido),
        ),
        StrokeKind::Inside,
    );
    if fondo.clicked() {
        c.estado.pedir_foco = true;
    }
    if fondo.hovered() {
        ctx.set_cursor_icon(CursorIcon::Text);
    }

    let mut interior = ui.new_child(
        UiBuilder::new()
            .max_rect(zona.shrink2(vec2(4.0, 2.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    let ui = &mut interior;
    ui.spacing_mut().item_spacing.x = 4.0;
    paneles::sitio(ui, c, p, &visible);

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if es_web && !c.pestana().url.is_empty() {
            let marcada = c.almacen.es_marcador(&c.pestana().url);
            let (icono, ayuda) = if marcada {
                (Icono::EstrellaLlena, "Quitar de marcadores (Ctrl+D)")
            } else {
                (Icono::Estrella, "Guardar en marcadores (Ctrl+D)")
            };
            if iconos::boton_medida(ui, p, icono, ayuda, true, 28.0).clicked() {
                c.acciones.push(Accion::AlternarMarcador);
            }
        }
        if es_web && (zoom - c.almacen.ajustes.zoom_predeterminado).abs() > 0.001 {
            let texto = RichText::new(format!("{:.0} %", zoom * 100.0)).small();
            let boton = egui::Button::new(texto)
                .stroke(Stroke::NONE)
                .min_size(vec2(0.0, 24.0));
            if ui
                .add(boton)
                .on_hover_text("Volver al tamaño normal (Ctrl+0)")
                .clicked()
            {
                c.acciones.push(Accion::ZoomNormal);
            }
        }

        let mut disponer = |ui: &Ui, texto: &dyn egui::TextBuffer, _: f32| {
            let trabajo = direccion_resaltada(texto.as_str(), p, tenia_foco);
            ui.fonts_mut(|f| f.layout_job(trabajo))
        };
        let pista = format!(
            "Busca con {} o escribe una dirección",
            c.almacen.ajustes.buscador.nombre()
        );
        let salida = TextEdit::singleline(&mut c.estado.direccion)
            .id(id)
            .hint_text(RichText::new(pista).color(p.tenue))
            .frame(Frame::NONE)
            .desired_width(ui.available_width())
            .vertical_align(Align::Center)
            .layouter(&mut disponer)
            .show(ui);
        let respuesta = salida.response.response;

        if std::mem::take(&mut c.estado.pedir_foco) {
            respuesta.request_focus();
            seleccionar_todo(ui.ctx(), id, &c.estado.direccion);
        }
        if respuesta.gained_focus() {
            seleccionar_todo(ui.ctx(), id, &c.estado.direccion);
            c.estado.sugerencia = None;
        }
        if respuesta.changed() {
            // La lista aparece al escribir, no al entrar en el campo.
            c.estado.editando = true;
            c.estado.sugerencia = None;
        }
        if respuesta.lost_focus() {
            let sobre_lista = c.estado.zona_sugerencias.is_some_and(|z| {
                ui.ctx()
                    .input(|i| i.pointer.interact_pos().is_some_and(|x| z.contains(x)))
            });
            if enviar {
                let elegida = c.estado.sugerencia.unwrap_or(0);
                let opcion = opciones(&c.estado.direccion, c.pestanas, c.activa, c.almacen)
                    .into_iter()
                    .nth(elegida);
                c.acciones.push(match opcion {
                    Some(opcion) => opcion.accion(),
                    None => Accion::Ir(c.estado.direccion.clone()),
                });
            }
            if enviar || !sobre_lista {
                c.estado.editando = false;
                c.estado.sugerencia = None;
            }
        }
    });
}

fn seleccionar_todo(ctx: &egui::Context, id: Id, texto: &str) {
    let mut estado = TextEdit::load_state(ctx, id).unwrap_or_default();
    estado.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(0),
        CCursor::new(texto.chars().count()),
    )));
    TextEdit::store_state(ctx, id, estado);
}

pub fn sugerencias(ctx: &egui::Context, c: &mut Contexto, p: &Paleta) {
    let lista = if c.estado.editando && !c.pantalla_completa {
        opciones(&c.estado.direccion, c.pestanas, c.activa, c.almacen)
    } else {
        Vec::new()
    };
    if lista.is_empty() {
        c.estado.zona_sugerencias = None;
        return;
    }
    let campo = c.estado.zona_campo;
    let elegida = c.estado.sugerencia.unwrap_or(0);
    let area = egui::Area::new(Id::new("sugerencias"))
        .order(egui::Order::Foreground)
        .fixed_pos(campo.left_bottom() + vec2(0.0, 5.0))
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(campo.width() - 14.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, opcion) in lista.into_iter().enumerate() {
                    if fila_sugerencia(ui, c, p, &opcion, i == elegida) {
                        c.acciones.push(opcion.accion());
                        c.estado.editando = false;
                    }
                }
            });
        });
    c.estado.zona_sugerencias = Some(area.response.rect);
}

fn fila_sugerencia(
    ui: &mut Ui,
    c: &mut Contexto,
    p: &Paleta,
    opcion: &Opcion,
    elegida: bool,
) -> bool {
    let (zona, respuesta) =
        ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    if elegida {
        ui.painter()
            .rect_filled(zona, 8.0, p.acento.gamma_multiply(0.18));
    } else if respuesta.hovered() {
        ui.painter().rect_filled(zona, 8.0, p.resalte);
    }
    let y = zona.center().y;
    let zona_icono = Rect::from_center_size(pos2(zona.left() + 20.0, y), vec2(16.0, 16.0));
    let mut detalle = String::new();
    let mut derecha = zona.right() - 12.0;
    let titulo = match opcion {
        Opcion::Escrito { texto, url } => {
            let buscador = c.almacen.ajustes.buscador;
            let busca = url.as_str().starts_with(buscador.base())
                && !texto.contains("://");
            let icono = if busca { Icono::Lupa } else { Icono::Mundo };
            iconos::pintar(ui.painter(), zona_icono.center(), icono, 15.0, p.tenue);
            detalle = if busca {
                format!("Buscar con {}", buscador.nombre())
            } else {
                "Abrir dirección".into()
            };
            texto.clone()
        },
        Opcion::Pestana { titulo, url, .. } | Opcion::Visitada { titulo, url, .. } => {
            let textura = c.estado.iconos.de(ui.ctx(), c.almacen, url);
            iconos::sitio(ui.painter(), p, zona_icono, textura.as_ref(), url);
            if titulo.is_empty() {
                crate::direccion::legible(url)
            } else {
                detalle = crate::direccion::legible(url);
                titulo.clone()
            }
        },
    };
    match opcion {
        Opcion::Pestana { .. } => {
            derecha = ui
                .painter()
                .text(
                    pos2(derecha, y),
                    egui::Align2::RIGHT_CENTER,
                    "Ir a la pestaña abierta",
                    FontId::proportional(12.5),
                    p.acento,
                )
                .left()
                - 10.0;
        },
        Opcion::Visitada { marcada: true, .. } => {
            iconos::pintar(
                ui.painter(),
                pos2(derecha - 6.0, y),
                Icono::EstrellaLlena,
                12.0,
                if p.oscuro { tema::FARO } else { p.acento },
            );
            derecha -= 22.0;
        },
        _ => {},
    }
    let x = zona.left() + 40.0;
    let ocupado = iconos::linea(
        ui.painter(),
        pos2(x, y),
        &titulo,
        FontId::proportional(14.0),
        p.texto,
        derecha - x,
    );
    iconos::linea(
        ui.painter(),
        pos2(x + ocupado + 10.0, y),
        &detalle,
        FontId::proportional(12.5),
        p.tenue,
        derecha - x - ocupado - 10.0,
    );
    respuesta.clicked()
}

// ----- Marcadores -----

pub fn marcadores(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    egui::Panel::top("marcadores")
        .exact_size(32.0)
        .show_separator_line(false)
        .frame(Frame::new().fill(p.marco).inner_margin(Margin {
            left: 8,
            right: 8,
            top: 0,
            bottom: 6,
        }))
        .show_inside(ui, |ui| {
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
                        p.texto,
                    );
                    let ancho = (galera.size().x + 40.0).min(170.0);
                    if ui.available_width() < ancho + 40.0 {
                        let ayuda = format!("Ver los {total} marcadores");
                        if iconos::boton_medida(ui, p, Icono::Biblioteca, &ayuda, true, 26.0)
                            .clicked()
                        {
                            c.acciones
                                .push(Accion::MostrarPagina(Contenido::Marcadores));
                        }
                        break;
                    }
                    un_marcador(ui, c, p, &titulo, &url, ancho);
                }
            });
        });
}

fn un_marcador(ui: &mut Ui, c: &mut Contexto, p: &Paleta, titulo: &str, url: &str, ancho: f32) {
    let (zona, respuesta) = ui.allocate_exact_size(vec2(ancho, 26.0), Sense::click());
    if respuesta.hovered() {
        ui.painter().rect_filled(zona, 7.0, p.resalte);
    }
    iconos::foco(ui, p, &respuesta, 7.0);
    let y = zona.center().y;
    let textura = c.estado.iconos.de(ui.ctx(), c.almacen, url);
    let zona_icono = Rect::from_center_size(pos2(zona.left() + 16.0, y), vec2(15.0, 15.0));
    iconos::sitio(ui.painter(), p, zona_icono, textura.as_ref(), url);
    iconos::linea(
        ui.painter(),
        pos2(zona.left() + 30.0, y),
        titulo,
        FontId::proportional(12.5),
        p.texto,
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
                .corner_radius(CornerRadius::same(12))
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
