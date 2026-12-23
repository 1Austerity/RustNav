//! RustNav: un navegador web ligero escrito en Rust sobre el motor Servo.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod accion;
mod almacen;
mod bloqueador;
mod buscar;
mod delegado;
mod descargas;
mod direccion;
mod hueco;
mod impresora;
mod logo;
mod pestana;
mod ritmo;
mod seguridad;
mod teclado;
mod ui;
mod ventana;
mod sonido;
mod video;

use std::cell::Cell;
use std::error::Error;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use servo::{
    EventLoopWaker, GamepadEvent, GamepadIndex, GamepadInputBounds,
    GamepadSupportedHapticEffects, GamepadUpdateType, Opts, PrefValue, Preferences, ServoBuilder, UserContentManager, UserScript,
};
use url::Url;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use crate::accion::Accion;
use crate::almacen::{Almacen, NOMBRE_APP, Sesion};
use crate::bloqueador::Bloqueador;
use crate::delegado::DelegadoMotor;
use crate::ventana::{Evento, Nucleo, Peticion, Ventana};

/// Cada cuánto se guardan los datos y se revisan las pestañas inactivas.
const MANTENIMIENTO: Duration = Duration::from_secs(if cfg!(feature = "pruebas") { 1 } else { 5 });

/// Páginas anteriores y siguientes que cada pestaña mantiene vivas. Las demás se
/// recargan al volver a ellas; con las 20 de Servo, navegar un rato llenaba la memoria.
const PAGINAS_EN_MEMORIA: i64 = 3;

/// Funciones web que Servo trae desactivadas y que muchos sitios necesitan.
const FUNCIONES_WEB: &[&str] = &[
    "dom_adoptedstylesheet_enabled",
    "dom_async_clipboard_enabled",
    "dom_canvas_capture_enabled",
    "dom_composition_event_enabled",
    "dom_entries_api_enabled",
    "dom_exec_command_enabled",
    "dom_fontface_enabled",
    "dom_indexeddb_enabled",
    "dom_intersection_observer_enabled",
    "dom_notification_enabled",
    "dom_offscreen_canvas_enabled",
    "dom_permissions_enabled",
    "dom_sanitizer_enabled",
    "dom_storage_manager_api_enabled",
    "dom_visual_viewport_enabled",
    "dom_wakelock_enabled",
    "dom_web_animations_enabled",
    "dom_webgl2_enabled",
    "dom_webgpu_enabled",
    "layout_css_aspect_ratio_enabled",
    "layout_css_backdrop_filter_enabled",
    "layout_css_columns_enabled",
    "layout_css_container_queries_enabled",
    "layout_css_ellipse_corners_enabled",
    "layout_css_font_variations_enabled",
    "layout_css_webkit_text_fill_color_enabled",
    "layout_css_writing_mode_enabled",
];

#[derive(Clone)]
struct Despertador(EventLoopProxy<Evento>);

impl EventLoopWaker for Despertador {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        // Solo falla al cerrar, cuando ya no hay bucle de eventos.
        let _ = self.0.send_event(Evento::Despertar);
    }
}

pub fn icono_ventana() -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(logo::pixeles(64), 64, 64).ok()
}

struct App {
    proxy: EventLoopProxy<Evento>,
    privado: bool,
    direcciones: Vec<Url>,
    // El orden importa: las ventanas se destruyen antes que el motor.
    ventanas: Vec<Ventana>,
    nucleo: Option<Nucleo>,
    repintar_en: Option<Instant>,
    mantenimiento_en: Instant,
}

impl App {
    fn crear_nucleo(&self) -> Nucleo {
        let almacen = Almacen::abrir(Almacen::carpeta_predeterminada(), self.privado);

        let mut opciones = Opts::default();
        // De fábrica, el motor termina el proceso entero en cuanto falla una página: está pensado
        // para sus propias pruebas. Aquí solo se pierde esa página (ver `Aviso::Fallo`).
        opciones.hard_fail = false;
        #[cfg(feature = "procesos")]
        {
            opciones.multiprocess = std::env::var_os("RUSTNAV_PROCESOS").is_some();
        }
        if self.privado {
            opciones.temporary_storage = true;
        } else {
            opciones.config_dir = Some(almacen.carpeta.join("perfil"));
        }

        let mut preferencias = Preferences::default();
        // El motor se presenta como «x86_64 … Servo/0.9.0 Firefox/153.0», un formato que no usa
        // nadie: algunas webs no lo entienden y niegan la entrada (Canva). Este es el habitual.
        // Tampoco lleva el nombre propio al final: con él, WhatsApp pide «actualizar Firefox».
        preferencias.user_agent =
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:153.0) Gecko/20100101 Firefox/153.0"
                .into();
        for nombre in FUNCIONES_WEB {
            preferencias.set_value(nombre, PrefValue::Bool(true));
        }
        preferencias_de_estilos();
        preferencias.fonts_monospace = "Consolas".into();
        preferencias.session_history_max_length = PAGINAS_EN_MEMORIA;
        preferencias.network_enforce_tls_enabled = almacen.ajustes.solo_https;
        if almacen.ajustes.seguridad_reforzada {
            preferencias.js_disable_jit = true;
            preferencias.js_wasm_enabled = false;
            preferencias.dom_webgl2_enabled = false;
            preferencias.dom_webgpu_enabled = false;
            preferencias.dom_offscreen_canvas_enabled = false;
        }
        // Para provocar el fallo de una página (ver tests/fallos.rs).
        #[cfg(feature = "pruebas")]
        if std::env::var_os("RUSTNAV_FALLOS").is_some() {
            preferencias.dom_servo_helpers_enabled = true;
        }
        let herramientas = almacen.ajustes.herramientas_desarrollo
            && !almacen.ajustes.seguridad_reforzada;
        if herramientas {
            preferencias.devtools_server_enabled = true;
            preferencias.devtools_server_listen_address = "127.0.0.1:7000".into();
        }

        video::preparar();
        let servo = ServoBuilder::default()
            .opts(opciones)
            .preferences(preferencias)
            .event_loop_waker(Box::new(Despertador(self.proxy.clone())))
            .build();
        servo.setup_logging();
        servo.set_delegate(Rc::new(DelegadoMotor {
            permitir_herramientas: Cell::new(herramientas),
        }));

        let contenidos = Rc::new(UserContentManager::new(&servo));
        contenidos.add_script(Rc::new(UserScript::new(
            include_str!("compat.js").into(),
            None,
        )));
        // Para diagnosticar una página desde su primera línea.
        #[cfg(feature = "pruebas")]
        if let Some(codigo) = std::env::var_os("RUSTNAV_INICIO")
            .and_then(|ruta| std::fs::read_to_string(ruta).ok())
        {
            contenidos.add_script(Rc::new(UserScript::new(codigo, None)));
        }

        let filtros = almacen.carpeta.join("filtros");
        // Las pruebas ponen sus propias reglas y no dependen de la red.
        #[cfg(feature = "pruebas")]
        let filtros = std::env::var_os("RUSTNAV_FILTROS").map_or(filtros, Into::into);
        let bajar = !self.privado && !cfg!(feature = "pruebas");
        let proxy = Mutex::new(self.proxy.clone());
        let avisar = move || {
            if let Ok(proxy) = proxy.lock() {
                let _ = proxy.send_event(Evento::Repintar(Duration::ZERO));
            }
        };
        let bloqueador = Rc::new(Bloqueador::nuevo(filtros, bajar, Arc::new(avisar)));

        let nucleo = Nucleo {
            servo,
            contenidos,
            bloqueador,
            solo_https: almacen.ajustes.solo_https,
            almacen,
            descargas: Vec::new(),
            proxy: self.proxy.clone(),
            siguiente_id: 0,
        };
        nucleo.revisar_filtros(false);
        nucleo
    }

    fn abrir_ventana(&mut self, bucle: &ActiveEventLoop, primera: bool) -> Result<(), Box<dyn Error>> {
        let nucleo = self.nucleo.as_mut().ok_or("el motor no está listo")?;
        let mut ventana = Ventana::nueva(bucle, nucleo)?;

        // Como si se pidiera en Ajustes, antes de que ninguna página pueda mirar qué queda.
        #[cfg(feature = "pruebas")]
        if std::env::var_os("RUSTNAV_BORRA").is_some() {
            let accion = Accion::BorrarDatos { historial: false, cookies: true, cache: false };
            ventana.ejecutar(nucleo, accion);
        }

        if primera && nucleo.almacen.ajustes.restaurar_sesion && !nucleo.almacen.privado {
            let guardadas = nucleo.almacen.sesion.pestanas.clone();
            for guardada in guardadas {
                ventana.agregar_dormida(nucleo, guardada);
            }
        }
        let activa = nucleo.almacen.sesion.activa;
        if !ventana.pestanas.is_empty() {
            ventana.seleccionar(nucleo, activa.min(ventana.pestanas.len() - 1));
        }

        let direcciones = if primera {
            std::mem::take(&mut self.direcciones)
        } else {
            Vec::new()
        };
        for url in direcciones {
            ventana.abrir_en_nueva(nucleo, url);
        }
        if ventana.pestanas.is_empty() {
            let i = ventana.agregar_pestana(nucleo);
            ventana.seleccionar(nucleo, i);
            ventana.ejecutar(nucleo, Accion::Inicio);
        }

        ventana.mostrar(nucleo);
        self.ventanas.push(ventana);
        Ok(())
    }

    fn guardar_sesion(&mut self) {
        let Some(nucleo) = &mut self.nucleo else {
            return;
        };
        if self.ventanas.is_empty() {
            return;
        }
        let sesion = Sesion {
            activa: self.ventanas[0].activa,
            pestanas: self
                .ventanas
                .iter()
                .flat_map(Ventana::pestanas_guardadas)
                .filter(|p| !p.url.is_empty())
                .collect(),
        };
        nucleo.almacen.guardar_sesion(sesion);
    }

    fn atender(&mut self, bucle: &ActiveEventLoop, indice: usize, peticion: Peticion) {
        match peticion {
            Peticion::NuevaVentana => {
                if let Err(error) = self.abrir_ventana(bucle, false) {
                    log::error!("No se pudo abrir la ventana: {error}");
                }
            },
            Peticion::Cerrar => self.cerrar_ventana(bucle, indice),
            Peticion::Salir => self.salir(bucle),
        }
    }

    fn cerrar_ventana(&mut self, bucle: &ActiveEventLoop, indice: usize) {
        if indice >= self.ventanas.len() {
            return;
        }
        if self.ventanas.len() == 1 {
            self.salir(bucle);
        } else {
            self.ventanas.remove(indice);
        }
    }

    fn salir(&mut self, bucle: &ActiveEventLoop) {
        self.guardar_sesion();
        if let Some(nucleo) = &mut self.nucleo {
            nucleo.anotar_descargas();
            if nucleo.almacen.ajustes.borrar_cookies_al_salir {
                nucleo.servo.site_data_manager().clear_cookies(None);
            }
            nucleo.almacen.guardar();
        }
        self.ventanas.clear();
        bucle.exit();
    }

    /// Deja que el motor trabaje y aplica lo que haya notificado.
    fn procesar_motor(&mut self, bucle: &ActiveEventLoop) {
        let Some(nucleo) = &mut self.nucleo else {
            return;
        };
        nucleo.servo.spin_event_loop();
        nucleo.anotar_descargas();
        let mut peticiones = Vec::new();
        for (i, ventana) in self.ventanas.iter_mut().enumerate() {
            if let Some(peticion) = ventana.procesar(nucleo) {
                peticiones.push((i, peticion));
            }
        }
        // De atrás adelante para que cerrar una ventana no mueva las demás.
        for (i, peticion) in peticiones.into_iter().rev() {
            self.atender(bucle, i, peticion);
        }
    }

    fn repintar_todo(&self) {
        for ventana in &self.ventanas {
            ventana.ventana.request_redraw();
        }
    }
}

impl ApplicationHandler<Evento> for App {
    fn resumed(&mut self, bucle: &ActiveEventLoop) {
        if self.nucleo.is_some() {
            return;
        }
        self.nucleo = Some(self.crear_nucleo());
        if let Err(error) = self.abrir_ventana(bucle, true) {
            log::error!("No se pudo iniciar: {error}");
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title(NOMBRE_APP)
                .set_description(format!("No se pudo iniciar el navegador:\n{error}"))
                .show();
            bucle.exit();
        }
    }

    fn new_events(&mut self, bucle: &ActiveEventLoop, causa: StartCause) {
        if !matches!(causa, StartCause::ResumeTimeReached { .. }) {
            return;
        }
        let ahora = Instant::now();
        if self.repintar_en.is_some_and(|t| t <= ahora) {
            self.repintar_en = None;
            self.repintar_todo();
        }
        if self.mantenimiento_en <= ahora {
            self.mantenimiento_en = ahora + MANTENIMIENTO;
            self.guardar_sesion();
            if let Some(nucleo) = &mut self.nucleo {
                for ventana in &mut self.ventanas {
                    ventana.suspender_inactivas(nucleo);
                    ventana.ajustar_ritmo();
                    #[cfg(feature = "pruebas")]
                    ventana.consultar();
                }
                nucleo.almacen.guardar();
                nucleo.revisar_filtros(false);
            }
            self.procesar_motor(bucle);
        }
    }

    fn user_event(&mut self, bucle: &ActiveEventLoop, evento: Evento) {
        match evento {
            Evento::Despertar => {
                self.procesar_motor(bucle);
                let descargando = self.nucleo.as_ref().is_some_and(|n| {
                    n.descargas
                        .iter()
                        .any(|d| d.estado() == descargas::Estado::EnCurso)
                });
                if descargando {
                    self.repintar_todo();
                }
            },
            Evento::Mando(suceso) => {
                for ventana in &mut self.ventanas {
                    ventana.mando(&suceso);
                }
                self.procesar_motor(bucle);
            },
            Evento::Repintar(espera) => {
                if espera < Duration::from_secs(3600) {
                    let cuando = Instant::now() + espera;
                    self.repintar_en = Some(self.repintar_en.map_or(cuando, |t| t.min(cuando)));
                }
            },
        }
    }

    fn window_event(&mut self, bucle: &ActiveEventLoop, id: WindowId, evento: WindowEvent) {
        let Some(i) = self.ventanas.iter().position(|v| v.ventana.id() == id) else {
            return;
        };
        if matches!(evento, WindowEvent::CloseRequested) {
            self.cerrar_ventana(bucle, i);
            return;
        }
        let Some(nucleo) = &mut self.nucleo else {
            return;
        };
        nucleo.servo.spin_event_loop();

        let ventana = &mut self.ventanas[i];
        let acciones = if matches!(evento, WindowEvent::RedrawRequested) {
            let acciones = ventana.redibujar(nucleo);
            if ventana.egui_pide_repintado() {
                ventana.ventana.request_redraw();
            }
            acciones
        } else {
            ventana.evento(&evento).into_iter().collect()
        };

        let hubo_acciones = !acciones.is_empty();
        let mut peticion = None;
        for accion in acciones {
            if let Some(p) = ventana.ejecutar(nucleo, accion) {
                peticion = Some(p);
                break;
            }
        }
        if hubo_acciones {
            ventana.ventana.request_redraw();
        }
        if let Some(peticion) = peticion {
            self.atender(bucle, i, peticion);
        }
        self.procesar_motor(bucle);
    }

    fn device_event(&mut self, bucle: &ActiveEventLoop, _: DeviceId, evento: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = evento
            && puntero::activa()
        {
            for ventana in &mut self.ventanas {
                ventana.mover_capturado(delta);
            }
            self.procesar_motor(bucle);
        }
    }

    fn about_to_wait(&mut self, bucle: &ActiveEventLoop) {
        for ventana in &mut self.ventanas {
            ventana.revisar_captura();
        }
        let cuando = self
            .repintar_en
            .map_or(self.mantenimiento_en, |t| t.min(self.mantenimiento_en));
        bucle.set_control_flow(ControlFlow::WaitUntil(cuando));
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.ventanas.clear();
        // Al destruirse, el motor guarda cookies y demás datos del perfil.
        self.nucleo = None;
    }
}

/// Lleva al bucle de la ventana lo que se hace con los mandos de juego.
fn vigilar_mandos(proxy: EventLoopProxy<Evento>) {
    use medios::mandos::Cambio;
    medios::mandos::vigilar(move |mando, cambio| {
        let mando = GamepadIndex(mando);
        let suceso = match cambio {
            Cambio::Conectado => GamepadEvent::Connected(
                mando,
                // El nombre por el que los juegos reconocen la disposición de los botones.
                "Xbox 360 Controller (XInput STANDARD GAMEPAD)".into(),
                GamepadInputBounds {
                    axis_bounds: (-1.0, 1.0),
                    button_bounds: (0.0, 1.0),
                },
                GamepadSupportedHapticEffects {
                    supports_dual_rumble: true,
                    supports_trigger_rumble: false,
                },
            ),
            Cambio::Desconectado => GamepadEvent::Disconnected(mando),
            Cambio::Eje(eje, valor) => {
                GamepadEvent::Updated(mando, GamepadUpdateType::Axis(eje, valor))
            },
            Cambio::Boton(boton, valor) => {
                GamepadEvent::Updated(mando, GamepadUpdateType::Button(boton, valor))
            },
        };
        proxy.send_event(Evento::Mando(suceso)).is_ok()
    });
}

/// Funciones de CSS que Stylo trae desactivadas. Son del proceso, no de la página.
fn preferencias_de_estilos() {
    // Colores de los degradados SVG escritos en la hoja de estilos.
    stylo_static_prefs::set_pref!("layout.css.svg-properties.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.transform-box.enabled", true);
    // Iconos y degradados con máscara, y texto relleno con el fondo.
    stylo_static_prefs::set_pref!("layout.css.masking.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.background-clip.text.enabled", true);
    // Contención, escala, desplazamiento suave y otras que las páginas usan a diario.
    stylo_static_prefs::set_pref!("layout.css.contain.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.zoom.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.scroll-behavior.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.overscroll-behavior.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.scrollbar-styling.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.font-synthesis.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.forced-color-adjust.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.at-scope.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.style-queries.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.tree-counting-functions.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.text-wrap-style.balance.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.text-wrap-style.pretty.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.text-underline-position.enabled", true);
    // Transiciones de lo que acaba de aparecer: menús, avisos y diálogos.
    stylo_static_prefs::set_pref!("layout.css.starting-style-at-rules.enabled", true);
    // El aspecto propio de los controles, y que las páginas puedan quitarlo.
    stylo_static_prefs::set_pref!("layout.css.appearance.enabled", true);
    // Contadores y numeración de listas.
    stylo_static_prefs::set_pref!("layout.css.counters.enabled", true);
    // `:has()` y `:nth-child(… of …)`.
    stylo_static_prefs::set_pref!("layout.css.has-selector.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.nth-child-of.enabled", true);
    // Textos recortados con puntos suspensivos y palabras largas que se parten.
    stylo_static_prefs::set_pref!("layout.css.text-overflow.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.line-clamp.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.display-webkit-box.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.word-break.break-word.enabled", true);
}

/// Prototipo del estudio de aislamiento: el proceso de una página, que recibe por `vale` el canal con
/// el navegador (ver CLAUDE.md, apartado 14).
#[cfg(feature = "procesos")]
fn proceso_de_pagina() -> bool {
    let mut argumentos = std::env::args().skip_while(|a| a != "--content-process");
    let Some(vale) = argumentos.nth(1) else {
        return false;
    };
    preferencias_de_estilos();
    video::preparar();
    // Un momento después, porque sin permisos no puede ni conectarse.
    if let Some(nivel) = std::env::var_os("RUSTNAV_NIVEL") {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            seguridad::bajar_integridad(nivel == "minimo");
        });
    }
    servo::run_content_process(vale);
    true
}

fn main() -> Result<(), Box<dyn Error>> {
    seguridad::endurecer_proceso();
    #[cfg(feature = "procesos")]
    if proceso_de_pagina() {
        return Ok(());
    }

    let mut privado = false;
    let mut direcciones = Vec::new();
    for argumento in std::env::args().skip(1) {
        if argumento == "--privado" {
            privado = true;
        } else if let Some(url) =
            direccion::interpretar(&argumento, almacen::Buscador::DuckDuckGo)
        {
            direcciones.push(url);
        }
    }

    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .map_err(|_| "no se pudo preparar el cifrado TLS")?;

    let bucle = EventLoop::<Evento>::with_user_event().build()?;
    vigilar_mandos(bucle.create_proxy());
    let mut app = App {
        proxy: bucle.create_proxy(),
        privado,
        direcciones,
        ventanas: Vec::new(),
        nucleo: None,
        repintar_en: None,
        mantenimiento_en: Instant::now() + MANTENIMIENTO,
    };
    bucle.run_app(&mut app)?;
    // Lo que falte por llegar a la impresora se perdería con el proceso.
    impresora::esperar();
    Ok(())
}
