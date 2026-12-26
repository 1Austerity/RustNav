//! Páginas internas: inicio, historial, marcadores, descargas y ajustes.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{DateTime, Datelike, Local, Timelike};
use egui::{
    Align, Color32, FontId, Frame, Key, Label, Layout, Margin, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2, vec2,
};
use url::Url;

use super::iconos::{self, Icono};
use super::tema::{self, Paleta, TEMAS};
use super::{Contexto, carta, destino, paneles};
use crate::accion::Accion;
use crate::almacen::{Ajustes, Buscador, NOMBRE_APP, Tema};
use crate::bloqueador::{Bloqueador, LISTAS};
use crate::descargas::{self, Descarga, Estado};
use crate::direccion;
use crate::pestana::Contenido;

const ANCHO_PAGINA: f32 = 1000.0;
const ANCHO_INDICE: f32 = 210.0;
const ANCHO_INICIO: f32 = 980.0;
pub const SECCION_PRIVACIDAD: usize = 2;

const MESES: [&str; 12] = [
    "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre",
    "octubre", "noviembre", "diciembre",
];
const DIAS: [&str; 7] = [
    "lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo",
];

pub fn dibujar(ui: &mut Ui, c: &mut Contexto, p: &Paleta, zona: Rect) {
    match c.pestana().contenido.clone() {
        Contenido::Web => {},
        Contenido::Inicio => inicio(ui, c, p, zona),
        Contenido::Codigo(codigo) => codigo_fuente(ui, p, &codigo),
        Contenido::Fallo(motivo) => fallo(ui, c, p, &motivo),
        Contenido::SinCifrar(url) => sin_cifrar(ui, c, p, &url),
        Contenido::Ajustes => ajustes(ui, c, p, zona),
        Contenido::Historial => biblioteca(ui, c, p, zona, 0, historial),
        Contenido::Marcadores => biblioteca(ui, c, p, zona, 1, marcadores),
        Contenido::Descargas => biblioteca(ui, c, p, zona, 2, lista_descargas),
    }
}

fn fecha_larga(dia: chrono::NaiveDate) -> String {
    format!(
        "{}, {} de {}",
        DIAS[dia.weekday().num_days_from_monday() as usize],
        dia.day(),
        MESES[dia.month0() as usize]
    )
}

fn con_miles(numero: u64) -> String {
    let cifras = numero.to_string();
    let mut salida = String::new();
    for (i, cifra) in cifras.chars().enumerate() {
        if i > 0 && (cifras.len() - i).is_multiple_of(3) {
            salida.push('.');
        }
        salida.push(cifra);
    }
    salida
}

// ----- Enlaces -----

/// Abre el enlace; con Ctrl o el botón central, en una pestaña nueva.
pub fn abrir_al_pulsar(ui: &Ui, c: &mut Contexto, respuesta: &Response, url: &str) {
    let nueva =
        respuesta.middle_clicked() || (respuesta.clicked() && ui.input(|i| i.modifiers.command));
    if (nueva || respuesta.clicked())
        && let Ok(url) = Url::parse(url)
    {
        c.acciones.push(Accion::Abrir {
            url,
            en_nueva: nueva,
        });
    }
}

pub fn menu_de_enlace(ui: &mut Ui, c: &mut Contexto, p: &Paleta, url: &str) {
    if iconos::entrada_menu(ui, p, Some(Icono::Mas), "Abrir en pestaña nueva", "", true).clicked() {
        if let Ok(url) = Url::parse(url) {
            c.acciones.push(Accion::Abrir {
                url,
                en_nueva: true,
            });
        }
        ui.close();
    }
    if iconos::entrada_menu(ui, p, Some(Icono::Copiar), "Copiar la dirección", "", true).clicked() {
        ui.ctx().copy_text(url.to_owned());
        ui.close();
    }
}

// ----- Pestaña nueva -----

/// Arriba, la carta con la hora; en su orilla, el campo de destino; debajo, a dónde ir.
fn inicio(ui: &mut Ui, c: &mut Contexto, p: &Paleta, zona: Rect) {
    let m = p.sobre_marco();
    let ancho = ANCHO_INICIO.min(zona.width() - 56.0);
    let izquierda = zona.center().x - ancho / 2.0;
    let orilla = zona.top() + (zona.height() * 0.40).clamp(170.0, 400.0);
    let mar = zona.with_max_y(orilla);
    ui.painter().rect_filled(mar, 0.0, p.mar);
    let a = &c.almacen.ajustes;
    if a.fondo_inicio {
        let semilla = carta::semilla_de_hoy(a.cambios_fondo);
        c.estado.fondo.pintar(ui, mar, p, semilla);
    }

    let campo = Rect::from_min_size(pos2(izquierda, orilla - 29.0), vec2(ancho, 58.0));
    let ahora = Local::now();
    let hora = ui.painter().text(
        pos2(izquierda - 3.0, campo.top() - 8.0),
        egui::Align2::LEFT_BOTTOM,
        ahora.format("%H:%M").to_string(),
        tema::rotulo(80.0),
        m.texto,
    );
    ui.painter().text(
        pos2(hora.right() + 20.0, hora.bottom() - 17.0),
        egui::Align2::LEFT_BOTTOM,
        fecha_larga(ahora.date_naive()),
        FontId::proportional(17.0),
        m.texto,
    );
    ui.ctx()
        .request_repaint_after(Duration::from_secs(60 - ahora.second().min(59) as u64));
    controles_de_la_carta(ui, c, &m, campo);
    destino::campo_de_inicio(ui, c, p, campo);

    let resto = Rect::from_min_max(
        pos2(izquierda, campo.bottom() + 26.0),
        pos2(izquierda + ancho, zona.bottom() - 52.0),
    );
    if c.almacen.privado {
        aviso_privado(ui, p, resto);
    } else {
        listas_de_inicio(ui, c, p, resto);
        cuenta_del_escudo(ui, c, p, resto);
    }
}

fn controles_de_la_carta(ui: &mut Ui, c: &mut Contexto, m: &Paleta, campo: Rect) {
    let franja = Rect::from_min_max(
        campo.left_top() - vec2(0.0, 50.0),
        campo.right_top() - vec2(0.0, 12.0),
    );
    let mut ui = ui.new_child(
        UiBuilder::new()
            .id_salt("carta")
            .max_rect(franja)
            .layout(Layout::right_to_left(Align::Center)),
    );
    ui.spacing_mut().item_spacing.x = 2.0;
    if iconos::boton(&mut ui, m, Icono::Pincel, "Cambiar colores y fondo", true).clicked() {
        c.estado.seccion_ajustes = 0;
        c.acciones.push(Accion::MostrarPagina(Contenido::Ajustes));
    }
    if c.almacen.ajustes.fondo_inicio
        && iconos::boton(&mut ui, m, Icono::Sincronizar, "Dibujar otra carta", true).clicked()
    {
        c.almacen.ajustes.cambios_fondo = c.almacen.ajustes.cambios_fondo.wrapping_add(1);
        c.almacen.marcar_ajustes();
    }
}

pub struct Acceso {
    pub titulo: String,
    pub url: String,
    pub marcador: bool,
}

fn marcadores_directos(c: &Contexto, maximo: usize) -> Vec<Acceso> {
    c.almacen
        .marcadores
        .iter()
        .take(maximo)
        .map(|m| Acceso {
            titulo: m.titulo.clone(),
            url: m.url.clone(),
            marcador: true,
        })
        .collect()
}

/// Lo más visitado, con un acceso por sitio: si no, uno muy usado los llenaría todos.
fn mas_visitados(c: &Contexto, maximo: usize, ya: &[Acceso]) -> Vec<Acceso> {
    let mut visitas: Vec<_> = c.almacen.historial.iter().rev().collect();
    visitas.sort_by_key(|v| std::cmp::Reverse(v.veces));
    let mut salida: Vec<Acceso> = Vec::new();
    for visita in visitas {
        if salida.len() >= maximo {
            break;
        }
        let sitio = direccion::sitio(&visita.url);
        let repetido = |a: &Acceso| direccion::sitio(&a.url) == sitio;
        if sitio.is_some() && !ya.iter().chain(&salida).any(repetido) {
            salida.push(Acceso {
                titulo: visita.titulo.clone(),
                url: visita.url.clone(),
                marcador: false,
            });
        }
    }
    salida
}

/// Marcadores primero; los huecos que queden, con lo más visitado.
pub fn elegir_accesos(c: &Contexto, maximo: usize) -> Vec<Acceso> {
    let mut salida = marcadores_directos(c, maximo);
    salida.extend(mas_visitados(c, maximo - salida.len(), &salida));
    salida
}

/// La hora si es de hoy; si no, el día.
fn cuando(fecha: i64) -> String {
    let fecha = DateTime::from_timestamp(fecha, 0)
        .unwrap_or_default()
        .with_timezone(&Local);
    if fecha.date_naive() == Local::now().date_naive() {
        fecha.format("%H:%M").to_string()
    } else {
        let mes: String = MESES[fecha.month0() as usize].chars().take(3).collect();
        format!("{} {mes}", fecha.day())
    }
}

fn listas_de_inicio(ui: &mut Ui, c: &mut Contexto, p: &Paleta, zona: Rect) {
    const HUECO: f32 = 32.0;
    const FILA: f32 = 34.0;
    let filas = (((zona.height() - 30.0) / FILA).floor().max(0.0) as usize).min(8);
    if filas == 0 {
        return;
    }
    let marcadores = marcadores_directos(c, filas);
    let visitados = mas_visitados(c, filas, &marcadores);
    let recientes: Vec<(Acceso, String)> = c
        .almacen
        .historial
        .iter()
        .rev()
        .take(filas)
        .map(|v| {
            let acceso = Acceso {
                titulo: v.titulo.clone(),
                url: v.url.clone(),
                marcador: false,
            };
            (acceso, cuando(v.fecha))
        })
        .collect();
    let sin_nota = |lista: Vec<Acceso>| -> Vec<(Acceso, String)> {
        lista.into_iter().map(|a| (a, String::new())).collect()
    };
    let listas: Vec<_> = [
        ("Marcadores", sin_nota(marcadores)),
        ("Lo que más visitas", sin_nota(visitados)),
        ("Últimas páginas", recientes),
    ]
    .into_iter()
    .filter(|(_, lista)| !lista.is_empty())
    .collect();
    if listas.is_empty() {
        let texto = "Aquí aparecerán tus marcadores y los sitios que más visites.";
        iconos::linea(
            ui.painter(),
            pos2(zona.left(), zona.top() + 12.0),
            texto,
            FontId::proportional(14.0),
            p.tenue,
            zona.width(),
        );
        return;
    }
    // El ancho es siempre el de tres: con menos listas no se estiran.
    let columnas = ((zona.width() + HUECO) / (240.0 + HUECO)).floor().clamp(1.0, 3.0);
    let ancho = (zona.width() - HUECO * (columnas - 1.0)) / columnas;
    for (n, (titulo, lista)) in listas.iter().take(columnas as usize).enumerate() {
        let x = zona.left() + n as f32 * (ancho + HUECO);
        iconos::linea(
            ui.painter(),
            pos2(x, zona.top() + 9.0),
            titulo,
            tema::semi(14.0),
            p.texto,
            ancho,
        );
        for (i, (acceso, nota)) in lista.iter().enumerate() {
            let fila = Rect::from_min_size(
                pos2(x - 10.0, zona.top() + 26.0 + i as f32 * FILA),
                vec2(ancho + 20.0, FILA),
            );
            fila_de_inicio(ui, c, p, acceso, nota, fila, (n, i));
        }
    }
}

fn fila_de_inicio(
    ui: &mut Ui,
    c: &mut Contexto,
    p: &Paleta,
    acceso: &Acceso,
    nota: &str,
    zona: Rect,
    lugar: (usize, usize),
) {
    let respuesta = ui.interact(zona, egui::Id::new(("acceso", lugar)), Sense::click());
    if respuesta.hovered() {
        ui.painter().rect_filled(zona, 6.0, p.resalte);
    }
    iconos::foco(ui, p, &respuesta, 6.0);
    let y = zona.center().y;
    let icono = Rect::from_center_size(pos2(zona.left() + 18.0, y), vec2(16.0, 16.0));
    let textura = c.estado.iconos.de(ui.ctx(), c.almacen, &acceso.url);
    iconos::sitio(ui.painter(), p, icono, textura.as_ref(), &acceso.url);
    let titulo = if acceso.titulo.is_empty() {
        direccion::sitio(&acceso.url).unwrap_or_else(|| acceso.url.clone())
    } else {
        acceso.titulo.clone()
    };
    let mut derecha = zona.right() - 10.0;
    if !nota.is_empty() {
        let escrita = ui.painter().text(
            pos2(derecha, y),
            egui::Align2::RIGHT_CENTER,
            nota,
            tema::rotulo(12.5),
            p.tenue,
        );
        derecha = escrita.left() - 10.0;
    }
    let x = zona.left() + 36.0;
    iconos::linea(
        ui.painter(),
        pos2(x, y),
        &titulo,
        FontId::proportional(13.5),
        p.texto,
        derecha - x,
    );
    respuesta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Link, true, &titulo)
    });
    abrir_al_pulsar(ui, c, &respuesta, &acceso.url);
    respuesta.context_menu(|ui| {
        ui.set_width(230.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        menu_de_enlace(ui, c, p, &acceso.url);
        iconos::separador(ui, p);
        let texto = if acceso.marcador {
            "Quitar marcador"
        } else {
            "Quitar del historial"
        };
        if iconos::entrada_menu(ui, p, Some(Icono::Papelera), texto, "", true).clicked() {
            if acceso.marcador {
                c.almacen.alternar_marcador(&acceso.titulo, &acceso.url);
            } else {
                c.almacen.borrar_visita(&acceso.url);
            }
            ui.close();
        }
    });
    respuesta.on_hover_text(&acceso.url);
}

fn aviso_privado(ui: &mut Ui, p: &Paleta, zona: Rect) {
    let mut ui = ui.new_child(UiBuilder::new().max_rect(zona));
    ui.set_max_width(620.0);
    ui.label(RichText::new("Esta ventana no deja rastro en el equipo").font(tema::semi(15.0)));
    ui.add_space(4.0);
    ui.add(
        Label::new(
            RichText::new(
                "Al cerrarla se olvidan el historial, las cookies y las pestañas. Los archivos \
                 que descargues y los marcadores que guardes se conservan. Tu proveedor de \
                 internet y las webs que visites pueden seguir viéndote.",
            )
            .color(p.tenue),
        )
        .wrap(),
    );
}

/// Lo que ha parado el escudo desde que se usa. Pulsarlo lleva a sus opciones.
fn cuenta_del_escudo(ui: &mut Ui, c: &mut Contexto, p: &Paleta, encima: Rect) {
    let datos = &c.almacen.estadisticas;
    if datos.bloqueados == 0 {
        return;
    }
    let desde = DateTime::from_timestamp(datos.desde, 0)
        .unwrap_or_default()
        .with_timezone(&Local);
    let palabra = if datos.bloqueados == 1 {
        "rastreador bloqueado"
    } else {
        "rastreadores bloqueados"
    };
    let texto = format!(
        "{palabra} desde el {} de {}",
        desde.day(),
        MESES[desde.month0() as usize]
    );
    let y = encima.bottom() + 26.0;
    let x = encima.left();
    iconos::pintar(ui.painter(), pos2(x + 8.0, y), Icono::Escudo, 15.0, p.acento);
    let ancho = encima.width() - 24.0;
    let cifra = con_miles(datos.bloqueados);
    let ocupado = iconos::linea(
        ui.painter(),
        pos2(x + 26.0, y),
        &cifra,
        tema::rotulo(14.0),
        p.texto,
        ancho,
    );
    let resto = pos2(x + 32.0 + ocupado, y);
    let ocupado = 32.0
        + ocupado
        + iconos::linea(
            ui.painter(),
            resto,
            &texto,
            FontId::proportional(13.0),
            p.tenue,
            ancho - ocupado,
        );
    let zona = Rect::from_min_max(pos2(x - 8.0, y - 15.0), pos2(x + ocupado + 10.0, y + 15.0));
    let respuesta = ui.interact(zona, egui::Id::new("cuenta-del-escudo"), Sense::click());
    if respuesta.hovered() {
        ui.painter().rect_filled(zona, 6.0, p.resalte);
    }
    iconos::foco(ui, p, &respuesta, 6.0);
    respuesta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{cifra} {texto}"))
    });
    if respuesta.on_hover_text("Ver las opciones de privacidad").clicked() {
        c.estado.seccion_ajustes = SECCION_PRIVACIDAD;
        c.acciones.push(Accion::MostrarPagina(Contenido::Ajustes));
    }
}

// ----- Páginas con índice -----

/// Índice a la izquierda y contenido a la derecha. Devuelve la entrada pulsada.
fn con_indice(
    ui: &mut Ui,
    p: &Paleta,
    zona: Rect,
    entradas: &[(Icono, &str)],
    activa: usize,
    clave: u64,
    contenido: impl FnOnce(&mut Ui),
) -> Option<usize> {
    let mut pulsada = None;
    let estrecha = zona.width() < 720.0;
    let total = ANCHO_PAGINA.min(zona.width() - 48.0);
    let izquierda = zona.center().x - total / 2.0;

    let (inicio, arriba) = if estrecha {
        let franja = Rect::from_min_size(pos2(izquierda, zona.top() + 14.0), vec2(total, 36.0));
        let mut ui = ui.new_child(
            UiBuilder::new()
                .max_rect(franja)
                .layout(Layout::left_to_right(Align::Center)),
        );
        for (i, (icono, nombre)) in entradas.iter().enumerate() {
            if iconos::boton(&mut ui, p, *icono, nombre, true).clicked() {
                pulsada = Some(i);
            }
            if i == activa {
                let boton = ui.min_rect().right();
                ui.painter().hline(
                    boton - 26.0..=boton - 8.0,
                    franja.bottom() - 1.0,
                    Stroke::new(2.0_f32, p.acento),
                );
            }
        }
        (izquierda, franja.bottom() + 4.0)
    } else {
        let columna = Rect::from_min_max(
            pos2(izquierda, zona.top() + 44.0),
            pos2(izquierda + ANCHO_INDICE, zona.bottom()),
        );
        let mut ui = ui.new_child(UiBuilder::new().max_rect(columna));
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, (icono, nombre)) in entradas.iter().enumerate() {
            let (fila, respuesta) =
                ui.allocate_exact_size(vec2(ANCHO_INDICE, 38.0), Sense::click());
            let elegida = i == activa;
            if elegida {
                iconos::seleccion(&ui, p, fila);
            } else if respuesta.hovered() {
                ui.painter().rect_filled(fila, 6.0, p.resalte);
            }
            iconos::foco(&ui, p, &respuesta, 6.0);
            let color = if elegida { p.acento } else { p.tenue };
            let y = fila.center().y;
            iconos::pintar(ui.painter(), pos2(fila.left() + 21.0, y), *icono, 15.0, color);
            iconos::linea(
                ui.painter(),
                pos2(fila.left() + 42.0, y),
                nombre,
                if elegida { tema::semi(14.0) } else { FontId::proportional(14.0) },
                p.texto,
                ANCHO_INDICE - 50.0,
            );
            respuesta.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, elegida, *nombre)
            });
            if respuesta.clicked() {
                pulsada = Some(i);
            }
        }
        (izquierda + ANCHO_INDICE + 40.0, zona.top())
    };

    let ancho = izquierda + total - inicio;
    let cuerpo = Rect::from_min_max(pos2(inicio, arriba), zona.right_bottom());
    let mut ui = ui.new_child(UiBuilder::new().max_rect(cuerpo));
    ScrollArea::vertical()
        .id_salt(("pagina", clave, activa))
        .auto_shrink([false, false])
        .show(&mut ui, |ui| {
            ui.set_width(ancho);
            ui.add_space(if estrecha { 16.0 } else { 32.0 });
            contenido(ui);
            ui.add_space(40.0);
        });
    pulsada
}

fn biblioteca(
    ui: &mut Ui,
    c: &mut Contexto,
    p: &Paleta,
    zona: Rect,
    activa: usize,
    contenido: fn(&mut Ui, &mut Contexto, &Paleta),
) {
    let entradas = [
        (Icono::Historial, "Historial"),
        (Icono::Estrella, "Marcadores"),
        (Icono::Descarga, "Descargas"),
    ];
    let clave = c.pestana().id;
    let pulsada = con_indice(ui, p, zona, &entradas, activa, clave, |ui| contenido(ui, c, p));
    if let Some(i) = pulsada.filter(|i| *i != activa) {
        let pagina = [
            Contenido::Historial,
            Contenido::Marcadores,
            Contenido::Descargas,
        ]
        .into_iter()
        .nth(i);
        c.acciones.extend(pagina.map(Accion::MostrarPagina));
    }
}

fn encabezado(ui: &mut Ui, titulo: &str) {
    ui.label(RichText::new(titulo).heading());
    ui.add_space(14.0);
}

fn campo_filtro(ui: &mut Ui, c: &mut Contexto, p: &Paleta, pista: &str) -> String {
    let (zona, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let mut hijo = ui.new_child(UiBuilder::new().max_rect(zona));
    let campo = hijo.add_sized(
        zona.size(),
        TextEdit::singleline(&mut c.estado.filtro)
            .hint_text(RichText::new(pista).color(p.tenue))
            .vertical_align(Align::Center)
            .margin(Margin {
                left: 36,
                right: 10,
                top: 0,
                bottom: 0,
            }),
    );
    iconos::pintar(
        ui.painter(),
        pos2(campo.rect.left() + 19.0, zona.center().y),
        Icono::Lupa,
        14.0,
        p.tenue,
    );
    ui.add_space(8.0);
    c.estado.filtro.trim().to_lowercase()
}

fn nota(ui: &mut Ui, p: &Paleta, texto: &str) {
    ui.add_space(8.0);
    ui.add(Label::new(RichText::new(texto).color(p.tenue)).wrap());
}

/// Botones de una fila, alineados a la derecha. Devuelve dónde empiezan.
fn acciones_de_fila(ui: &mut Ui, zona: Rect, contenido: impl FnOnce(&mut Ui)) -> f32 {
    let mut hijo = ui.new_child(
        UiBuilder::new()
            .id_salt(zona.top().to_bits())
            .max_rect(zona.shrink2(vec2(6.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    hijo.spacing_mut().item_spacing.x = 2.0;
    contenido(&mut hijo);
    hijo.min_rect().left()
}

fn historial(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Historial").heading());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if iconos::boton_texto(ui, "Borrar datos de navegación…").clicked() {
                c.estado.borrar_datos = Some((true, false, true));
            }
        });
    });
    ui.add_space(14.0);
    let consulta = campo_filtro(ui, c, p, "Buscar en el historial");

    let visitas: Vec<_> = c
        .almacen
        .historial
        .iter()
        .rev()
        .filter(|v| {
            consulta.is_empty()
                || v.titulo.to_lowercase().contains(&consulta)
                || v.url.to_lowercase().contains(&consulta)
        })
        .take(400)
        .cloned()
        .collect();
    if visitas.is_empty() {
        let texto = if !consulta.is_empty() {
            "Ninguna página visitada coincide."
        } else if c.almacen.privado {
            "Las ventanas privadas no guardan historial."
        } else {
            "Las páginas que visites quedarán aquí."
        };
        nota(ui, p, texto);
        return;
    }

    ui.spacing_mut().item_spacing.y = 0.0;
    let hoy = Local::now().date_naive();
    let mut dia_anterior = None;
    for visita in &visitas {
        let momento = DateTime::from_timestamp(visita.fecha, 0)
            .unwrap_or_default()
            .with_timezone(&Local);
        let dia = momento.date_naive();
        if dia_anterior != Some(dia) {
            dia_anterior = Some(dia);
            let nombre = if dia == hoy {
                "Hoy".to_owned()
            } else if Some(dia) == hoy.pred_opt() {
                "Ayer".to_owned()
            } else {
                let mut fecha = fecha_larga(dia);
                if dia.year() != hoy.year() {
                    fecha.push_str(&format!(" de {}", dia.year()));
                }
                fecha[..1].to_uppercase() + &fecha[1..]
            };
            ui.add_space(16.0);
            ui.label(RichText::new(nombre).font(tema::semi(14.0)));
            ui.add_space(6.0);
        }
        let (zona, respuesta) =
            ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
        if !ui.is_rect_visible(zona) {
            continue;
        }
        let sobre = ui.rect_contains_pointer(zona);
        if sobre {
            ui.painter().rect_filled(zona, 6.0, p.resalte);
        }
        iconos::foco(ui, p, &respuesta, 6.0);
        let y = zona.center().y;
        let fuente = FontId::proportional(12.5);
        iconos::linea(
            ui.painter(),
            pos2(zona.left() + 10.0, y),
            &momento.format("%H:%M").to_string(),
            tema::rotulo(12.5),
            p.tenue,
            50.0,
        );
        let icono = Rect::from_center_size(pos2(zona.left() + 66.0, y), vec2(16.0, 16.0));
        let textura = c.estado.iconos.de(ui.ctx(), c.almacen, &visita.url);
        iconos::sitio(ui.painter(), p, icono, textura.as_ref(), &visita.url);
        let mut derecha = zona.right() - 12.0;
        abrir_al_pulsar(ui, c, &respuesta, &visita.url);
        if sobre {
            derecha = acciones_de_fila(ui, zona, |ui| {
                if iconos::boton_medida(ui, p, Icono::Cerrar, "Quitar del historial", true, 28.0)
                    .clicked()
                {
                    c.almacen.borrar_visita(&visita.url);
                }
            }) - 8.0;
        }
        let x = zona.left() + 84.0;
        let titulo = if visita.titulo.is_empty() { &visita.url } else { &visita.titulo };
        let ocupado = iconos::linea(
            ui.painter(),
            pos2(x, y),
            titulo,
            FontId::proportional(14.0),
            p.texto,
            derecha - x,
        );
        let libre = derecha - x - ocupado - 10.0;
        if libre > 60.0 {
            iconos::linea(
                ui.painter(),
                pos2(x + ocupado + 10.0, y),
                &direccion::sitio(&visita.url).unwrap_or_default(),
                fuente,
                p.tenue,
                libre,
            );
        }
        respuesta.context_menu(|ui| {
            ui.set_width(230.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            menu_de_enlace(ui, c, p, &visita.url);
        });
        respuesta.on_hover_text(direccion::legible(&visita.url));
    }
}

fn marcadores(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    encabezado(ui, "Marcadores");
    let consulta = campo_filtro(ui, c, p, "Buscar en marcadores");
    let total = c.almacen.marcadores.len();
    if total == 0 {
        nota(
            ui,
            p,
            "Para guardar una página, pulsa la estrella que hay junto a su dirección o Ctrl+D.",
        );
        return;
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut borrar = None;
    let mut mover = None;
    let mut hay = false;
    for i in 0..total {
        let marcador = c.almacen.marcadores[i].clone();
        if !consulta.is_empty()
            && !marcador.titulo.to_lowercase().contains(&consulta)
            && !marcador.url.to_lowercase().contains(&consulta)
        {
            continue;
        }
        hay = true;
        if c.estado.marcador_editado.as_ref().is_some_and(|(e, ..)| *e == i) {
            editar_marcador(ui, c, p, i);
            continue;
        }
        let (zona, respuesta) =
            ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
        let sobre = ui.rect_contains_pointer(zona);
        if sobre {
            ui.painter().rect_filled(zona, 6.0, p.resalte);
        }
        iconos::foco(ui, p, &respuesta, 6.0);
        let centro = pos2(zona.left() + 20.0, zona.center().y);
        let icono = Rect::from_center_size(centro, vec2(18.0, 18.0));
        let textura = c.estado.iconos.de(ui.ctx(), c.almacen, &marcador.url);
        iconos::sitio(ui.painter(), p, icono, textura.as_ref(), &marcador.url);
        let mut derecha = zona.right() - 12.0;
        abrir_al_pulsar(ui, c, &respuesta, &marcador.url);
        if sobre {
            derecha = acciones_de_fila(ui, zona, |ui| {
                let mut boton = |icono, ayuda, activo| {
                    iconos::boton_medida(ui, p, icono, ayuda, activo, 30.0).clicked()
                };
                if boton(Icono::Papelera, "Quitar", true) {
                    borrar = Some(i);
                }
                if boton(Icono::Editar, "Editar", true) {
                    c.estado.marcador_editado =
                        Some((i, marcador.titulo.clone(), marcador.url.clone()));
                }
                if boton(Icono::Abajo, "Bajar", i + 1 < total) {
                    mover = Some((i, i + 1));
                }
                if boton(Icono::Arriba, "Subir", i > 0) {
                    mover = Some((i, i - 1));
                }
            }) - 8.0;
        }
        let titulo = if marcador.titulo.is_empty() { &marcador.url } else { &marcador.titulo };
        paneles::dos_lineas(
            ui,
            p,
            zona,
            titulo,
            &direccion::legible(&marcador.url),
            derecha,
        );
    }
    if !hay {
        nota(ui, p, "Ningún marcador coincide.");
    }
    if let Some(i) = borrar {
        c.almacen.marcadores.remove(i);
        c.almacen.marcar_marcadores();
        c.estado.marcador_editado = None;
    }
    if let Some((de, a)) = mover {
        c.almacen.marcadores.swap(de, a);
        c.almacen.marcar_marcadores();
        c.estado.marcador_editado = None;
    }
}

fn editar_marcador(ui: &mut Ui, c: &mut Contexto, p: &Paleta, i: usize) {
    let mut terminar = false;
    Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0_f32, p.borde))
        .corner_radius(8.0)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let Some((_, titulo, url)) = &mut c.estado.marcador_editado else {
                return;
            };
            ui.add(
                TextEdit::singleline(titulo)
                    .hint_text("Nombre")
                    .margin(Margin::symmetric(10, 7))
                    .desired_width(f32::INFINITY),
            );
            ui.add(
                TextEdit::singleline(url)
                    .hint_text("Dirección")
                    .margin(Margin::symmetric(10, 7))
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                let valida = Url::parse(url).is_ok();
                if iconos::boton_principal(ui, p, "Guardar", valida).clicked() {
                    c.almacen.marcadores[i].titulo.clone_from(titulo);
                    c.almacen.marcadores[i].url.clone_from(url);
                    c.almacen.marcar_marcadores();
                    terminar = true;
                }
                terminar |= iconos::boton_texto(ui, "Cancelar").clicked();
                if !valida {
                    ui.label(
                        RichText::new("La dirección debe empezar por https:// o similar.")
                            .small()
                            .color(p.peligro),
                    );
                }
            });
        });
    if terminar {
        c.estado.marcador_editado = None;
    }
}

// ----- Descargas -----

fn tamano_legible(bytes: u64) -> String {
    const UNIDADES: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut valor = bytes as f64;
    let mut unidad = 0;
    while valor >= 1024.0 && unidad < UNIDADES.len() - 1 {
        valor /= 1024.0;
        unidad += 1;
    }
    if unidad == 0 {
        format!("{bytes} B")
    } else {
        format!("{valor:.1} {}", UNIDADES[unidad]).replace('.', ",")
    }
}

/// Abre el archivo (si no es ejecutable) o su carpeta.
fn abrir_en_sistema(c: &mut Contexto, ruta: &Path, carpeta: bool) {
    let resultado = if !ruta.exists() {
        c.estado.avisar("El archivo ya no está en su carpeta");
        return;
    } else if carpeta || descargas::es_ejecutable(ruta) {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            std::process::Command::new("explorer")
                .raw_arg(format!("/select,\"{}\"", ruta.display()))
                .spawn()
                .map(drop)
        }
        #[cfg(not(windows))]
        {
            open::that_detached(ruta.parent().unwrap_or(ruta))
        }
    } else {
        open::that_detached(ruta)
    };
    if resultado.is_err() {
        c.estado.avisar("No se pudo abrir el archivo");
    }
}

/// Una descarga de esta sesión o de las anteriores.
pub struct Elemento {
    ruta: PathBuf,
    url: String,
    estado: Estado,
    recibidos: u64,
    total: u64,
    viva: Option<Arc<Descarga>>,
}

pub fn elementos_descargados(c: &Contexto) -> Vec<Elemento> {
    let mut salida: Vec<Elemento> = c
        .descargas
        .iter()
        .rev()
        .map(|d| Elemento {
            ruta: d.ruta.lock().unwrap().clone(),
            url: d.url.clone(),
            estado: d.estado(),
            recibidos: d.recibidos.load(Ordering::Relaxed),
            total: d.total.load(Ordering::Relaxed),
            viva: Some(d.clone()),
        })
        .collect();
    for guardada in c.almacen.descargas.iter().rev().take(100) {
        if !salida.iter().any(|e| e.ruta == guardada.ruta) {
            salida.push(Elemento {
                ruta: guardada.ruta.clone(),
                url: guardada.url.clone(),
                estado: Estado::Completada,
                recibidos: guardada.bytes,
                total: guardada.bytes,
                viva: None,
            });
        }
    }
    salida
}

pub fn fila_descarga(ui: &mut Ui, c: &mut Contexto, p: &Paleta, e: &Elemento) {
    let en_curso = e.estado == Estado::EnCurso;
    let terminada = e.estado == Estado::Completada;
    let alto = if en_curso { 60.0 } else { 52.0 };
    let sentido = if terminada { Sense::click() } else { Sense::hover() };
    let (zona, respuesta) = ui.allocate_exact_size(vec2(ui.available_width(), alto), sentido);
    if ui.rect_contains_pointer(zona) {
        ui.painter().rect_filled(zona, 6.0, p.resalte);
    }
    iconos::foco(ui, p, &respuesta, 6.0);
    let programa = descargas::es_ejecutable(&e.ruta);
    let (icono, color) = match &e.estado {
        Estado::Fallida(_) => (Icono::Aviso, p.peligro),
        _ => (Icono::Archivo, p.tenue),
    };
    iconos::pintar(
        ui.painter(),
        pos2(zona.left() + 20.0, zona.center().y),
        icono,
        18.0,
        color,
    );

    let derecha = acciones_de_fila(ui, zona, |ui| {
        if let Some(viva) = e.viva.as_ref().filter(|_| en_curso) {
            if iconos::boton_medida(ui, p, Icono::Cerrar, "Cancelar", true, 30.0).clicked() {
                viva.cancelar.store(true, Ordering::Relaxed);
            }
        } else if terminada {
            if iconos::boton_medida(ui, p, Icono::Carpeta, "Mostrar en su carpeta", true, 30.0)
                .clicked()
            {
                abrir_en_sistema(c, &e.ruta, true);
            }
        } else if iconos::boton_medida(ui, p, Icono::Recargar, "Volver a intentar", true, 30.0)
            .clicked()
            && let Ok(url) = Url::parse(&e.url)
        {
            c.acciones.push(Accion::Descargar(url));
        }
    }) - 8.0;

    let nombre = e
        .ruta
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let origen = direccion::sitio(&e.url).unwrap_or_default();
    let detalle = match &e.estado {
        Estado::EnCurso if e.total > 0 => format!(
            "{} de {}",
            tamano_legible(e.recibidos),
            tamano_legible(e.total)
        ),
        Estado::EnCurso => tamano_legible(e.recibidos),
        Estado::Completada => format!("{} de {origen}", tamano_legible(e.recibidos)),
        Estado::Cancelada => "Cancelada".into(),
        Estado::Fallida(error) => format!("No se pudo descargar: {error}"),
    };
    let textos = if en_curso { zona.with_max_y(zona.bottom() - 10.0) } else { zona };
    paneles::dos_lineas(ui, p, textos, &nombre, &detalle, derecha);
    if en_curso {
        let via = Rect::from_min_max(
            pos2(zona.left() + 40.0, zona.bottom() - 11.0),
            pos2(derecha, zona.bottom() - 7.0),
        );
        ui.painter().rect_filled(via, 2.0, p.borde);
        let avance = if e.total > 0 {
            (e.recibidos as f32 / e.total as f32).min(1.0)
        } else {
            0.0
        };
        let hecho = Rect::from_min_size(via.min, vec2(via.width() * avance, via.height()));
        ui.painter().rect_filled(hecho, 2.0, p.acento);
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
    if terminada && respuesta.clicked() {
        abrir_en_sistema(c, &e.ruta, false);
    }
    if terminada {
        respuesta.on_hover_text(if programa {
            "Es un programa: se muestra en su carpeta, no se abre"
        } else {
            "Abrir"
        });
    }
}

fn lista_descargas(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    let elementos = elementos_descargados(c);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Descargas").heading());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !elementos.is_empty()
                && iconos::boton_texto(ui, "Vaciar la lista")
                    .on_hover_text("Los archivos no se borran")
                    .clicked()
            {
                c.almacen.descargas.clear();
                c.almacen.marcar_descargas();
                c.descargas.retain(|d| d.estado() == Estado::EnCurso);
            }
        });
    });
    ui.add_space(10.0);
    let fila = vec2(ui.available_width(), 38.0);
    ui.allocate_ui_with_layout(fila, Layout::right_to_left(Align::Center), |ui| {
        let hay = !c.estado.url_descarga.trim().is_empty();
        let boton = iconos::boton_principal(ui, p, "Descargar", hay);
        let campo = ui.add(
            TextEdit::singleline(&mut c.estado.url_descarga)
                .hint_text(RichText::new("Pega la dirección de un archivo").color(p.tenue))
                .desired_width(ui.available_width())
                .margin(Margin::symmetric(12, 9)),
        );
        let intro = campo.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if hay && (boton.clicked() || intro) {
            match Url::parse(c.estado.url_descarga.trim()) {
                Ok(url) if matches!(url.scheme(), "http" | "https") => {
                    c.acciones.push(Accion::Descargar(url));
                    c.estado.url_descarga.clear();
                },
                _ => c
                    .estado
                    .avisar("La dirección debe empezar por https:// o http://"),
            }
        }
    });
    ui.add_space(8.0);
    if elementos.is_empty() {
        nota(ui, p, "Los archivos que descargues quedarán aquí.");
        return;
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    for elemento in &elementos {
        fila_descarga(ui, c, p, elemento);
    }
}

// ----- Ajustes -----

/// Fila de ajuste: qué es a la izquierda, su control a la derecha.
fn ajuste(
    ui: &mut Ui,
    p: &Paleta,
    nombre: &str,
    detalle: &str,
    control: impl FnOnce(&mut Ui),
) {
    ui.add_space(11.0);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            control(ui);
            ui.add_space(16.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                if detalle.is_empty() {
                    // Una sola línea: a la altura de su control.
                    ui.add_space(6.0);
                }
                ui.add(Label::new(nombre).wrap());
                if !detalle.is_empty() {
                    let texto = RichText::new(detalle).size(12.5).color(p.tenue);
                    ui.add(Label::new(texto).wrap());
                }
            });
        });
    });
    ui.add_space(11.0);
    let y = ui.cursor().top();
    ui.painter()
        .hline(ui.max_rect().x_range(), y, Stroke::new(1.0_f32, p.borde));
}

fn ajuste_si_no(ui: &mut Ui, p: &Paleta, nombre: &str, detalle: &str, valor: &mut bool) {
    ajuste(ui, p, nombre, detalle, |ui| {
        iconos::interruptor(ui, p, valor, nombre);
    });
}

fn ajustes(ui: &mut Ui, c: &mut Contexto, p: &Paleta, zona: Rect) {
    let entradas = [
        (Icono::Pincel, "Apariencia"),
        (Icono::Inicio, "Inicio y búsqueda"),
        (Icono::Escudo, "Privacidad y seguridad"),
        (Icono::Rayo, "Rendimiento"),
        (Icono::Imprimir, "Impresión"),
        (Icono::Codigo, "Desarrollo"),
        (Icono::Informacion, "Acerca de"),
    ];
    let activa = c.estado.seccion_ajustes.min(entradas.len() - 1);
    let clave = c.pestana().id;
    let antes = serde_json::to_string(&c.almacen.ajustes).unwrap_or_default();
    let pulsada = con_indice(ui, p, zona, &entradas, activa, clave, |ui| {
        encabezado(ui, entradas[activa].1);
        ui.spacing_mut().item_spacing.y = 0.0;
        match activa {
            0 => apariencia(ui, &mut c.almacen.ajustes, p),
            1 => inicio_y_busqueda(ui, &mut c.almacen.ajustes, p),
            2 => privacidad(ui, c, p),
            3 => rendimiento(ui, &mut c.almacen.ajustes, p),
            4 => impresion(ui, &mut c.almacen.ajustes, p),
            5 => ajuste_si_no(
                ui,
                p,
                "Herramientas de desarrollo remotas",
                "Se conectan desde Firefox, en about:debugging, a localhost:7000. Se aplica al \
                 volver a abrir el navegador y no funciona con la seguridad reforzada.",
                &mut c.almacen.ajustes.herramientas_desarrollo,
            ),
            _ => acerca_de(ui, c, p),
        }
    });
    if let Some(i) = pulsada {
        c.estado.seccion_ajustes = i;
    }
    if antes != serde_json::to_string(&c.almacen.ajustes).unwrap_or_default() {
        c.almacen.marcar_ajustes();
    }
}

fn rendimiento(ui: &mut Ui, a: &mut Ajustes, p: &Paleta) {
    ajuste_si_no(
        ui,
        p,
        "Dejar en reposo las pestañas sin usar",
        "Liberan su memoria. Al volver a ellas se recargan, y se pierde lo que estuviera a \
         medio escribir.",
        &mut a.suspender_pestanas,
    );
    if a.suspender_pestanas {
        ajuste(ui, p, "Tiempo sin mirarlas", "", |ui| {
            elegir(
                ui,
                p,
                &mut a.minutos_para_suspender,
                &[(5, "5 min"), (15, "15 min"), (30, "30 min")],
            );
        });
    }
}

fn impresion(ui: &mut Ui, a: &mut Ajustes, p: &Paleta) {
    ajuste_si_no(
        ui,
        p,
        "Título, dirección y número de hoja",
        "En letra pequeña, en los márgenes.",
        &mut a.imprimir_encabezado,
    );
    ajuste_si_no(
        ui,
        p,
        "Colores e imágenes de fondo",
        "Gastan más tinta. Sin ellos, los textos claros se imprimen más oscuros.",
        &mut a.imprimir_fondos,
    );
}

/// Miniatura de la ventana con unos colores concretos, que sirve de botón.
fn miniatura(
    ui: &mut Ui,
    p: &Paleta,
    nombre: &str,
    muestras: [&Paleta; 2],
    elegida: bool,
    medida: egui::Vec2,
) -> Response {
    let (zona, respuesta) = ui.allocate_exact_size(medida + vec2(0.0, 24.0), Sense::click());
    let cuadro = Rect::from_min_size(zona.min, medida).shrink(3.0);
    let medio = cuadro.center().x;
    for (m, corte) in [
        (muestras[0], cuadro.with_max_x(medio)),
        (muestras[1], cuadro.with_min_x(medio)),
    ] {
        let pintor = ui.painter().with_clip_rect(corte.intersect(ui.clip_rect()));
        pintor.rect_filled(cuadro, 5.0, m.marco);
        // La línea con la pestaña abierta, y debajo la página.
        let pagina = Rect::from_min_max(cuadro.min + vec2(3.0, 13.0), cuadro.max - vec2(3.0, 3.0));
        pintor.rect_filled(pagina, 3.0, m.fondo);
        let abierta = Rect::from_min_max(
            pos2(cuadro.left() + cuadro.width() * 0.22, cuadro.top()),
            pos2(cuadro.left() + cuadro.width() * 0.68, cuadro.top() + 14.0),
        );
        pintor.rect_filled(abierta, 0.0, m.fondo);
        let nombre = Rect::from_center_size(abierta.center(), vec2(abierta.width() * 0.6, 2.5));
        pintor.rect_filled(nombre, 1.0, m.texto);
        for x in [cuadro.left() + 8.0, abierta.right() + 5.0, abierta.right() + 14.0] {
            let punto = Rect::from_center_size(pos2(x + 2.0, abierta.center().y), vec2(5.0, 2.5));
            pintor.rect_filled(punto, 1.0, m.sobre_marco().tenue);
        }
        for (ancho, y, color) in [(0.34, 8.0, m.texto), (0.62, 14.0, m.tenue), (0.5, 19.0, m.tenue)] {
            let parrafo = Rect::from_min_size(
                pagina.min + vec2(8.0, y),
                vec2(pagina.width() * ancho, 2.0),
            );
            pintor.rect_filled(parrafo, 1.0, color);
        }
        let boton = Rect::from_min_size(pagina.right_bottom() - vec2(22.0, 11.0), vec2(16.0, 5.0));
        pintor.rect_filled(boton, 1.5, m.acento);
    }
    let trazo = if elegida {
        Stroke::new(2.0_f32, p.acento)
    } else if respuesta.hovered() || respuesta.has_focus() {
        Stroke::new(1.5_f32, p.tenue)
    } else {
        Stroke::new(1.0_f32, p.borde)
    };
    ui.painter()
        .rect_stroke(cuadro.expand(2.0), 7.0, trazo, StrokeKind::Inside);
    ui.painter().text(
        pos2(cuadro.center().x, zona.bottom() - 10.0),
        egui::Align2::CENTER_CENTER,
        nombre,
        if elegida { tema::semi(12.5) } else { FontId::proportional(12.5) },
        if elegida { p.texto } else { p.tenue },
    );
    respuesta.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, elegida, nombre)
    });
    respuesta
}

fn apariencia(ui: &mut Ui, a: &mut Ajustes, p: &Paleta) {
    ui.label(RichText::new("Tema").font(tema::semi(14.0)));
    ui.add_space(8.0);
    let claro = Paleta::nueva(false, a.color_acento, false);
    let oscuro = Paleta::nueva(true, a.color_acento, false);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        for (tema, nombre, muestras) in [
            (Tema::Sistema, "Como Windows", [&claro, &oscuro]),
            (Tema::Claro, "Claro", [&claro, &claro]),
            (Tema::Oscuro, "Oscuro", [&oscuro, &oscuro]),
        ] {
            let medida = vec2(132.0, 84.0);
            if miniatura(ui, p, nombre, muestras, a.tema == tema, medida).clicked() {
                a.tema = tema;
            }
        }
    });
    ui.add_space(20.0);
    ui.label(RichText::new("Color").font(tema::semi(14.0)));
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
        for (i, color) in TEMAS.iter().enumerate() {
            let muestra = Paleta::nueva(p.oscuro, i, false);
            let medida = vec2(92.0, 62.0);
            let muestras = [&muestra, &muestra];
            if miniatura(ui, p, color.nombre, muestras, a.color_acento == i, medida).clicked() {
                a.color_acento = i;
            }
        }
    });
    ui.add_space(14.0);
    let detalle = "Arriba, la activa se abre y lleva dentro su dirección. En el lateral caben más.";
    ajuste(ui, p, "Pestañas", detalle, |ui| {
        elegir(
            ui,
            p,
            &mut a.pestanas_verticales,
            &[(false, "Arriba"), (true, "En el lateral")],
        );
    });
    ajuste_si_no(
        ui,
        p,
        "Barra de marcadores",
        "En la cabecera de cada página, cuando tienes alguno.",
        &mut a.barra_marcadores,
    );
    ajuste_si_no(
        ui,
        p,
        "Fondo en la pestaña nueva",
        "Una carta náutica inventada, distinta cada día. Se dibuja en tu equipo.",
        &mut a.fondo_inicio,
    );
    ajuste(ui, p, "Zoom de las pestañas nuevas", "", |ui| {
        let mut porcentaje = (a.zoom_predeterminado * 100.0).round();
        let control = egui::Slider::new(&mut porcentaje, 50.0..=200.0)
            .step_by(5.0)
            .suffix(" %");
        if ui.add(control).changed() {
            a.zoom_predeterminado = porcentaje / 100.0;
        }
    });
}

/// Botones unidos de los que solo uno está elegido.
fn elegir<T: PartialEq + Copy>(ui: &mut Ui, p: &Paleta, valor: &mut T, opciones: &[(T, &str)]) {
    Frame::new()
        .fill(p.resalte)
        .corner_radius(7.0)
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (opcion, nombre) in opciones.iter().rev() {
                    let elegida = *valor == *opcion;
                    let color = if elegida { p.sobre_acento } else { p.texto };
                    let boton = egui::Button::new(RichText::new(*nombre).size(13.0).color(color))
                        .fill(if elegida { p.acento } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .corner_radius(5.0)
                        .min_size(vec2(0.0, 28.0));
                    if ui.add(boton).clicked() {
                        *valor = *opcion;
                    }
                }
            });
        });
}

fn inicio_y_busqueda(ui: &mut Ui, a: &mut Ajustes, p: &Paleta) {
    ajuste(ui, p, "Buscador", "Se usa al escribir palabras en lugar de una dirección.", |ui| {
        egui::ComboBox::from_id_salt("buscador")
            .width(170.0)
            .selected_text(a.buscador.nombre())
            .show_ui(ui, |ui| {
                for buscador in Buscador::TODOS {
                    ui.selectable_value(&mut a.buscador, buscador, buscador.nombre());
                }
            });
    });
    ajuste_si_no(
        ui,
        p,
        "Recuperar las pestañas al abrir",
        "Vuelven las que tenías la última vez. Cada una se carga al visitarla.",
        &mut a.restaurar_sesion,
    );
    ajuste(
        ui,
        p,
        "Página de inicio",
        &format!("Déjala vacía para usar la pestaña nueva de {NOMBRE_APP}."),
        |ui| {
            ui.add(
                TextEdit::singleline(&mut a.pagina_inicio)
                    .hint_text(RichText::new("https://…").color(p.tenue))
                    .margin(Margin::symmetric(10, 7))
                    .desired_width(260.0),
            );
        },
    );
}

fn privacidad(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    let a = &mut c.almacen.ajustes;
    ajuste_si_no(
        ui,
        p,
        "Bloquear rastreadores y publicidad",
        "Con las listas de filtros de abajo, que se actualizan solas.",
        &mut a.bloquear_rastreadores,
    );
    if a.bloquear_rastreadores {
        filtros(ui, &mut a.listas_apagadas, c.bloqueador, c.acciones, p);
    }
    ajuste_si_no(
        ui,
        p,
        "Solo conexiones cifradas",
        "Pasa cada dirección http a https y no abre la que no lo admita.",
        &mut a.solo_https,
    );
    ajuste_si_no(
        ui,
        p,
        "Bloquear ventanas emergentes",
        "Solo se abren las que respondan a un clic tuyo.",
        &mut a.bloquear_emergentes,
    );
    ajuste_si_no(
        ui,
        p,
        "Borrar las cookies al salir",
        "Tendrás que iniciar sesión de nuevo en cada sitio.",
        &mut a.borrar_cookies_al_salir,
    );
    ajuste_si_no(
        ui,
        p,
        "Seguridad reforzada",
        "Apaga el compilador JIT, WebAssembly y WebGL 2, blancos habituales de los ataques. \
         Algunas webs irán más lentas o fallarán. Se aplica al volver a abrir el navegador.",
        &mut a.seguridad_reforzada,
    );
    ajuste_si_no(
        ui,
        p,
        "Aislar los sitios (en pruebas)",
        "Cada sitio funciona en su propio proceso, que no puede abrir tus archivos ni el navegador. \
         Usa algo más de memoria y no reproduce vídeo protegido. Se aplica al volver a abrir el \
         navegador.",
        &mut a.aislar_sitios,
    );
    if !a.sitios_sin_escudo.is_empty() {
        let detalle = a.sitios_sin_escudo.join(", ");
        ajuste(ui, p, "Sitios sin escudo", &detalle, |ui| {
            if iconos::boton_texto(ui, "Proteger todos").clicked() {
                a.sitios_sin_escudo.clear();
            }
        });
    }
    if !a.permisos.is_empty() {
        let cuantos = match a.permisos.len() {
            1 => "Hay una decisión guardada.".to_owned(),
            n => format!("Hay {n} decisiones guardadas."),
        };
        ajuste(ui, p, "Permisos de los sitios", &cuantos, |ui| {
            if iconos::boton_texto(ui, "Olvidar todos").clicked() {
                a.permisos.clear();
            }
        });
    }
    ajuste(
        ui,
        p,
        "Datos de navegación",
        "Historial, cookies y archivos en caché.",
        |ui| {
            if iconos::boton_texto(ui, "Borrar…").clicked() {
                c.estado.borrar_datos = Some((true, false, true));
            }
        },
    );
}

/// Las listas que se usan y cuándo se bajaron.
fn filtros(
    ui: &mut Ui,
    apagadas: &mut Vec<String>,
    bloqueador: &Bloqueador,
    acciones: &mut Vec<Accion>,
    p: &Paleta,
) {
    for lista in &LISTAS {
        let mut encendida = !apagadas.iter().any(|id| id == lista.id);
        let antes = encendida;
        ajuste_si_no(ui, p, lista.nombre, lista.detalle, &mut encendida);
        if encendida && !antes {
            apagadas.retain(|id| id != lista.id);
        } else if antes && !encendida {
            apagadas.push(lista.id.to_owned());
        }
    }
    let (fecha, fallo) = bloqueador.estado();
    let trabajando = bloqueador.trabajando();
    let mut detalle = match fecha {
        Some(fecha) => {
            let fecha: chrono::DateTime<chrono::Local> = fecha.into();
            format!("Actualizadas el {}.", fecha.format("%d/%m/%Y a las %H:%M"))
        },
        None => "Sin listas, solo se bloquean los rastreadores más conocidos.".to_owned(),
    };
    if trabajando {
        detalle = "Actualizando…".to_owned();
    } else if fallo {
        detalle += " El último intento ha fallado: comprueba la conexión.";
    }
    ajuste(ui, p, "Actualización de las listas", &detalle, |ui| {
        ui.add_enabled_ui(!trabajando, |ui| {
            if iconos::boton_texto(ui, "Actualizar ahora").clicked() {
                acciones.push(Accion::ActualizarFiltros);
            }
        });
    });
}

fn acerca_de(ui: &mut Ui, c: &mut Contexto, p: &Paleta) {
    ui.horizontal(|ui| {
        let (zona, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
        carta::logotipo(ui, zona.center(), 72.0, p.oscuro, &mut c.estado.logotipos);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.add_space(12.0);
            ui.label(RichText::new(NOMBRE_APP).font(tema::semi(20.0)));
            let version = format!("Versión {}", env!("CARGO_PKG_VERSION"));
            ui.label(RichText::new(version).color(p.tenue));
        });
    });
    ui.add_space(14.0);
    ajuste(
        ui,
        p,
        "Motor",
        "Servo, escrito en Rust. No contiene código de Chromium.",
        |_| {},
    );
    let carpeta = c.almacen.carpeta.clone();
    let detalle = if c.almacen.privado {
        "Esta ventana es privada: no guarda actividad.".to_owned()
    } else {
        carpeta.display().to_string()
    };
    ajuste(ui, p, "Tus datos", &detalle, |ui| {
        if iconos::boton_texto(ui, "Abrir la carpeta").clicked()
            && open::that_detached(&carpeta).is_err()
        {
            c.estado.avisar("No se pudo abrir la carpeta");
        }
    });
}

// ----- Otras -----

fn fallo(ui: &mut Ui, c: &mut Contexto, p: &Paleta, motivo: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.28).max(20.0));
        ui.set_max_width(460.0);
        let (zona, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        iconos::pintar(ui.painter(), zona.center(), Icono::Aviso, 40.0, p.peligro);
        ui.add_space(8.0);
        ui.label(RichText::new("La página dejó de funcionar").heading());
        ui.add(Label::new("El resto de tus pestañas sigue abierto. Vuelve a cargarla para continuar.").wrap());
        ui.add_space(4.0);
        ui.add(Label::new(RichText::new(motivo).small().color(p.tenue)).wrap());
        ui.add_space(10.0);
        if iconos::boton_principal(ui, p, "Volver a cargar", true).clicked() {
            c.acciones.push(Accion::Recargar);
        }
    });
}

fn sin_cifrar(ui: &mut Ui, c: &mut Contexto, p: &Paleta, direccion: &str) {
    let Ok(url) = Url::parse(direccion) else {
        return;
    };
    let sitio = url.host_str().unwrap_or_default().to_owned();
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.28).max(20.0));
        ui.set_max_width(460.0);
        let (zona, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        iconos::pintar(ui.painter(), zona.center(), Icono::Aviso, 40.0, p.peligro);
        ui.add_space(8.0);
        ui.add(Label::new(RichText::new(format!("{sitio} no admite conexión cifrada")).heading()).wrap());
        ui.add(
            Label::new(
                "Si continúas, quien esté en tu misma red podría ver lo que haces en esta web o \
                 cambiar lo que te muestra. Para jugar o leer puede bastar; no escribas en ella \
                 contraseñas ni datos de pago.",
            )
            .wrap(),
        );
        ui.add_space(4.0);
        ui.add(
            Label::new(
                RichText::new("Vale solo para este sitio y hasta que cierres RustNav.")
                    .small()
                    .color(p.tenue),
            )
            .wrap(),
        );
        ui.add_space(10.0);
        if iconos::boton_principal(ui, p, "Continuar sin cifrar", true).clicked() {
            c.acciones.push(Accion::AbrirSinCifrar(url));
        }
        if iconos::boton_texto(ui, "Volver a intentarlo cifrada").clicked() {
            c.acciones.push(Accion::Recargar);
        }
    });
}

fn codigo_fuente(ui: &mut Ui, p: &Paleta, codigo: &Arc<str>) {
    Frame::new()
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            let lineas: Vec<&str> = codigo.lines().collect();
            ui.horizontal(|ui| {
                if iconos::boton_texto(ui, "Copiar todo").clicked() {
                    ui.ctx().copy_text(codigo.to_string());
                }
                let cuenta = format!("{} líneas", con_miles(lineas.len() as u64));
                ui.label(RichText::new(cuenta).color(p.tenue));
            });
            ui.add_space(6.0);
            let alto = ui.text_style_height(&egui::TextStyle::Monospace);
            ScrollArea::both()
                .auto_shrink([false, false])
                .show_rows(ui, alto, lineas.len(), |ui, visibles| {
                    for i in visibles {
                        ui.horizontal(|ui| {
                            let numero = Rect::from_min_size(ui.cursor().min, vec2(48.0, alto));
                            ui.painter().text(
                                numero.right_center(),
                                egui::Align2::RIGHT_CENTER,
                                i + 1,
                                FontId::monospace(12.0),
                                p.tenue,
                            );
                            ui.add_space(58.0);
                            let linea: String = lineas[i].chars().take(2000).collect();
                            ui.add(
                                Label::new(RichText::new(linea).monospace().color(p.texto))
                                    .extend()
                                    .selectable(true),
                            );
                        });
                    }
                });
        });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cifras_y_fechas_en_espanol() {
        assert_eq!(con_miles(0), "0");
        assert_eq!(con_miles(999), "999");
        assert_eq!(con_miles(1284), "1.284");
        assert_eq!(con_miles(1234567), "1.234.567");
        assert_eq!(tamano_legible(1536), "1,5 KB");
        let dia = chrono::NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        assert_eq!(fecha_larga(dia), "viernes, 18 de diciembre");
    }
}
