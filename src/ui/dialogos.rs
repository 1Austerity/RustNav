//! Lo que la página (o el navegador) pregunta al usuario: diálogos de JavaScript,
//! permisos, contraseñas, listas desplegables, colores y menú contextual.

use std::time::Duration;

use egui::{
    Align, Frame, Id, Key, Layout, Margin, Pos2, Rect, RichText, ScrollArea, TextEdit, vec2,
};
use servo::{
    ContextMenuAction, ContextMenuItem, EmbedderControl, PermissionFeature, RgbColor,
    SelectElementOption, SelectElementOptionOrOptgroup, SimpleDialog,
};

use super::{AvanceImpresion, Contexto};
use super::iconos::{self, Icono};
use super::tema::{self, Paleta};
use crate::accion::Accion;
use crate::pestana::Pendiente;

pub fn dibujar(ctx: &egui::Context, c: &mut Contexto, p: &Paleta) {
    borrar_datos(ctx, c, p);
    confirmar_descarga(ctx, c, p);
    imprimiendo(ctx, c);
    let activa = c.activa;
    let Some(pendiente) = c.pestanas[activa].pendientes.pop_front() else {
        return;
    };
    let restante = match pendiente {
        Pendiente::Control(control) => control_de_pagina(ctx, c, p, control).map(Pendiente::Control),
        Pendiente::Permiso { peticion, sitio, clave } => {
            // Escape lo bloquea solo por esta vez.
            let descartado = ctx.input(|i| i.key_pressed(Key::Escape));
            let mut eleccion = descartado.then_some(false);
            let clave_recordar = Id::new(("recordar", &sitio));
            let mut recordar: bool =
                ctx.data_mut(|d| d.get_temp(clave_recordar).unwrap_or(false));
            modal(ctx, "permiso", 380.0, |ui| {
                titulo(ui, &format!("{sitio} quiere {}", describir(peticion.feature())));
                if clave.is_some() {
                    iconos::fila_interruptor(ui, p, "Recordar para este sitio", &mut recordar);
                }
                botones(ui, |ui| {
                    if iconos::boton_principal(ui, p, "Permitir", true).clicked() {
                        eleccion = Some(true);
                    }
                    if iconos::boton_texto(ui, "Bloquear").clicked() {
                        eleccion = Some(false);
                    }
                });
            });
            ctx.data_mut(|d| d.insert_temp(clave_recordar, recordar));
            match eleccion {
                Some(permitir) => {
                    if let Some(clave) = clave.filter(|_| recordar && !descartado) {
                        c.almacen.ajustes.permisos.insert(clave, permitir);
                        c.almacen.marcar_ajustes();
                    }
                    if permitir {
                        peticion.allow();
                    } else {
                        peticion.deny();
                    }
                    None
                },
                None => Some(Pendiente::Permiso { peticion, sitio, clave }),
            }
        },
        Pendiente::Autenticacion {
            peticion,
            mut usuario,
            mut clave,
        } => {
            let mut aceptar = false;
            let mut cancelar = ctx.input(|i| i.key_pressed(Key::Escape));
            modal(ctx, "autenticacion", 360.0, |ui| {
                titulo(ui, "Iniciar sesión");
                let sitio = peticion.url().host_str().unwrap_or("el servidor");
                let destino = if peticion.for_proxy() {
                    "El proxy"
                } else {
                    sitio
                };
                ui.label(format!("{destino} pide usuario y contraseña."));
                if peticion.url().scheme() == "http" {
                    ui.colored_label(p.peligro, "La conexión no está cifrada.");
                }
                ui.add(
                    TextEdit::singleline(&mut usuario)
                        .hint_text("Usuario")
                        .margin(Margin::symmetric(10, 8))
                        .desired_width(f32::INFINITY),
                );
                let campo = ui.add(
                    TextEdit::singleline(&mut clave)
                        .hint_text("Contraseña")
                        .margin(Margin::symmetric(10, 8))
                        .password(true)
                        .desired_width(f32::INFINITY),
                );
                aceptar = campo.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                botones(ui, |ui| {
                    aceptar |=
                        iconos::boton_principal(ui, p, "Iniciar sesión", true).clicked();
                    cancelar |= iconos::boton_texto(ui, "Cancelar").clicked();
                });
            });
            if aceptar {
                peticion.authenticate(usuario, clave);
                None
            } else if cancelar {
                None
            } else {
                Some(Pendiente::Autenticacion {
                    peticion,
                    usuario,
                    clave,
                })
            }
        },
    };
    if let Some(pendiente) = restante {
        c.pestanas[activa].pendientes.push_front(pendiente);
    }
}

fn modal(ctx: &egui::Context, nombre: &str, ancho: f32, contenido: impl FnOnce(&mut egui::Ui)) {
    egui::Modal::new(Id::new(nombre))
        .frame(Frame::window(&ctx.global_style()).inner_margin(Margin::same(20)))
        .show(ctx, |ui| {
            ui.set_width(ancho);
            contenido(ui);
        });
}

fn titulo(ui: &mut egui::Ui, texto: &str) {
    ui.add(egui::Label::new(RichText::new(texto).font(tema::semi(17.0))).wrap());
    ui.add_space(4.0);
}

/// Al abrirse un diálogo, el teclado va a su control principal.
fn enfocar_si_nada(control: &egui::Response) {
    if control.ctx.memory(|m| m.focused().is_none()) {
        control.request_focus();
    }
}

/// Al pie y a la derecha. El primero que se añade queda en el extremo.
fn botones(ui: &mut egui::Ui, contenido: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(12.0);
    ui.with_layout(Layout::right_to_left(Align::Min), contenido);
}

fn describir(permiso: PermissionFeature) -> &'static str {
    match permiso {
        PermissionFeature::Geolocation => "conocer tu ubicación",
        PermissionFeature::Notifications => "enviarte notificaciones",
        PermissionFeature::Push => "enviarte mensajes en segundo plano",
        PermissionFeature::Camera => "usar tu cámara",
        PermissionFeature::Microphone => "usar tu micrófono",
        PermissionFeature::Speaker => "usar tus altavoces",
        PermissionFeature::Midi => "usar dispositivos MIDI",
        PermissionFeature::DeviceInfo => "ver información de tus dispositivos",
        PermissionFeature::BackgroundSync => "sincronizar en segundo plano",
        PermissionFeature::Bluetooth => "conectarse por Bluetooth",
        PermissionFeature::PersistentStorage => "guardar datos de forma permanente",
        PermissionFeature::ScreenWakeLock(_) => "mantener la pantalla encendida",
        PermissionFeature::Gamepad => "usar tu mando de juego",
    }
}

fn traducir(accion: &ContextMenuAction) -> &'static str {
    match accion {
        ContextMenuAction::GoBack => "Atrás",
        ContextMenuAction::GoForward => "Adelante",
        ContextMenuAction::Reload => "Recargar",
        ContextMenuAction::CopyLink => "Copiar dirección del enlace",
        ContextMenuAction::OpenLinkInNewWebView => "Abrir enlace en pestaña nueva",
        ContextMenuAction::CopyImageLink => "Copiar dirección de la imagen",
        ContextMenuAction::OpenImageInNewView => "Abrir imagen en pestaña nueva",
        ContextMenuAction::Cut => "Cortar",
        ContextMenuAction::Copy => "Copiar",
        ContextMenuAction::Paste => "Pegar",
        ContextMenuAction::SelectAll => "Seleccionar todo",
        ContextMenuAction::Undo => "Deshacer",
        ContextMenuAction::Redo => "Rehacer",
    }
}

fn icono_de(accion: &ContextMenuAction) -> Icono {
    match accion {
        ContextMenuAction::GoBack => Icono::Atras,
        ContextMenuAction::GoForward => Icono::Adelante,
        ContextMenuAction::Reload => Icono::Recargar,
        ContextMenuAction::OpenLinkInNewWebView | ContextMenuAction::OpenImageInNewView => {
            Icono::Mas
        },
        ContextMenuAction::Copy
        | ContextMenuAction::CopyLink
        | ContextMenuAction::CopyImageLink => Icono::Copiar,
        ContextMenuAction::Cut => Icono::Cortar,
        ContextMenuAction::Paste => Icono::Pegar,
        _ => Icono::Nada,
    }
}

/// Coloca un panel flotante junto a un punto de la página y detecta el clic fuera.
fn flotante(
    ctx: &egui::Context,
    nombre: &str,
    posicion: Pos2,
    contenido: impl FnOnce(&mut egui::Ui),
) -> bool {
    let area = egui::Area::new(Id::new(nombre))
        .order(egui::Order::Foreground)
        .fixed_pos(posicion)
        .constrain(true)
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, contenido);
        });
    let zona: Rect = area.response.rect;
    // El clic que abre el menú puede llegar en su primer fotograma: no debe cerrarlo.
    let fotograma = ctx.cumulative_frame_nr();
    let clave = Id::new(("visto", nombre));
    let recien_abierto = ctx.data_mut(|d| {
        // Fotogramas en que se abrió y en que se vio por última vez. Se guarda el de
        // apertura porque egui puede dibujar dos veces el mismo fotograma.
        let apertura = match d.get_temp::<(u64, u64)>(clave) {
            Some((apertura, ultimo)) if fotograma <= ultimo + 1 => apertura,
            _ => fotograma,
        };
        d.insert_temp(clave, (apertura, fotograma));
        apertura == fotograma
    });
    ctx.input(|i| {
        i.key_pressed(Key::Escape)
            || (!recien_abierto
                && i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|x| !zona.contains(x)))
    })
}

/// Devuelve el control si sigue abierto.
fn control_de_pagina(
    ctx: &egui::Context,
    c: &mut Contexto,
    p: &Paleta,
    control: EmbedderControl,
) -> Option<EmbedderControl> {
    let ppp = ctx.pixels_per_point();
    let origen = c.estado.zona_web.min;
    let punto = |x: i32, y: i32| origen + vec2(x as f32 / ppp, y as f32 / ppp);

    match control {
        EmbedderControl::SimpleDialog(dialogo) => {
            let sitio = url::Url::parse(&c.pestana().url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_else(|| "La página".into());
            dialogo_javascript(ctx, p, dialogo, &sitio).map(EmbedderControl::SimpleDialog)
        },
        EmbedderControl::ContextMenu(menu) => {
            let posicion = menu.position();
            let info = menu.element_info();
            let enlace = info.link_url.clone();
            let imagen = info.image_url.clone();
            let estrella = if c.almacen.es_marcador(&c.pestana().url) {
                (Some(Icono::EstrellaLlena), "Quitar de marcadores")
            } else {
                (Some(Icono::Estrella), "Guardar en marcadores")
            };
            let pestana = c.pestana();
            let (volver, avanzar) = (pestana.puede_volver(), pestana.puede_avanzar());
            let mut elegida = None;
            let mut extra = None;
            let fuera = flotante(
                ctx,
                "contextual",
                punto(posicion.min.x, posicion.min.y),
                |ui| {
                    ui.set_width(280.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let entrada = |ui: &mut egui::Ui, icono, texto: &str, activa: bool| {
                        iconos::entrada_menu(ui, p, icono, texto, "", activa).clicked()
                    };
                    for item in menu.items() {
                        match item {
                            ContextMenuItem::Item {
                                action, enabled, ..
                            } => {
                                // El recorrido de la pestaña incluye páginas internas
                                // que el motor no conoce.
                                let (activa, propia) = match action {
                                    ContextMenuAction::GoBack => (volver, Some(Accion::Atras)),
                                    ContextMenuAction::GoForward => {
                                        (avanzar, Some(Accion::Adelante))
                                    },
                                    _ => (*enabled, None),
                                };
                                if entrada(ui, Some(icono_de(action)), traducir(action), activa) {
                                    match propia {
                                        Some(accion) => extra = Some(accion),
                                        None => elegida = Some(*action),
                                    }
                                }
                            },
                            ContextMenuItem::Separator => iconos::separador(ui, p),
                        }
                    }
                    iconos::separador(ui, p);
                    if let Some(url) = &enlace
                        && entrada(ui, Some(Icono::Descarga), "Descargar el enlace", true)
                    {
                        extra = Some(Accion::Descargar(url.clone()));
                    }
                    if let Some(url) = &imagen
                        && entrada(ui, Some(Icono::Guardar), "Guardar la imagen", true)
                    {
                        extra = Some(Accion::Descargar(url.clone()));
                    }
                    if entrada(ui, estrella.0, estrella.1, true) {
                        extra = Some(Accion::AlternarMarcador);
                    }
                    if entrada(ui, Some(Icono::Codigo), "Ver el código", true) {
                        extra = Some(Accion::VerCodigo);
                    }
                },
            );
            if let Some(accion) = elegida {
                menu.select(accion);
                None
            } else if let Some(accion) = extra {
                c.acciones.push(accion);
                menu.dismiss();
                None
            } else if fuera {
                menu.dismiss();
                None
            } else {
                Some(EmbedderControl::ContextMenu(menu))
            }
        },
        EmbedderControl::SelectElement(mut lista) => {
            let posicion = lista.position();
            let multiple = lista.allow_select_multiple();
            let mut marcadas = lista.selected_options();
            let mut terminar = false;
            let ancho = (posicion.width() as f32 / ppp).max(160.0);
            let fuera = flotante(
                ctx,
                "desplegable",
                punto(posicion.min.x, posicion.max.y),
                |ui| {
                    ui.set_min_width(ancho);
                    let mut opcion = |ui: &mut egui::Ui, o: &SelectElementOption| {
                        let marcada = marcadas.contains(&o.id);
                        let boton = egui::Button::selectable(marcada, &o.label)
                            .stroke(egui::Stroke::NONE);
                        if ui.add_enabled(!o.is_disabled, boton).clicked() {
                            if !multiple {
                                marcadas = vec![o.id];
                                terminar = true;
                            } else if marcada {
                                marcadas.retain(|&m| m != o.id);
                            } else {
                                marcadas.push(o.id);
                            }
                        }
                    };
                    let justificada = Layout::top_down_justified(Align::Min);
                    let zona = ScrollArea::vertical().max_height(320.0);
                    zona.show(ui, |ui| ui.with_layout(justificada, |ui| {
                        for elemento in lista.options() {
                            match elemento {
                                SelectElementOptionOrOptgroup::Option(o) => opcion(ui, o),
                                SelectElementOptionOrOptgroup::Optgroup { label, options } => {
                                    ui.label(RichText::new(label).small().color(p.tenue));
                                    for o in options {
                                        opcion(ui, o);
                                    }
                                },
                            }
                        }
                    }));
                },
            );
            lista.select(marcadas);
            if terminar || fuera {
                lista.submit();
                None
            } else {
                Some(EmbedderControl::SelectElement(lista))
            }
        },
        EmbedderControl::ColorPicker(mut selector) => {
            let posicion = selector.position();
            let actual = selector.current_color().unwrap_or(RgbColor {
                red: 0,
                green: 0,
                blue: 0,
            });
            let mut color = egui::Color32::from_rgb(actual.red, actual.green, actual.blue);
            let mut aceptar = false;
            let fuera = flotante(
                ctx,
                "color",
                punto(posicion.min.x, posicion.max.y),
                |ui| {
                    ui.spacing_mut().slider_width = 220.0;
                    egui::color_picker::color_picker_color32(
                        ui,
                        &mut color,
                        egui::color_picker::Alpha::Opaque,
                    );
                    ui.add_space(4.0);
                    aceptar = iconos::boton_principal(ui, p, "Elegir", true).clicked();
                },
            );
            selector.select(Some(RgbColor {
                red: color.r(),
                green: color.g(),
                blue: color.b(),
            }));
            if aceptar || fuera {
                selector.submit();
                None
            } else {
                Some(EmbedderControl::ColorPicker(selector))
            }
        },
        // Los demás controles se resuelven al llegar.
        otro => Some(otro),
    }
}

fn dialogo_javascript(
    ctx: &egui::Context,
    p: &Paleta,
    mut dialogo: SimpleDialog,
    sitio: &str,
) -> Option<SimpleDialog> {
    let mut aceptar = false;
    let mut cancelar = ctx.input(|i| i.key_pressed(Key::Escape));
    modal(ctx, "dialogo-pagina", 400.0, |ui| {
        titulo(ui, &format!("{sitio} dice"));
        ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            ui.add(egui::Label::new(dialogo.message()).wrap());
        });
        if let SimpleDialog::Prompt(pregunta) = &mut dialogo {
            let mut valor = pregunta.current_value().to_owned();
            let campo = ui.add(
                TextEdit::singleline(&mut valor)
                    .margin(Margin::symmetric(10, 8))
                    .desired_width(f32::INFINITY),
            );
            if campo.changed() {
                pregunta.set_current_value(&valor);
            }
            aceptar |= campo.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            // Después de mirar Intro: devolver el foco antes ocultaría que lo soltó.
            enfocar_si_nada(&campo);
        }
        botones(ui, |ui| {
            let boton = iconos::boton_principal(ui, p, "Aceptar", true);
            enfocar_si_nada(&boton);
            aceptar |= boton.clicked();
            if !matches!(dialogo, SimpleDialog::Alert(_)) {
                cancelar |= iconos::boton_texto(ui, "Cancelar").clicked();
            }
        });
    });
    if aceptar {
        dialogo.confirm();
        None
    } else if cancelar {
        dialogo.dismiss();
        None
    } else {
        Some(dialogo)
    }
}

fn imprimiendo(ctx: &egui::Context, c: &mut Contexto) {
    let Some(avance) = c.estado.imprimiendo else {
        return;
    };
    let mut cancelar = ctx.input(|i| i.key_pressed(Key::Escape));
    modal(ctx, "imprimiendo", 340.0, |ui| {
        titulo(ui, "Imprimiendo la página");
        ui.label(match avance {
            AvanceImpresion::Preparando => "Preparando las hojas…".to_owned(),
            AvanceImpresion::Hoja { numero, total } => format!("Hoja {numero} de {total}"),
        });
        botones(ui, |ui| cancelar |= iconos::boton_texto(ui, "Cancelar").clicked());
    });
    if cancelar {
        c.acciones.push(Accion::CancelarImpresion);
    }
    // Para notar que una página no termina de cargar.
    ctx.request_repaint_after(Duration::from_millis(250));
}

fn confirmar_descarga(ctx: &egui::Context, c: &mut Contexto, p: &Paleta) {
    let Some(oferta) = c.estado.confirmar_descarga.take() else {
        return;
    };
    let programa = oferta.es_programa();
    let mut descargar = false;
    let mut cerrar = ctx.input(|i| i.key_pressed(Key::Escape));
    modal(ctx, "confirmar-descarga", 420.0, |ui| {
        let origen = oferta.origen();
        let texto = if programa {
            titulo(ui, "Este archivo es un programa");
            format!("Puede dañar tu equipo. Descárgalo solo si confías en {origen}.")
        } else {
            titulo(ui, "La página quiere descargar un archivo");
            format!("Viene de {origen}. Si no lo has pedido, cancélalo.")
        };
        ui.add(egui::Label::new(texto).wrap());
        ui.add(egui::Label::new(RichText::new(oferta.nombre()).small().color(p.tenue)).wrap());
        botones(ui, |ui| {
            // Lo prudente es lo destacado.
            cerrar |= iconos::boton_principal(ui, p, "Cancelar", true).clicked();
            descargar = iconos::boton_texto(ui, if programa { "Descargar de todos modos" } else { "Descargar" })
                .clicked();
        });
    });
    if descargar {
        c.acciones.push(Accion::DescargaConfirmada(oferta));
    } else if !cerrar {
        c.estado.confirmar_descarga = Some(oferta);
    }
}

fn borrar_datos(ctx: &egui::Context, c: &mut Contexto, p: &Paleta) {
    let Some((mut historial, mut cookies, mut cache)) = c.estado.borrar_datos else {
        return;
    };
    let mut borrar = false;
    let mut cerrar = ctx.input(|i| i.key_pressed(Key::Escape));
    modal(ctx, "borrar-datos", 380.0, |ui| {
        titulo(ui, "Borrar datos de navegación");
        for (texto, valor) in [
            ("Historial y pestañas cerradas", &mut historial),
            ("Cookies y datos de los sitios", &mut cookies),
            ("Archivos en caché", &mut cache),
        ] {
            iconos::fila_interruptor(ui, p, texto, valor);
        }
        let aviso = if cookies {
            "Se cerrarán tus sesiones. Esto no se puede deshacer."
        } else {
            "Esto no se puede deshacer."
        };
        ui.label(RichText::new(aviso).small().color(p.tenue));
        botones(ui, |ui| {
            let hay = historial || cookies || cache;
            borrar = iconos::boton_principal(ui, p, "Borrar", hay).clicked();
            cerrar |= iconos::boton_texto(ui, "Cancelar").clicked();
        });
    });
    if borrar {
        c.acciones.push(Accion::BorrarDatos {
            historial,
            cookies,
            cache,
        });
    }
    c.estado.borrar_datos = (!borrar && !cerrar).then_some((historial, cookies, cache));
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Dibuja un fotograma con un clic en `clic` y dice si el menú debe cerrarse.
    fn fotograma(ctx: &egui::Context, clic: Option<Pos2>) -> bool {
        let mut entrada = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        if let Some(pos) = clic {
            entrada.events.push(egui::Event::PointerMoved(pos));
            for pressed in [true, false] {
                entrada.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
        }
        let mut cerrar = false;
        let _ = ctx.run_ui(entrada, |ui| {
            // Basta con que una pasada pida cerrar, igual que en el navegador.
            cerrar |= flotante(ui.ctx(), "prueba", Pos2::new(100.0, 100.0), |ui| {
                ui.label("opción");
            });
        });
        cerrar
    }

    #[test]
    fn el_clic_que_abre_un_menu_no_lo_cierra() {
        let ctx = egui::Context::default();
        let fuera = Pos2::new(600.0, 500.0);
        assert!(!fotograma(&ctx, Some(fuera)));
        assert!(!fotograma(&ctx, None));
        assert!(!fotograma(&ctx, Some(Pos2::new(110.0, 110.0))));
        assert!(fotograma(&ctx, Some(fuera)));
    }
}
