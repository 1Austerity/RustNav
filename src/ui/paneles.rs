//! Paneles que se despliegan desde la barra: pestañas, sitio, escudo, descargas y menú.

use egui::{
    Align, FontId, Id, Layout, Popup, PopupCloseBehavior, Rect, RectAlign, Response, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui, pos2, vec2,
};

use super::iconos::{self, Icono};
use super::tema::{self, Paleta};
use super::{Contexto, barra, paginas};
use crate::accion::Accion;
use crate::descargas::Estado;
use crate::direccion;
use crate::pestana::Contenido;

pub fn id_buscador() -> Id {
    Id::new("buscador-de-pestanas")
}

/// Panel que sigue abierto mientras se usa y se cierra al pulsar fuera.
fn panel(respuesta: &Response, ancho: f32, lado: RectAlign, contenido: impl FnOnce(&mut Ui)) {
    Popup::from_toggle_button_response(respuesta)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .align(lado)
        .gap(6.0)
        .show(|ui| {
            ui.set_width(ancho);
            contenido(ui);
        });
}

fn titulo(ui: &mut Ui, texto: &str) {
    ui.add(egui::Label::new(RichText::new(texto).font(tema::semi(15.0))).truncate());
}

/// Espacio interior para los paneles que no son una lista de entradas.
fn relleno(ui: &mut Ui, contenido: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contenido(ui);
        });
}

// ----- Buscar entre las pestañas -----

/// El botón dice cuántas hay abiertas.
pub fn buscador_de_pestanas(ui: &mut Ui, c: &mut Contexto, m: &Paleta, p: &Paleta) {
    let ayuda = "Buscar entre las pestañas (Ctrl+Mayús+A)";
    let respuesta = iconos::boton(ui, m, Icono::Nada, ayuda, true);
    let centro = respuesta.rect.center();
    let marco = Rect::from_center_size(centro, vec2(20.0, 17.0));
    ui.painter()
        .rect_stroke(marco, 4.0, Stroke::new(1.4_f32, m.texto), egui::StrokeKind::Inside);
    let total = c.pestanas.len();
    let cifra = if total > 99 { "99".to_owned() } else { total.to_string() };
    ui.painter().text(
        centro + vec2(0.0, 0.5),
        egui::Align2::CENTER_CENTER,
        cifra,
        tema::rotulo(11.5),
        m.texto,
    );
    if respuesta.clicked() {
        c.estado.filtro_pestanas.clear();
        c.estado.enfocar_filtro_pestanas = true;
    }
    Popup::from_toggle_button_response(&respuesta)
        .id(id_buscador())
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .align(RectAlign::BOTTOM_END)
        .gap(6.0)
        .show(|ui| {
            ui.set_width(360.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let campo = ui.add(
                TextEdit::singleline(&mut c.estado.filtro_pestanas)
                    .hint_text("Buscar entre las pestañas")
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(12, 8)),
            );
            if std::mem::take(&mut c.estado.enfocar_filtro_pestanas) {
                campo.request_focus();
            }
            let intro = campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(6.0);
            ScrollArea::vertical()
                .max_height(420.0)
                .show(ui, |ui| resultados(ui, c, p, intro));
        });
}

fn resultados(ui: &mut Ui, c: &mut Contexto, p: &Paleta, intro: bool) {
    let consulta = c.estado.filtro_pestanas.trim().to_lowercase();
    let coincide = |titulo: &str, url: &str| {
        titulo.to_lowercase().contains(&consulta) || url.to_lowercase().contains(&consulta)
    };
    let mut primera = true;
    let mut elegida = None;
    for i in 0..c.pestanas.len() {
        let pestana = &c.pestanas[i];
        let nombre = pestana.titulo_visible();
        if !coincide(&nombre, &pestana.url) {
            continue;
        }
        let (zona, respuesta) =
            ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
        if i == c.activa {
            iconos::seleccion(ui, p, zona);
        } else if respuesta.hovered() {
            ui.painter().rect_filled(zona, 6.0, p.resalte);
        }
        let y = zona.center().y;
        let icono = Rect::from_center_size(pos2(zona.left() + 20.0, y), vec2(16.0, 16.0));
        barra::icono_de_pestana(ui, p, pestana, icono);
        dos_lineas(
            ui,
            p,
            zona,
            &nombre,
            &direccion::sitio(&pestana.url).unwrap_or_default(),
            zona.right() - 34.0,
        );
        let id = pestana.id;
        let boton = Rect::from_center_size(pos2(zona.right() - 18.0, y), vec2(24.0, 24.0));
        let mut hijo = ui.new_child(egui::UiBuilder::new().max_rect(boton));
        if iconos::boton_medida(&mut hijo, p, Icono::Cerrar, "Cerrar pestaña", true, 24.0)
            .clicked()
        {
            c.acciones.push(Accion::CerrarPestana(id));
        } else if respuesta.clicked() || (intro && primera) {
            elegida = Some(Accion::Seleccionar(id));
        }
        primera = false;
    }

    let cerradas: Vec<_> = c
        .cerradas
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, g)| coincide(&g.titulo, &g.url))
        .take(6)
        .collect();
    if !cerradas.is_empty() {
        if !primera {
            iconos::separador(ui, p);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(RichText::new("Cerradas hace poco").small().color(p.tenue));
        });
        for (i, guardada) in cerradas {
            let (zona, respuesta) =
                ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
            if respuesta.hovered() {
                ui.painter().rect_filled(zona, 6.0, p.resalte);
            }
            let textura = c.estado.iconos.de(ui.ctx(), c.almacen, &guardada.url);
            let centro = pos2(zona.left() + 20.0, zona.center().y);
            let icono = Rect::from_center_size(centro, vec2(16.0, 16.0));
            iconos::sitio(ui.painter(), p, icono, textura.as_ref(), &guardada.url);
            let nombre = if guardada.titulo.is_empty() {
                &guardada.url
            } else {
                &guardada.titulo
            };
            dos_lineas(
                ui,
                p,
                zona,
                nombre,
                &direccion::sitio(&guardada.url).unwrap_or_default(),
                zona.right() - 12.0,
            );
            if respuesta.clicked() || (intro && primera) {
                elegida = Some(Accion::ReabrirCerrada(i));
            }
            primera = false;
        }
    } else if primera {
        relleno(ui, |ui| {
            ui.label(RichText::new("Ninguna pestaña coincide.").color(p.tenue));
        });
    }
    if let Some(accion) = elegida {
        c.acciones.push(accion);
        ui.close();
    }
}

/// Título y debajo un detalle, a la derecha del icono de una fila.
pub fn dos_lineas(
    ui: &Ui,
    p: &Paleta,
    zona: Rect,
    titulo: &str,
    detalle: &str,
    derecha: f32,
) {
    let x = zona.left() + 40.0;
    let y = zona.center().y;
    let separacion = if detalle.is_empty() { 0.0 } else { 8.0 };
    iconos::linea(
        ui.painter(),
        pos2(x, y - separacion),
        titulo,
        FontId::proportional(13.5),
        p.texto,
        derecha - x,
    );
    iconos::linea(
        ui.painter(),
        pos2(x, y + separacion + 1.0),
        detalle,
        FontId::proportional(12.0),
        p.tenue,
        derecha - x,
    );
}

// ----- Información del sitio -----

fn nombre_de_permiso(permiso: &str) -> &'static str {
    match permiso.split(['(', ' ', '{']).next().unwrap_or_default() {
        "Geolocation" => "Ubicación",
        "Notifications" => "Notificaciones",
        "Push" => "Mensajes en segundo plano",
        "Camera" => "Cámara",
        "Microphone" => "Micrófono",
        "Speaker" => "Altavoces",
        "Midi" => "Dispositivos MIDI",
        "DeviceInfo" => "Datos de tus dispositivos",
        "BackgroundSync" => "Sincronización en segundo plano",
        "Bluetooth" => "Bluetooth",
        "PersistentStorage" => "Almacenamiento permanente",
        "ScreenWakeLock" => "Mantener la pantalla encendida",
        "Gamepad" => "Mando de juego",
        _ => "Otro permiso",
    }
}

/// Botón a la izquierda de la dirección: dice si la conexión es segura.
pub fn sitio(ui: &mut Ui, c: &mut Contexto, h: &Paleta, p: &Paleta, visible: &str) {
    let insegura = visible.starts_with("http://");
    let cifrada = visible.starts_with("https://");
    let icono = if cifrada {
        Icono::Candado
    } else if insegura {
        Icono::Aviso
    } else {
        Icono::Archivo
    };
    let respuesta = if insegura {
        // Con palabras: un icono solo pasa inadvertido.
        let texto = RichText::new("No segura").font(tema::semi(12.5)).color(h.peligro);
        ui.add(
            egui::Button::new(texto)
                .fill(h.peligro.gamma_multiply(0.14))
                .stroke(Stroke::NONE)
                .min_size(vec2(0.0, 26.0)),
        )
        .on_hover_text("Información del sitio")
    } else {
        iconos::boton_medida(ui, h, icono, "Información del sitio", true, 28.0)
    };

    let url = c.pestana().url.clone();
    let Some(sitio) = direccion::sitio(&url) else {
        return;
    };
    let origen = direccion::origen(&url).unwrap_or_default();
    panel(&respuesta, 320.0, RectAlign::BOTTOM_START, |ui| {
        relleno(ui, |ui| {
            titulo(ui, &sitio);
            ui.add_space(4.0);
            let (color, estado, detalle) = if cifrada {
                (
                    p.acento,
                    "Conexión cifrada",
                    "Nadie en el camino puede leer lo que envías o recibes.",
                )
            } else {
                (
                    p.peligro,
                    "Conexión sin cifrar",
                    "No escribas contraseñas ni datos bancarios: otros podrían leerlos.",
                )
            };
            ui.label(RichText::new(estado).color(color));
            ui.add(egui::Label::new(RichText::new(detalle).small().color(p.tenue)).wrap());

            let prefijo = format!("{origen}|");
            let mut permisos: Vec<String> = c
                .almacen
                .ajustes
                .permisos
                .keys()
                .filter(|k| k.starts_with(&prefijo))
                .cloned()
                .collect();
            permisos.sort();
            if !permisos.is_empty() {
                ui.add_space(8.0);
                titulo(ui, "Permisos");
                for clave in permisos {
                    let mut permitido = c.almacen.ajustes.permisos[&clave];
                    let nombre = nombre_de_permiso(&clave[prefijo.len()..]);
                    if iconos::fila_interruptor(ui, p, nombre, &mut permitido) {
                        c.almacen.ajustes.permisos.insert(clave, permitido);
                        c.almacen.marcar_ajustes();
                    }
                }
            }
        });
        iconos::separador(ui, p);
        let borrar = iconos::entrada_menu(
            ui,
            p,
            Some(Icono::Papelera),
            "Borrar cookies y datos de este sitio",
            "",
            true,
        );
        if borrar.clicked() {
            c.acciones.push(Accion::BorrarSitio(sitio.clone()));
            ui.close();
        }
        if iconos::entrada_menu(ui, p, Some(Icono::Copiar), "Copiar la dirección", "", true)
            .clicked()
        {
            ui.ctx().copy_text(url.clone());
            c.estado.avisar("Dirección copiada");
            ui.close();
        }
    });
}

// ----- Escudo -----

pub fn escudo(ui: &mut Ui, c: &mut Contexto, h: &Paleta, p: &Paleta) {
    let url = c.pestana().url.clone();
    let sitio = (c.pestana().contenido == Contenido::Web)
        .then(|| direccion::sitio(&url))
        .flatten();
    let activo = match &sitio {
        Some(_) => c.almacen.con_escudo(&url),
        None => c.almacen.ajustes.bloquear_rastreadores,
    };
    let bloqueados = c.pestana().bloqueados;
    let respuesta = iconos::boton_medida(ui, h, Icono::Escudo, "Escudo", true, 30.0);
    if !activo {
        // Tachado: protección apagada aquí.
        let z = respuesta.rect.shrink(8.0);
        for (color, grosor) in [(h.marco, 4.5_f32), (h.texto, 1.5_f32)] {
            ui.painter().line_segment(
                [z.left_bottom(), z.right_top()],
                Stroke::new(grosor, color),
            );
        }
    } else if bloqueados > 0 {
        insignia(ui, h, respuesta.rect, bloqueados);
    }

    panel(&respuesta, 330.0, RectAlign::BOTTOM_END, |ui| {
        relleno(ui, |ui| {
            match &sitio {
                Some(sitio) => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(bloqueados.to_string()).font(tema::rotulo(40.0)));
                        ui.vertical(|ui| {
                            ui.add_space(9.0);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let texto = if bloqueados == 1 {
                                "rastreador bloqueado"
                            } else {
                                "rastreadores bloqueados"
                            };
                            ui.label(texto);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("en {sitio}")).small().color(p.tenue),
                                )
                                .truncate(),
                            );
                        });
                    });
                    dominios(ui, c, p);
                    ui.add_space(6.0);
                    let general = c.almacen.ajustes.bloquear_rastreadores;
                    let mut encendido = activo;
                    if general
                        && iconos::fila_interruptor(
                            ui,
                            p,
                            &format!("Proteger en {sitio}"),
                            &mut encendido,
                        )
                    {
                        c.acciones.push(Accion::AlternarEscudo(sitio.clone()));
                    }
                    if general && !activo {
                        let nota = "Si la página ya funciona bien, vuelve a encenderlo.";
                        ui.label(RichText::new(nota).small().color(p.tenue));
                    }
                },
                None => {
                    titulo(ui, "Escudo");
                    let texto = "Abre una página para ver qué rastreadores intenta cargar.";
                    ui.add(egui::Label::new(RichText::new(texto).color(p.tenue)).wrap());
                },
            }
        });
        iconos::separador(ui, p);
        relleno(ui, |ui| {
            ui.label(RichText::new("En todos los sitios").small().color(p.tenue));
            let a = &mut c.almacen.ajustes;
            let mut cambio = false;
            for (texto, valor) in [
                ("Bloquear rastreadores y publicidad", &mut a.bloquear_rastreadores),
                ("Solo conexiones cifradas", &mut a.solo_https),
                ("Bloquear ventanas emergentes", &mut a.bloquear_emergentes),
            ] {
                cambio |= iconos::fila_interruptor(ui, p, texto, valor);
            }
            if cambio {
                c.almacen.marcar_ajustes();
            }
        });
        iconos::separador(ui, p);
        if iconos::entrada_menu(ui, p, Some(Icono::Ajustes), "Más opciones de privacidad", "", true)
            .clicked()
        {
            c.estado.seccion_ajustes = paginas::SECCION_PRIVACIDAD;
            c.acciones.push(Accion::MostrarPagina(Contenido::Ajustes));
            ui.close();
        }
    });
}

fn dominios(ui: &mut Ui, c: &Contexto, p: &Paleta) {
    let lista = &c.pestana().dominios_bloqueados;
    if lista.is_empty() {
        return;
    }
    ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (dominio, veces) in lista {
            let (zona, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
            let y = zona.center().y;
            let fuente = FontId::proportional(12.5);
            let cuenta = ui.painter().text(
                pos2(zona.right() - 6.0, y),
                egui::Align2::RIGHT_CENTER,
                veces.to_string(),
                fuente.clone(),
                p.tenue,
            );
            iconos::linea(
                ui.painter(),
                pos2(zona.left(), y),
                dominio,
                fuente,
                p.tenue,
                cuenta.left() - zona.left() - 8.0,
            );
        }
    });
}

fn insignia(ui: &Ui, p: &Paleta, boton: Rect, numero: u32) {
    let texto = if numero > 99 { "99+".to_owned() } else { numero.to_string() };
    let galera = ui
        .painter()
        .layout_no_wrap(texto, tema::rotulo(9.5), p.sobre_acento);
    let medida = vec2((galera.size().x + 7.0).max(14.0), 13.0);
    let zona = Rect::from_center_size(boton.right_top() + vec2(-7.0, 7.5), medida);
    ui.painter().rect_filled(zona.expand(1.5), 5.5, p.marco);
    ui.painter().rect_filled(zona, 4.0, p.acento);
    let posicion = zona.center() - galera.size() / 2.0;
    ui.painter().galley(posicion, galera, p.sobre_acento);
}

// ----- Descargas -----

pub fn descargas(ui: &mut Ui, c: &mut Contexto, m: &Paleta, p: &Paleta) {
    let en_curso: Vec<_> = c
        .descargas
        .iter()
        .filter(|d| d.estado() == Estado::EnCurso)
        .cloned()
        .collect();
    let respuesta = iconos::boton(ui, m, Icono::Descarga, "Descargas", true);
    if !en_curso.is_empty() {
        // Avance conjunto bajo el icono, visible sin abrir nada.
        use std::sync::atomic::Ordering::Relaxed;
        let total: u64 = en_curso.iter().map(|d| d.total.load(Relaxed)).sum();
        let hecho: u64 = en_curso.iter().map(|d| d.recibidos.load(Relaxed)).sum();
        let avance = if total > 0 { (hecho as f32 / total as f32).min(1.0) } else { 0.5 };
        let b = respuesta.rect;
        let via = Rect::from_min_size(
            pos2(b.left() + 7.0, b.bottom() - 5.0),
            vec2(b.width() - 14.0, 3.0),
        );
        ui.painter().rect_filled(via, 1.5, m.borde);
        let hecha = Rect::from_min_size(via.min, vec2(via.width() * avance, 3.0));
        ui.painter().rect_filled(hecha, 1.5, m.acento);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(200));
    }

    panel(&respuesta, 360.0, RectAlign::BOTTOM_END, |ui| {
        let elementos = paginas::elementos_descargados(c);
        relleno(ui, |ui| titulo(ui, "Descargas"));
        if elementos.is_empty() {
            relleno(ui, |ui| {
                let texto = "Los archivos que descargues aparecerán aquí.";
                ui.add(egui::Label::new(RichText::new(texto).color(p.tenue)).wrap());
            });
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        for elemento in elementos.iter().take(5) {
            paginas::fila_descarga(ui, c, p, elemento);
        }
        iconos::separador(ui, p);
        if iconos::entrada_menu(ui, p, Some(Icono::Carpeta), "Abrir la carpeta de descargas", "", true)
            .clicked()
        {
            let carpeta = crate::descargas::carpeta_descargas();
            if open::that_detached(carpeta).is_err() {
                c.estado.avisar("No se pudo abrir la carpeta");
            }
            ui.close();
        }
        if iconos::entrada_menu(ui, p, Some(Icono::Descarga), "Ver todas", "Ctrl+J", true)
            .clicked()
        {
            c.acciones.push(Accion::MostrarPagina(Contenido::Descargas));
            ui.close();
        }
    });
}

// ----- Menú principal -----

pub fn menu_principal(ui: &mut Ui, c: &mut Contexto, m: &Paleta, p: &Paleta) {
    let respuesta = iconos::boton(ui, m, Icono::Menu, "Menú", true);
    let es_web = c.pestana().contenido == Contenido::Web;
    let zoom = c.pestana().zoom;
    panel(&respuesta, 300.0, RectAlign::BOTTOM_END, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let elegidas = std::cell::RefCell::new(&mut *c.acciones);
        let entrada = |ui: &mut Ui, icono, texto: &str, atajo: &str, activa, accion| {
            if iconos::entrada_menu(ui, p, Some(icono), texto, atajo, activa).clicked() {
                elegidas.borrow_mut().push(accion);
                ui.close();
            }
        };
        use Accion::MostrarPagina as Pagina;
        entrada(ui, Icono::Mas, "Nueva pestaña", "Ctrl+T", true, Accion::NuevaPestana);
        entrada(ui, Icono::VentanaNueva, "Nueva ventana", "Ctrl+N", true, Accion::NuevaVentana);
        entrada(
            ui,
            Icono::Privado,
            "Nueva ventana privada",
            "Ctrl+Mayús+N",
            true,
            Accion::VentanaPrivada,
        );
        iconos::separador(ui, p);
        entrada(ui, Icono::Historial, "Historial", "Ctrl+H", true, Pagina(Contenido::Historial));
        entrada(
            ui,
            Icono::Estrella,
            "Marcadores",
            "Ctrl+Mayús+O",
            true,
            Pagina(Contenido::Marcadores),
        );
        entrada(ui, Icono::Descarga, "Descargas", "Ctrl+J", true, Pagina(Contenido::Descargas));
        iconos::separador(ui, p);
        if let Some(accion) = fila_zoom(ui, p, zoom) {
            elegidas.borrow_mut().push(accion);
        }
        iconos::separador(ui, p);
        entrada(ui, Icono::Lupa, "Buscar en la página", "Ctrl+F", es_web, Accion::AbrirBusqueda);
        entrada(
            ui,
            Icono::Camara,
            "Capturar la página",
            "Ctrl+Mayús+S",
            es_web,
            Accion::CapturaPantalla,
        );
        entrada(ui, Icono::Imprimir, "Imprimir", "Ctrl+P", es_web, Accion::Imprimir);
        entrada(ui, Icono::Guardar, "Guardar la página", "Ctrl+S", es_web, Accion::GuardarPagina);
        entrada(ui, Icono::Codigo, "Ver el código", "Ctrl+U", es_web, Accion::VerCodigo);
        iconos::separador(ui, p);
        entrada(ui, Icono::Ajustes, "Ajustes", "Ctrl+,", true, Pagina(Contenido::Ajustes));
        entrada(ui, Icono::Salir, "Salir", "Ctrl+Mayús+Q", true, Accion::Salir);
    });
}

/// El zoom se ajusta sin cerrar el menú, con la pantalla completa al lado.
fn fila_zoom(ui: &mut Ui, p: &Paleta, zoom: f32) -> Option<Accion> {
    let (zona, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let y = zona.center().y;
    iconos::linea(
        ui.painter(),
        pos2(zona.left() + 40.0, y),
        "Zoom",
        FontId::proportional(14.0),
        p.texto,
        80.0,
    );
    let mut ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(zona)
            .layout(Layout::right_to_left(Align::Center)),
    );
    ui.spacing_mut().item_spacing.x = 2.0;
    ui.add_space(4.0);
    let mut accion = None;
    let mut boton = |ui: &mut Ui, icono, ayuda: &str, pulsada: Accion| {
        if iconos::boton_medida(ui, p, icono, ayuda, true, 30.0).clicked() {
            accion = Some(pulsada);
        }
    };
    boton(
        &mut ui,
        Icono::PantallaCompleta,
        "Pantalla completa (F11)",
        Accion::PantallaCompleta,
    );
    ui.add_space(8.0);
    boton(&mut ui, Icono::Mas, "Acercar (Ctrl++)", Accion::Zoom(1.1));
    let cifra = egui::Button::new(format!("{:.0} %", zoom * 100.0))
        .frame_when_inactive(false)
        .stroke(Stroke::NONE)
        .min_size(vec2(58.0, 30.0));
    let normal = ui.add(cifra).on_hover_text("Tamaño normal (Ctrl+0)").clicked();
    boton(&mut ui, Icono::Menos, "Alejar (Ctrl+-)", Accion::Zoom(1.0 / 1.1));
    if normal { Some(Accion::ZoomNormal) } else { accion }
}
