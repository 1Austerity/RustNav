//! A dónde ir: el único campo en el que se escribe. Sirve para abrir una dirección, buscar,
//! cambiar de pestaña y dar órdenes al navegador. Se despliega desde la hoja de la pestaña
//! activa; en la pestaña nueva es el campo grande de la propia página.

use egui::text::{CCursor, CCursorRange};
use egui::{
    Align, FontId, Frame, Id, Key, Layout, Modifiers, Rect, RichText, Sense, Stroke, TextEdit, Ui,
    UiBuilder, pos2, vec2,
};

use super::iconos::{self, Icono};
use super::tema::{self, Paleta};
use super::{Contexto, paginas};
use crate::accion::Accion;
use crate::pestana::Contenido;

const ID_CAMPO: &str = "direccion";
const ANCHO_MINIMO: f32 = 640.0;
const ALTO_CAMPO: f32 = 44.0;
const ALTO_FILA: f32 = 36.0;
const MAX_FILAS: usize = 8;

// ----- Lo que se ofrece -----

enum Opcion {
    /// Ir a lo escrito, sea dirección o búsqueda.
    Escrito { texto: String, url: url::Url },
    Pestana { id: u64, titulo: String, url: String },
    Orden(&'static Orden),
    Visitada { titulo: String, url: String, marcada: bool },
}

struct Orden {
    icono: Icono,
    nombre: &'static str,
    atajo: &'static str,
    /// Necesita una web en la pestaña.
    con_web: bool,
    accion: fn() -> Accion,
}

const ORDENES: [Orden; 14] = [
    orden(Icono::Ajustes, "Abrir los ajustes", "Ctrl+,", false, || {
        Accion::MostrarPagina(Contenido::Ajustes)
    }),
    orden(Icono::Historial, "Abrir el historial", "Ctrl+H", false, || {
        Accion::MostrarPagina(Contenido::Historial)
    }),
    orden(Icono::Descarga, "Abrir las descargas", "Ctrl+J", false, || {
        Accion::MostrarPagina(Contenido::Descargas)
    }),
    orden(Icono::Estrella, "Abrir los marcadores", "Ctrl+Mayús+O", false, || {
        Accion::MostrarPagina(Contenido::Marcadores)
    }),
    orden(Icono::VentanaNueva, "Nueva ventana", "Ctrl+N", false, || Accion::NuevaVentana),
    orden(Icono::Privado, "Nueva ventana privada", "Ctrl+Mayús+N", false, || {
        Accion::VentanaPrivada
    }),
    orden(Icono::Historial, "Reabrir la última pestaña", "Ctrl+Mayús+T", false, || {
        Accion::ReabrirPestana
    }),
    orden(Icono::Lateral, "Cambiar las pestañas de lado", "", false, || {
        Accion::AlternarVerticales
    }),
    orden(Icono::PantallaCompleta, "Pantalla completa", "F11", false, || {
        Accion::PantallaCompleta
    }),
    orden(Icono::Lupa, "Buscar en la página", "Ctrl+F", true, || Accion::AbrirBusqueda),
    orden(Icono::Imprimir, "Imprimir la página", "Ctrl+P", true, || Accion::Imprimir),
    orden(Icono::Camara, "Capturar la página", "Ctrl+Mayús+S", true, || {
        Accion::CapturaPantalla
    }),
    orden(Icono::Guardar, "Guardar la página", "Ctrl+S", true, || Accion::GuardarPagina),
    orden(Icono::Codigo, "Ver el código de la página", "Ctrl+U", true, || Accion::VerCodigo),
];

const fn orden(
    icono: Icono,
    nombre: &'static str,
    atajo: &'static str,
    con_web: bool,
    accion: fn() -> Accion,
) -> Orden {
    Orden { icono, nombre, atajo, con_web, accion }
}

impl Orden {
    /// Lo escrito es el principio del nombre o de una de sus palabras con contenido.
    fn responde(&self, consulta: &str) -> bool {
        let nombre = sin_tildes(self.nombre);
        nombre.starts_with(consulta)
            || nombre
                .split(' ')
                .any(|palabra| palabra.len() > 3 && palabra.starts_with(consulta))
    }
}

fn sin_tildes(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' => 'u',
            otra => otra,
        })
        .collect()
}

fn opciones(c: &Contexto) -> Vec<Opcion> {
    let texto = c.estado.direccion.as_str();
    let mut salida = Vec::new();
    let Some(url) = crate::direccion::interpretar(texto, c.almacen.ajustes.buscador) else {
        return salida;
    };
    salida.push(Opcion::Escrito { texto: texto.trim().to_owned(), url });
    let consulta = texto.trim().to_lowercase();
    let abiertas = c.pestanas.iter().enumerate().filter(|(i, x)| {
        *i != c.activa
            && x.contenido == Contenido::Web
            && (x.titulo.to_lowercase().contains(&consulta)
                || x.url.to_lowercase().contains(&consulta))
    });
    salida.extend(abiertas.take(2).map(|(_, x)| Opcion::Pestana {
        id: x.id,
        titulo: x.titulo_visible(),
        url: x.url.clone(),
    }));
    let hay_web = c.pestana().contenido == Contenido::Web;
    let clave = sin_tildes(&consulta);
    if clave.chars().count() >= 3 {
        let ordenes = ORDENES
            .iter()
            .filter(|o| (hay_web || !o.con_web) && o.responde(&clave));
        salida.extend(ordenes.take(2).map(Opcion::Orden));
    }
    for (titulo, url, marcada) in c.almacen.sugerencias(texto, MAX_FILAS) {
        let repetida = salida
            .iter()
            .any(|o| matches!(o, Opcion::Pestana { url: u, .. } if *u == url));
        if salida.len() < MAX_FILAS && !repetida {
            salida.push(Opcion::Visitada { titulo, url, marcada });
        }
    }
    salida
}

/// Antes de escribir nada: tus marcadores y lo que más visitas.
fn habituales(c: &Contexto) -> Vec<Opcion> {
    let aqui = &c.pestana().url;
    paginas::elegir_accesos(c, MAX_FILAS - 2)
        .into_iter()
        .filter(|a| a.url != *aqui)
        .map(|a| Opcion::Visitada { titulo: a.titulo, url: a.url, marcada: a.marcador })
        .collect()
}

impl Opcion {
    fn accion(self) -> Accion {
        match self {
            Opcion::Escrito { texto, .. } => Accion::Ir(texto),
            Opcion::Pestana { id, .. } => Accion::Seleccionar(id),
            Opcion::Orden(orden) => (orden.accion)(),
            Opcion::Visitada { url, .. } => Accion::Ir(url),
        }
    }
}

// ----- El campo -----

/// Mientras no se cambia, el sitio destaca sobre el resto: es lo que dice dónde estás.
fn resaltada(texto: &str, p: &Paleta, fuente: FontId, editando: bool) -> egui::text::LayoutJob {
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

/// El campo de texto con sus teclas. Ocupa el ancho que quede en `ui`.
pub fn campo(ui: &mut Ui, c: &mut Contexto, p: &Paleta, tamano: f32) {
    let id = Id::new(ID_CAMPO);
    let ctx = ui.ctx().clone();
    let mut enviar = false;

    // Las teclas de la lista, antes de que las tome el campo de texto.
    if ctx.memory(|m| m.has_focus(id)) {
        let total = lista(c).len();
        ctx.input_mut(|i| {
            let actual = c.estado.sugerencia.or(c.estado.editando.then_some(0));
            if total > 0 && i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                c.estado.sugerencia = Some(actual.map_or(0, |n| (n + 1) % total));
            }
            if total > 0 && i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                c.estado.sugerencia = Some(actual.map_or(total - 1, |n| (n + total - 1) % total));
            }
            enviar = i.key_pressed(Key::Enter);
        });
    }

    let fuente = FontId::proportional(tamano);
    let editando = c.estado.editando;
    let mut disponer = |ui: &Ui, texto: &dyn egui::TextBuffer, _: f32| {
        let trabajo = resaltada(texto.as_str(), p, fuente.clone(), editando);
        ui.fonts_mut(|f| f.layout_job(trabajo))
    };
    let pista = format!(
        "Busca con {} o escribe una dirección",
        c.almacen.ajustes.buscador.nombre()
    );
    let respuesta = TextEdit::singleline(&mut c.estado.direccion)
        .id(id)
        .hint_text(RichText::new(pista).size(tamano).color(p.tenue))
        .frame(Frame::NONE)
        .desired_width(ui.available_width())
        .vertical_align(Align::Center)
        .layouter(&mut disponer)
        .show(ui)
        .response
        .response;

    // En la primera pasada de un panel nuevo, egui solo lo mide: aún no admite el teclado.
    if c.estado.pedir_foco && !ui.is_sizing_pass() {
        c.estado.pedir_foco = false;
        respuesta.request_focus();
        seleccionar_todo(&ctx, id, &c.estado.direccion);
    }
    if respuesta.changed() {
        c.estado.editando = true;
        c.estado.sugerencia = None;
    }
    if respuesta.lost_focus() && enviar {
        let elegida = c.estado.sugerencia.or(c.estado.editando.then_some(0));
        let opcion = elegida.and_then(|i| lista(c).into_iter().nth(i));
        let accion = match opcion {
            Some(opcion) => Some(opcion.accion()),
            None if c.estado.direccion.trim().is_empty() => None,
            None => Some(Accion::Ir(c.estado.direccion.clone())),
        };
        if let Some(accion) = accion {
            c.acciones.push(accion);
            c.estado.cerrar_campo();
        }
    }
}

fn seleccionar_todo(ctx: &egui::Context, id: Id, texto: &str) {
    let mut estado = TextEdit::load_state(ctx, id).unwrap_or_default();
    estado.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(0),
        CCursor::new(texto.chars().count()),
    )));
    TextEdit::store_state(ctx, id, estado);
}

// ----- El despliegue -----

fn lista(c: &Contexto) -> Vec<Opcion> {
    if c.estado.editando {
        opciones(c)
    } else if c.estado.campo_abierto {
        habituales(c)
    } else {
        Vec::new()
    }
}

/// Dibuja el campo desplegado sobre la página o, en la pestaña nueva, solo su lista.
pub fn dibujar(ctx: &egui::Context, c: &mut Contexto, p: &Paleta) {
    let en_inicio = c.pestana().contenido == Contenido::Inicio && !c.pantalla_completa;
    // Un clic rápido llega entero en un fotograma: el que abre el campo no debe cerrarlo.
    let recien_abierto = !en_inicio && c.estado.pedir_foco && !c.estado.campo_abierto;
    if en_inicio {
        c.estado.campo_abierto = false;
    } else if recien_abierto {
        c.estado.campo_abierto = true;
        c.estado.editando = false;
        c.estado.sugerencia = None;
        c.estado.direccion = c.pestana().direccion_visible();
    }
    let filas = lista(c);
    let visible = c.estado.campo_abierto || (en_inicio && !filas.is_empty());
    if !visible {
        return;
    }

    let ventana = ctx.content_rect();
    let zona = if en_inicio {
        let campo = c.estado.zona_campo;
        Rect::from_min_size(campo.left_bottom() + vec2(0.0, 6.0), vec2(campo.width(), 0.0))
    } else {
        // Sale de la hoja: el texto queda donde se ha pulsado.
        let hoja = if c.pantalla_completa { Rect::NOTHING } else { c.estado.zona_campo };
        let ancho = hoja.width().max(ANCHO_MINIMO).min(ventana.width() - 16.0);
        let x = if hoja.is_positive() { hoja.left() } else { ventana.center().x - ancho / 2.0 };
        let x = x.clamp(8.0, (ventana.right() - ancho - 8.0).max(8.0));
        Rect::from_min_size(pos2(x, 5.0), vec2(ancho, 0.0))
    };

    let elegida = c.estado.sugerencia.or(c.estado.editando.then_some(0));
    let area = egui::Area::new(Id::new("destino"))
        .order(egui::Order::Foreground)
        .fixed_pos(zona.min)
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(zona.width() - 14.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                if !en_inicio {
                    fila_del_campo(ui, c, p);
                    if !filas.is_empty() {
                        iconos::separador(ui, p);
                    }
                }
                for (i, opcion) in filas.into_iter().enumerate() {
                    if fila(ui, c, p, &opcion, elegida == Some(i)) {
                        c.acciones.push(opcion.accion());
                        c.estado.cerrar_campo();
                    }
                }
            });
        });

    let fuera = ctx.input(|i| {
        !recien_abierto
            && i.pointer.any_pressed()
            && i.pointer.interact_pos().is_some_and(|x| {
                !area.response.rect.contains(x) && !(en_inicio && c.estado.zona_campo.contains(x))
            })
    });
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        c.estado.cerrar_campo();
        c.acciones.push(Accion::VolverALaPagina);
    } else if fuera && en_inicio {
        // Lo escrito sigue en el campo; solo se recoge la lista.
        c.estado.editando = false;
        c.estado.sugerencia = None;
    } else if fuera {
        c.estado.cerrar_campo();
    }
}

fn fila_del_campo(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    let (zona, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), ALTO_CAMPO), Sense::hover());
    let icono = if c.estado.editando { Icono::Lupa } else { Icono::Mundo };
    let centro = pos2(zona.left() + 20.0, zona.center().y);
    iconos::pintar(ui.painter(), centro, icono, 16.0, p.acento);
    let texto = zona.with_min_x(zona.left() + 40.0).with_max_x(zona.right() - 12.0);
    let mut hijo = ui.new_child(
        UiBuilder::new()
            .max_rect(texto)
            .layout(Layout::left_to_right(Align::Center)),
    );
    campo(&mut hijo, c, p, 15.5);
}

fn fila(ui: &mut Ui, c: &mut Contexto, p: &Paleta, opcion: &Opcion, elegida: bool) -> bool {
    let (zona, respuesta) =
        ui.allocate_exact_size(vec2(ui.available_width(), ALTO_FILA), Sense::click());
    if elegida {
        iconos::seleccion(ui, p, zona);
    } else if respuesta.hovered() {
        ui.painter().rect_filled(zona, 6.0, p.resalte);
    }
    let y = zona.center().y;
    let zona_icono = Rect::from_center_size(pos2(zona.left() + 20.0, y), vec2(16.0, 16.0));
    let mut detalle = String::new();
    let mut derecha = zona.right() - 12.0;
    let titulo = match opcion {
        Opcion::Escrito { texto, url } => {
            let buscador = c.almacen.ajustes.buscador;
            let busca = url.as_str().starts_with(buscador.base()) && !texto.contains("://");
            let icono = if busca { Icono::Lupa } else { Icono::Mundo };
            iconos::pintar(ui.painter(), zona_icono.center(), icono, 15.0, p.tenue);
            detalle = if busca {
                format!("Buscar con {}", buscador.nombre())
            } else {
                "Abrir dirección".into()
            };
            texto.clone()
        },
        Opcion::Orden(orden) => {
            iconos::pintar(ui.painter(), zona_icono.center(), orden.icono, 15.0, p.acento);
            orden.nombre.to_owned()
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
    let mut nota = |texto: &str, color| {
        let escrito = ui.painter().text(
            pos2(derecha, y),
            egui::Align2::RIGHT_CENTER,
            texto,
            FontId::proportional(12.5),
            color,
        );
        derecha = escrito.left() - 10.0;
    };
    match opcion {
        Opcion::Pestana { .. } => nota("Ir a la pestaña abierta", p.acento),
        Opcion::Orden(orden) => nota(orden.atajo, p.tenue),
        Opcion::Visitada { marcada: true, .. } => {
            let color = if p.oscuro { tema::FARO } else { p.acento };
            iconos::pintar(ui.painter(), pos2(derecha - 6.0, y), Icono::EstrellaLlena, 12.0, color);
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
    respuesta.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, elegida, &titulo)
    });
    respuesta.clicked()
}

// ----- El campo de la pestaña nueva -----

/// El mismo campo, grande y siempre a la vista, con la elección del buscador al lado.
pub fn campo_de_inicio(ui: &mut Ui, c: &mut Contexto, p: &Paleta, zona: Rect) {
    let id = Id::new(ID_CAMPO);
    c.estado.zona_campo = zona;
    let con_foco = ui.ctx().memory(|m| m.has_focus(id));
    let fondo = ui.interact(zona, id.with("fondo"), Sense::click());
    if fondo.clicked() {
        c.estado.pedir_foco = true;
    }
    if fondo.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    ui.painter()
        .add(p.sombra().as_shape(zona, egui::CornerRadius::same(10)));
    ui.painter().rect_filled(zona, 10.0, p.elevada);
    let contorno = if con_foco { (2.0_f32, p.acento) } else { (1.0_f32, p.borde) };
    ui.painter().rect_stroke(
        zona,
        10.0,
        Stroke::new(contorno.0, contorno.1),
        egui::StrokeKind::Inside,
    );
    let icono = pos2(zona.left() + 28.0, zona.center().y);
    iconos::pintar(ui.painter(), icono, Icono::Lupa, 17.0, p.acento);

    let mut derecha = ui.new_child(
        UiBuilder::new()
            .id_salt("elegir-buscador")
            .max_rect(zona.shrink2(vec2(10.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    elegir_buscador(&mut derecha, c, p);
    let limite = derecha.min_rect().left() - 10.0;
    let texto = zona.with_min_x(zona.left() + 52.0).with_max_x(limite);
    let mut hijo = ui.new_child(
        UiBuilder::new()
            .max_rect(texto)
            .layout(Layout::left_to_right(Align::Center)),
    );
    campo(&mut hijo, c, p, 17.0);
}

/// El buscador se elige aquí mismo, sin pasar por Ajustes.
fn elegir_buscador(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    use crate::almacen::Buscador;
    let actual = c.almacen.ajustes.buscador;
    let texto = ui
        .painter()
        .layout_no_wrap(actual.nombre().into(), tema::semi(13.0), p.texto);
    let medida = texto.size();
    let (boton, respuesta) = ui.allocate_exact_size(vec2(medida.x + 38.0, 36.0), Sense::click());
    if respuesta.hovered() {
        ui.painter().rect_filled(boton, 6.0, p.resalte);
    }
    iconos::foco(ui, p, &respuesta, 6.0);
    let y = boton.center().y;
    ui.painter()
        .galley(pos2(boton.left() + 12.0, y - medida.y / 2.0), texto, p.texto);
    let flecha = pos2(boton.right() - 14.0, y + 1.0);
    iconos::pintar(ui.painter(), flecha, Icono::Abajo, 9.0, p.tenue);
    let respuesta = respuesta.on_hover_text("Elegir el buscador");
    egui::Popup::menu(&respuesta)
        .align(egui::RectAlign::BOTTOM_END)
        .gap(6.0)
        .show(|ui| {
            ui.set_width(190.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            for opcion in Buscador::TODOS {
                let marca = if opcion == actual { "Actual" } else { "" };
                if iconos::entrada_menu(ui, p, None, opcion.nombre(), marca, true).clicked() {
                    c.almacen.ajustes.buscador = opcion;
                    c.almacen.marcar_ajustes();
                    ui.close();
                }
            }
        });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_ordenes_responden_a_sus_palabras() {
        let nombres = |consulta: &str| -> Vec<&str> {
            ORDENES
                .iter()
                .filter(|o| o.responde(&sin_tildes(consulta)))
                .map(|o| o.nombre)
                .collect()
        };
        assert_eq!(nombres("ajus"), ["Abrir los ajustes"]);
        assert_eq!(nombres("código"), ["Ver el código de la página"]);
        assert_eq!(nombres("codigo"), ["Ver el código de la página"]);
        // Los artículos no cuentan: casi cualquier búsqueda los lleva.
        assert!(nombres("las").is_empty());
        assert!(nombres("el tiempo").is_empty());
    }
}
