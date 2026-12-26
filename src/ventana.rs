//! Una ventana del navegador: pestañas, entrada del usuario y dibujo.

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use euclid::Scale;
use servo::{
    CompositionEvent, CompositionState, CookieSource, DevicePoint, Download, EmbedderControl, ImeEvent,
    GamepadEvent, InputEvent, JSValue, LoadStatus, LockedMovement, MouseButton as BotonServo, MouseButtonAction, PrefValue,
    MouseButtonEvent, MouseLeftViewportEvent, MouseMoveEvent, OffscreenRenderingContext,
    RenderingContext, Servo, StorageType, Theme, TouchEvent, TouchEventType, TouchId,
    TouchPointerType, UserContentManager, WebViewBuilder, WebViewId, WheelDelta, WheelEvent, WheelMode, WindowRenderingContext,
};
use url::Url;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{CursorGrabMode, Fullscreen, ResizeDirection, Window};

use self::imprimir::Impresion;
use crate::accion::Accion;
use crate::almacen::{
    Almacen, DescargaGuardada, NOMBRE_APP, PestanaGuardada, TITULOS_DE_ERROR, Tema,
};
use crate::bloqueador::Bloqueador;
use crate::delegado::{Aviso, Delegado};
use crate::descargas::{self, Descarga, Estado, Oferta};
use crate::hueco::Hueco;
use crate::pestana::{Contenido, Pendiente, Pestana};
use crate::ritmo::{self, Ritmo};
use crate::ui::sitios::IconoSitio;
use crate::ui::{self, EstadoUi};
use crate::{buscar, direccion, teclado};

mod imprimir;

const MAX_CERRADAS: usize = 25;
/// Ancho del borde que sirve para cambiar el tamaño de la ventana, en puntos.
const BORDE: f64 = 5.0;
/// Una página que empieza otra descarga antes de este tiempo necesita permiso.
const ENTRE_DESCARGAS: Duration = Duration::from_secs(3);

/// Anota lo copiado en un archivo, para no tocar el portapapeles de quien hace las pruebas.
#[cfg(feature = "pruebas")]
struct PortapapelesDePrueba(PathBuf);

#[cfg(feature = "pruebas")]
impl servo::ClipboardDelegate for PortapapelesDePrueba {
    fn get_text(&self, _: servo::WebView, peticion: servo::StringRequest) {
        peticion.success("secreto".into());
    }

    fn set_text(&self, _: servo::WebView, texto: String) {
        use std::io::Write;
        let archivo = std::fs::File::options().create(true).append(true).open(&self.0);
        let _ = archivo.and_then(|mut archivo| writeln!(archivo, "{texto}"));
    }
}

pub enum Evento {
    Despertar,
    Repintar(Duration),
    Mando(GamepadEvent),
}

/// Lo que comparten todas las ventanas.
pub struct Nucleo {
    pub servo: Servo,
    pub almacen: Almacen,
    pub descargas: Vec<Arc<Descarga>>,
    pub proxy: EventLoopProxy<Evento>,
    pub siguiente_id: u64,
    /// Valor de «solo HTTPS» que el motor tiene aplicado.
    pub solo_https: bool,
    /// Lo que se ejecuta en cada página antes que sus propios scripts (`compat.js`).
    pub contenidos: Rc<UserContentManager>,
    pub bloqueador: Rc<Bloqueador>,
}

impl Nucleo {
    /// Con el bloqueo apagado no se baja nada.
    pub fn revisar_filtros(&self, ahora_mismo: bool) {
        let ajustes = &self.almacen.ajustes;
        if ajustes.bloquear_rastreadores {
            self.bloqueador.poner_al_dia(&ajustes.listas_apagadas, ahora_mismo);
        }
    }

    fn nuevo_id(&mut self) -> u64 {
        self.siguiente_id += 1;
        self.siguiente_id
    }

    pub fn descargar(&mut self, oferta: Oferta) {
        let proxy = self.proxy.clone();
        let avisar = move || {
            let _ = proxy.send_event(Evento::Despertar);
        };
        let url = match oferta {
            Oferta::Pagina { descarga, nombre } => {
                self.descargas.push(descargas::recibir(descarga, &nombre, avisar));
                return;
            },
            Oferta::Direccion(url) => url,
        };
        let cookies = self
            .servo
            .site_data_manager()
            .cookies_for_url(url.clone(), CookieSource::HTTP)
            .iter()
            .map(|c| format!("{}={}", c.name(), c.value()))
            .collect::<Vec<_>>()
            .join("; ");
        self.descargas.push(descargas::iniciar(url, cookies, avisar));
    }

    /// Anota en el registro las descargas terminadas.
    pub fn anotar_descargas(&mut self) {
        for d in &self.descargas {
            if d.estado() == Estado::Completada
                && !d.anotada.swap(true, Ordering::Relaxed)
                && !self.almacen.privado
            {
                self.almacen.descargas.push(DescargaGuardada {
                    url: d.url.clone(),
                    ruta: d.ruta.lock().unwrap().clone(),
                    bytes: d.recibidos.load(Ordering::Relaxed),
                    fecha: chrono::Utc::now().timestamp(),
                });
                self.almacen.marcar_descargas();
            }
        }
    }
}

/// Acciones que afectan a la aplicación entera.
pub enum Peticion {
    NuevaVentana,
    Cerrar,
    Salir,
}

/// Resultados asíncronos del motor.
enum Respuesta {
    Mensaje(String),
    Codigo(String),
    Buscar(String),
    Hoja(Result<image::RgbaImage, String>),
}

pub struct Ventana {
    pub ventana: Rc<Window>,
    lienzo_ventana: Rc<WindowRenderingContext>,
    /// Solo desde que una página enseña vídeo protegido. `Some(None)` si no se puede.
    hueco: Option<Option<Hueco>>,
    ritmo: Rc<Ritmo>,
    /// Última vez que se usó el ratón o el teclado aquí.
    ultimo_uso: Instant,
    /// Última descarga que empezó sin preguntar, y la página que la pidió.
    ultima_descarga: Option<(WebViewId, Instant)>,
    impresion: Option<Impresion>,
    con_foco: bool,
    /// La página tiene el ratón para ella sola.
    captura: bool,
    minimizada: bool,
    delegado: Rc<Delegado>,
    /// egui quiere otro fotograma justo después de este.
    repintar_ya: Arc<AtomicBool>,
    egui: egui_glow::EguiGlow,
    pub pestanas: Vec<Pestana>,
    pub activa: usize,
    cerradas: Vec<PestanaGuardada>,
    estado: EstadoUi,
    respuestas: Rc<RefCell<Vec<Respuesta>>>,
    vista_visible: Option<servo::WebViewId>,
    puntero: PhysicalPosition<f64>,
    mods: ModifiersState,
    teclado_en_web: bool,
    puntero_en_web: bool,
    boton_en_web: bool,
    componiendo: bool,
    completa: bool,
    completa_web: bool,
    tema_oscuro: bool,
    tema_ventana: Option<winit::window::Theme>,
}

impl Ventana {
    pub fn nueva(
        bucle: &ActiveEventLoop,
        nucleo: &mut Nucleo,
    ) -> Result<Self, Box<dyn Error>> {
        let privado = nucleo.almacen.privado;
        let titulo = if privado {
            format!("{NOMBRE_APP} (privado)")
        } else {
            NOMBRE_APP.to_owned()
        };
        let atributos = Window::default_attributes()
            .with_title(titulo)
            .with_window_icon(crate::icono_ventana())
            .with_inner_size(LogicalSize::new(1280.0, 820.0))
            .with_min_inner_size(LogicalSize::new(560.0, 400.0))
            // La barra de título la dibuja la interfaz, junto con las pestañas.
            .with_decorations(false)
            .with_visible(false);
        #[cfg(windows)]
        let atributos = {
            use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
            atributos
                .with_undecorated_shadow(true)
                .with_corner_preference(CornerPreference::Round)
        };
        let ventana = Rc::new(bucle.create_window(atributos)?);
        let tamano = ventana.inner_size();
        let ritmo = Rc::new(Ritmo::nuevo()?);
        let lienzo_ventana = Rc::new(
            WindowRenderingContext::new_with_refresh_driver(
                bucle.display_handle()?,
                ventana.window_handle()?,
                PhysicalSize::new(tamano.width.max(1), tamano.height.max(1)),
                ritmo.clone(),
            )
            .map_err(|e| format!("No se pudo iniciar OpenGL: {e:?}"))?,
        );
        lienzo_ventana
            .make_current()
            .map_err(|e| format!("No se pudo activar OpenGL: {e:?}"))?;

        let lienzo: Rc<OffscreenRenderingContext> = Rc::new(
            lienzo_ventana
                .offscreen_context(PhysicalSize::new(tamano.width.max(1), tamano.height.max(1))),
        );
        let egui = egui_glow::EguiGlow::new(bucle, lienzo_ventana.glow_gl_api(), None, None, true);
        ui::tema::cargar_fuentes(&egui.egui_ctx);

        // egui avisa de cuándo quiere volver a pintar. Lo inmediato (una animación) va detrás del
        // redibujado en curso; lo demás (el reloj, el cursor de texto) espera a su hora.
        let proxy = nucleo.proxy.clone();
        let repintar_ya = Arc::new(AtomicBool::new(false));
        let pedido = repintar_ya.clone();
        egui.egui_ctx.set_request_repaint_callback(move |info| {
            if info.delay.is_zero() {
                pedido.store(true, Ordering::Relaxed);
            } else {
                let _ = proxy.send_event(Evento::Repintar(info.delay));
            }
        });

        let delegado = Rc::new(Delegado {
            avisos: RefCell::default(),
            ventana: ventana.clone(),
            lienzo,
            contenidos: nucleo.contenidos.clone(),
            bloquear: Cell::new(nucleo.almacen.ajustes.bloquear_rastreadores),
            bloqueador: nucleo.bloqueador.clone(),
            bloquear_emergentes: Cell::new(nucleo.almacen.ajustes.bloquear_emergentes),
            sin_escudo: RefCell::new(nucleo.almacen.ajustes.sitios_sin_escudo.clone()),
            gesto: Cell::new(None),
            captura: RefCell::default(),
            reproduciendo: std::cell::RefCell::default(),
        });

        Ok(Self {
            ventana,
            repintar_ya,
            lienzo_ventana,
            hueco: None,
            ritmo,
            ultimo_uso: Instant::now(),
            ultima_descarga: None,
            impresion: None,
            con_foco: true,
            captura: false,
            minimizada: false,
            delegado,
            egui,
            pestanas: Vec::new(),
            activa: 0,
            cerradas: Vec::new(),
            estado: EstadoUi::default(),
            respuestas: Rc::default(),
            vista_visible: None,
            puntero: PhysicalPosition::default(),
            mods: ModifiersState::empty(),
            teclado_en_web: false,
            puntero_en_web: false,
            boton_en_web: false,
            componiendo: false,
            completa: false,
            completa_web: false,
            tema_oscuro: false,
            tema_ventana: None,
        })
    }

    pub fn mostrar(&mut self, nucleo: &mut Nucleo) {
        self.redibujar(nucleo);
        self.ventana.set_visible(true);
        self.ventana.request_redraw();
    }

    fn pestana(&self) -> &Pestana {
        &self.pestanas[self.activa]
    }

    fn indice(&self, id: u64) -> Option<usize> {
        self.pestanas.iter().position(|p| p.id == id)
    }

    fn indice_vista(&self, vista: servo::WebViewId) -> Option<usize> {
        self.pestanas
            .iter()
            .position(|p| p.vista.as_ref().is_some_and(|v| v.id() == vista))
    }

    // ----- Pestañas -----

    pub fn agregar_pestana(&mut self, nucleo: &mut Nucleo) -> usize {
        let pestana = Pestana::nueva(nucleo.nuevo_id(), nucleo.almacen.ajustes.zoom_predeterminado);
        let posicion = self.pestanas.len();
        self.pestanas.push(pestana);
        posicion
    }

    /// Pestaña restaurada: la página no se carga hasta que se visita.
    pub fn agregar_dormida(&mut self, nucleo: &mut Nucleo, guardada: PestanaGuardada) {
        let i = self.agregar_pestana(nucleo);
        if !guardada.url.is_empty() {
            let pestana = &mut self.pestanas[i];
            pestana.contenido = Contenido::Web;
            pestana.url = guardada.url;
            pestana.titulo = guardada.titulo;
            pestana.fijada = guardada.fijada;
        }
    }

    /// Cuántas pestañas fijadas hay; ocupan siempre las primeras posiciones.
    fn fijadas(&self) -> usize {
        self.pestanas.iter().filter(|p| p.fijada).count()
    }

    /// Coloca una pestaña sin mezclar las fijadas con las demás.
    fn mover(&mut self, id: u64, destino: usize) {
        let Some(origen) = self.indice(id) else {
            return;
        };
        let activa = self.pestana().id;
        let pestana = self.pestanas.remove(origen);
        let fijadas = self.fijadas();
        let destino = if pestana.fijada {
            destino.min(fijadas)
        } else {
            destino.clamp(fijadas, self.pestanas.len())
        };
        self.pestanas.insert(destino, pestana);
        self.activa = self.indice(activa).unwrap_or(0);
    }

    fn crear_vista(&mut self, nucleo: &mut Nucleo, i: usize) {
        let Ok(url) = Url::parse(&self.pestanas[i].url) else {
            return;
        };
        let _ = self.lienzo_ventana.make_current();
        let constructor = WebViewBuilder::new(
            &nucleo.servo,
            self.delegado.lienzo.clone() as Rc<dyn RenderingContext>,
        )
        .url(url)
        .hidpi_scale_factor(Scale::new(self.ventana.scale_factor() as f32))
        .delegate(self.delegado.clone())
        .gamepad_delegate(self.delegado.clone())
        .user_content_manager(nucleo.contenidos.clone());
        #[cfg(feature = "pruebas")]
        let constructor = match std::env::var_os("RUSTNAV_PORTAPAPELES") {
            Some(ruta) => constructor.clipboard_delegate(Rc::new(PortapapelesDePrueba(ruta.into()))),
            None => constructor,
        };
        let vista = constructor.build();
        vista.set_page_zoom(self.pestanas[i].zoom);
        // Siempre claro: con el tema oscuro, el motor aclara el texto pero deja el
        // fondo blanco, y muchas páginas quedan ilegibles.
        vista.notify_theme_change(Theme::Light);
        vista.hide();
        vista.set_focused(false);
        let pestana = &mut self.pestanas[i];
        pestana.vista = Some(vista);
        pestana.cargando = true;
    }

    pub fn seleccionar(&mut self, nucleo: &mut Nucleo, i: usize) {
        if i >= self.pestanas.len() {
            return;
        }
        if let Some(actual) = self.pestanas.get_mut(self.activa) {
            actual.ultima_vez = Instant::now();
        }
        self.activa = i;
        self.estado.al_cambiar_pestana();
        let pestana = &self.pestanas[i];
        if pestana.contenido == Contenido::Web && pestana.vista.is_none() {
            self.crear_vista(nucleo, i);
        }
        self.teclado_en_web = self.pestanas[i].contenido == Contenido::Web;
        if self.pestanas[i].contenido == Contenido::Inicio {
            // Es una página para escribir a dónde ir: se puede empezar sin pulsar nada.
            self.estado.enfocar_direccion();
        }
    }

    fn cerrar_pestana(&mut self, nucleo: &mut Nucleo, id: u64) -> Option<Peticion> {
        let i = self.indice(id)?;
        let _ = self.lienzo_ventana.make_current();
        let pestana = self.pestanas.remove(i);
        if !pestana.url.is_empty() {
            self.cerradas.push(PestanaGuardada {
                titulo: pestana.titulo.clone(),
                url: pestana.url.clone(),
                fijada: false,
            });
            if self.cerradas.len() > MAX_CERRADAS {
                self.cerradas.remove(0);
            }
        }
        if self.pestanas.is_empty() {
            return Some(Peticion::Cerrar);
        }
        if i < self.activa {
            self.activa -= 1;
        } else if i == self.activa {
            let nueva = i.min(self.pestanas.len() - 1);
            self.activa = nueva;
            self.seleccionar(nucleo, nueva);
        }
        None
    }

    pub fn navegar(&mut self, nucleo: &mut Nucleo, url: Url) {
        let i = self.activa;
        let pestana = &mut self.pestanas[i];
        if pestana.contenido == Contenido::Inicio && pestana.vista.is_none() {
            pestana.desde_inicio = true;
        }
        pestana.contenido = Contenido::Web;
        pestana.url = url.to_string();
        pestana.titulo.clear();
        pestana.icono = None;
        pestana.pendientes.clear();
        match &pestana.vista {
            // Con una página ya mostrada se conserva su historial. Si la primera aún no
            // ha respondido, el motor ignoraría la nueva dirección: se empieza de cero.
            Some(vista) if vista.url().is_some() => vista.load(url),
            _ => self.crear_vista(nucleo, i),
        }
        self.teclado_en_web = true;
        self.estado.soltar_direccion(&self.egui.egui_ctx);
    }

    pub fn abrir_en_nueva(&mut self, nucleo: &mut Nucleo, url: Url) {
        let i = self.agregar_pestana(nucleo);
        self.seleccionar(nucleo, i);
        self.navegar(nucleo, url);
    }

    fn mostrar_pagina(&mut self, contenido: Contenido) {
        let pestana = &mut self.pestanas[self.activa];
        pestana.contenido = contenido;
        self.teclado_en_web = false;
        self.estado.al_cambiar_pestana();
    }

    fn atras(&mut self) {
        let pestana = &mut self.pestanas[self.activa];
        match (&pestana.contenido, &pestana.vista) {
            (Contenido::Web, Some(vista)) if vista.can_go_back() => {
                vista.go_back(1);
            },
            (Contenido::Web, _) if pestana.desde_inicio => pestana.contenido = Contenido::Inicio,
            (Contenido::Web | Contenido::Inicio, _) => {},
            _ if !pestana.url.is_empty() => pestana.contenido = Contenido::Web,
            _ => {},
        }
    }

    fn adelante(&mut self, nucleo: &mut Nucleo) {
        let i = self.activa;
        let pestana = &mut self.pestanas[i];
        match pestana.contenido {
            Contenido::Web => {
                if let Some(vista) = pestana.vista.as_ref().filter(|v| v.can_go_forward()) {
                    vista.go_forward(1);
                }
            },
            Contenido::Inicio if !pestana.url.is_empty() => {
                pestana.contenido = Contenido::Web;
                if pestana.vista.is_none() {
                    self.crear_vista(nucleo, i);
                }
            },
            _ => {},
        }
    }

    fn recargar(&mut self, nucleo: &mut Nucleo) {
        let i = self.activa;
        let pestana = &mut self.pestanas[i];
        if matches!(pestana.contenido, Contenido::Fallo(_) | Contenido::SinCifrar(_)) {
            pestana.contenido = Contenido::Web;
        }
        if pestana.contenido != Contenido::Web {
            return;
        }
        // El motor no avisa del inicio de una recarga: sin esto se sumaría a lo anterior.
        pestana.olvidar_bloqueos();
        match &pestana.vista {
            Some(vista) => vista.reload(),
            None => self.crear_vista(nucleo, i),
        }
    }

    fn inicio(&mut self, nucleo: &mut Nucleo) {
        let pagina = nucleo.almacen.ajustes.pagina_inicio.clone();
        match direccion::interpretar(&pagina, nucleo.almacen.ajustes.buscador) {
            Some(url) => self.navegar(nucleo, url),
            None => {
                self.pestanas[self.activa].desde_inicio = false;
                self.mostrar_pagina(Contenido::Inicio);
                self.estado.enfocar_direccion();
            },
        }
    }

    /// Los programas piden confirmación; el resto se descarga directamente.
    fn pedir_descarga(&mut self, nucleo: &mut Nucleo, url: Url) {
        let oferta = Oferta::Direccion(url);
        if oferta.es_programa() {
            self.estado.confirmar_descarga = Some(oferta);
        } else {
            nucleo.descargar(oferta);
            self.estado.avisar("Descarga iniciada");
        }
    }

    /// Una página ha empezado una descarga: sin un clic del usuario, o si ya ha empezado otra
    /// hace un momento, hay que preguntar.
    fn descarga_de_pagina(&mut self, nucleo: &mut Nucleo, vista: WebViewId, descarga: Download) {
        let i = self.indice_vista(vista);
        // La pestaña que solo sirve para descargar no ha llegado a enseñar nada.
        let vacia = i.is_some_and(|i| {
            let vista = self.pestanas[i].vista.as_ref();
            vista.is_some_and(|v| v.url().is_none_or(|url| url.as_str() == "about:blank"))
        });
        let con_clic = i.is_some_and(|i| std::mem::take(&mut self.pestanas[i].abierta_con_clic));
        let repetida = self
            .ultima_descarga
            .is_some_and(|(origen, t)| origen == vista && t.elapsed() < ENTRE_DESCARGAS);
        let pedida = (descarga.requested_by_user || (vacia && con_clic)) && !repetida;
        let oferta = Oferta::de_pagina(descarga);
        if pedida && !oferta.es_programa() {
            self.ultima_descarga = Some((vista, Instant::now()));
            nucleo.descargar(oferta);
            self.estado.avisar("Descarga iniciada");
        } else if self.estado.confirmar_descarga.is_some() {
            self.estado.avisar("Descarga automática bloqueada");
        } else {
            self.estado.confirmar_descarga = Some(oferta);
        }

        let Some(i) = i else {
            return;
        };
        self.pestanas[i].cargando = false;
        if vacia {
            self.pestanas[i].url.clear();
            if self.pestanas.len() > 1 {
                let id = self.pestanas[i].id;
                self.cerrar_pestana(nucleo, id);
            } else {
                self.pestanas[i].vista = None;
                self.mostrar_pagina(Contenido::Inicio);
            }
            return;
        }
        // La barra de direcciones vuelve a la página que sigue abierta.
        self.aviso(nucleo, Aviso::Url(vista));
        self.aviso(nucleo, Aviso::Titulo(vista));
    }

    fn ajustar_zoom(&mut self, zoom: f32) {
        let pestana = &mut self.pestanas[self.activa];
        pestana.zoom = (zoom * 100.0).round().clamp(30.0, 300.0) / 100.0;
        if let Some(vista) = &pestana.vista {
            vista.set_page_zoom(pestana.zoom);
        }
        self.estado
            .avisar(format!("Zoom: {:.0} %", pestana.zoom * 100.0));
    }

    fn alternar_pantalla_completa(&mut self) {
        if self.completa_web {
            if let Some(vista) = &self.pestana().vista {
                vista.exit_fullscreen();
            }
            self.completa_web = false;
        } else {
            self.completa = !self.completa;
        }
        self.aplicar_pantalla_completa();
    }

    fn aplicar_pantalla_completa(&self) {
        self.ventana.set_fullscreen(
            (self.completa || self.completa_web).then(|| Fullscreen::Borderless(None)),
        );
    }

    fn ejecutar_en_pagina(&self, guion: String, convertir: fn(String) -> Respuesta) {
        let Some(vista) = &self.pestana().vista else {
            return;
        };
        let respuestas = self.respuestas.clone();
        let ventana = self.ventana.clone();
        vista.evaluate_javascript(guion, move |resultado| {
            if let Ok(JSValue::String(texto)) = resultado {
                respuestas.borrow_mut().push(convertir(texto));
                ventana.request_redraw();
            }
        });
    }

    fn capturar(&mut self) {
        let Some(vista) = self
            .pestana()
            .vista
            .as_ref()
            .filter(|_| self.pestana().contenido == Contenido::Web)
        else {
            self.estado.avisar("Abre una página web para capturarla");
            return;
        };
        let respuestas = self.respuestas.clone();
        let ventana = self.ventana.clone();
        vista.take_screenshot(None, move |resultado| {
            let mensaje = match resultado {
                Ok(imagen) => {
                    let nombre = format!(
                        "captura-{}.png",
                        chrono::Local::now().format("%Y%m%d-%H%M%S")
                    );
                    let ruta: PathBuf = descargas::carpeta_descargas().join(&nombre);
                    match imagen.save(&ruta) {
                        Ok(()) => format!("Captura guardada en Descargas: {nombre}"),
                        Err(error) => format!("No se pudo guardar la captura: {error}"),
                    }
                },
                Err(error) => format!("No se pudo capturar: {error:?}"),
            };
            respuestas.borrow_mut().push(Respuesta::Mensaje(mensaje));
            ventana.request_redraw();
        });
    }

    /// Borra lo que un sitio guardó, incluidos sus dominios superiores e inferiores.
    fn borrar_sitio(&mut self, nucleo: &mut Nucleo, sitio: &str) {
        let datos = nucleo.servo.site_data_manager();
        let suyo = |n: &str| {
            n == sitio
                || sitio.ends_with(&format!(".{n}"))
                || n.ends_with(&format!(".{sitio}"))
        };
        nucleo.almacen.borrar_claves(suyo);
        let nombres: Vec<String> = datos
            .site_data(StorageType::all())
            .iter()
            .map(|s| s.name())
            .filter(|n| suyo(n))
            .collect();
        let nombres: Vec<&str> = nombres.iter().map(String::as_str).collect();
        datos.clear_site_data(&nombres, StorageType::all());
        self.estado
            .avisar(format!("Cookies y datos de {sitio} borrados"));
    }

    fn borrar_datos(&mut self, nucleo: &mut Nucleo, historial: bool, cookies: bool, cache: bool) {
        if historial {
            nucleo.almacen.borrar_historial();
            self.estado.iconos.vaciar();
            self.cerradas.clear();
        }
        if cookies {
            let datos = nucleo.servo.site_data_manager();
            datos.clear_cookies(None);
            let sitios: Vec<String> = datos
                .site_data(StorageType::all())
                .iter()
                .map(|s| s.name())
                .collect();
            let sitios: Vec<&str> = sitios.iter().map(String::as_str).collect();
            datos.clear_site_data(&sitios, StorageType::all());
            nucleo.almacen.borrar_claves(|_| true);
            nucleo.almacen.ajustes.permisos.clear();
            nucleo.almacen.marcar_ajustes();
        }
        if cache {
            nucleo.servo.network_manager().clear_cache();
        }
        self.estado.avisar("Datos de navegación borrados");
    }

    pub fn ejecutar(&mut self, nucleo: &mut Nucleo, accion: Accion) -> Option<Peticion> {
        self.sincronizar_ajustes(nucleo);
        // La superficie donde se dibujan las páginas tiene el tamaño del papel.
        if self.ocupada_imprimiendo()
            && !matches!(
                accion,
                Accion::CancelarImpresion
                    | Accion::ArrastrarVentana
                    | Accion::Minimizar
                    | Accion::Maximizar
                    | Accion::MenuVentana
                    | Accion::CerrarVentana
                    | Accion::Salir
            )
        {
            return None;
        }
        match accion {
            Accion::NuevaPestana => {
                let i = self.agregar_pestana(nucleo);
                self.seleccionar(nucleo, i);
                self.estado.enfocar_direccion();
                self.teclado_en_web = false;
            },
            Accion::CerrarPestana(id) => return self.cerrar_pestana(nucleo, id),
            Accion::CerrarOtras(id) => {
                let otras: Vec<u64> = self
                    .pestanas
                    .iter()
                    .filter(|p| p.id != id && !p.fijada)
                    .map(|p| p.id)
                    .collect();
                if let Some(i) = self.indice(id) {
                    self.seleccionar(nucleo, i);
                    for otra in otras {
                        self.cerrar_pestana(nucleo, otra);
                    }
                }
            },
            Accion::CerrarSiguientes(id) => {
                if let Some(i) = self.indice(id) {
                    let siguientes: Vec<u64> = self.pestanas[i + 1..]
                        .iter()
                        .filter(|p| !p.fijada)
                        .map(|p| p.id)
                        .collect();
                    if self.activa > i {
                        self.seleccionar(nucleo, i);
                    }
                    for otra in siguientes {
                        self.cerrar_pestana(nucleo, otra);
                    }
                }
            },
            Accion::ReabrirPestana => {
                if let Some(guardada) = self.cerradas.pop() {
                    self.agregar_dormida(nucleo, guardada);
                    self.seleccionar(nucleo, self.pestanas.len() - 1);
                }
            },
            Accion::ReabrirCerrada(i) => {
                if i < self.cerradas.len() {
                    let guardada = self.cerradas.remove(i);
                    self.agregar_dormida(nucleo, guardada);
                    self.seleccionar(nucleo, self.pestanas.len() - 1);
                }
            },
            Accion::Fijar(id) => {
                if let Some(i) = self.indice(id) {
                    self.pestanas[i].fijada = !self.pestanas[i].fijada;
                    // Queda junto a la frontera entre las fijadas y el resto.
                    let destino = self.fijadas() - usize::from(self.pestanas[i].fijada);
                    self.mover(id, destino);
                }
            },
            Accion::BuscarPestanas => {
                self.estado.abrir_buscador_pestanas(&self.egui.egui_ctx);
                self.teclado_en_web = false;
            },
            Accion::AlternarVerticales => {
                let ajustes = &mut nucleo.almacen.ajustes;
                ajustes.pestanas_verticales = !ajustes.pestanas_verticales;
                nucleo.almacen.marcar_ajustes();
            },
            Accion::AlternarEscudo(sitio) => {
                let exentos = &mut nucleo.almacen.ajustes.sitios_sin_escudo;
                if exentos.contains(&sitio) {
                    exentos.retain(|s| *s != sitio);
                } else {
                    exentos.push(sitio);
                }
                nucleo.almacen.marcar_ajustes();
                self.sincronizar_ajustes(nucleo);
                self.recargar(nucleo);
            },
            Accion::ActualizarFiltros => nucleo.revisar_filtros(true),
            Accion::BorrarSitio(sitio) => self.borrar_sitio(nucleo, &sitio),
            Accion::Seleccionar(id) => {
                if let Some(i) = self.indice(id) {
                    self.seleccionar(nucleo, i);
                }
            },
            Accion::SeleccionarIndice(i) => {
                self.seleccionar(nucleo, i.min(self.pestanas.len() - 1));
            },
            Accion::SiguientePestana(paso) => {
                let total = self.pestanas.len() as i32;
                let i = (self.activa as i32 + paso).rem_euclid(total) as usize;
                self.seleccionar(nucleo, i);
            },
            Accion::Mover { id, destino } => self.mover(id, destino),
            Accion::Duplicar(id) => {
                if let Some(i) = self.indice(id) {
                    let copia = PestanaGuardada {
                        titulo: self.pestanas[i].titulo.clone(),
                        url: self.pestanas[i].url.clone(),
                        fijada: false,
                    };
                    self.agregar_dormida(nucleo, copia);
                    self.seleccionar(nucleo, self.pestanas.len() - 1);
                }
            },
            Accion::Ir(texto) => {
                let pagina = match texto.trim() {
                    "rustnav://historial" => Some(Contenido::Historial),
                    "rustnav://marcadores" => Some(Contenido::Marcadores),
                    "rustnav://descargas" => Some(Contenido::Descargas),
                    "rustnav://ajustes" => Some(Contenido::Ajustes),
                    _ => None,
                };
                if let Some(pagina) = pagina {
                    self.mostrar_pagina(pagina);
                } else if let Some(url) =
                    direccion::interpretar(&texto, nucleo.almacen.ajustes.buscador)
                {
                    self.navegar(nucleo, url);
                }
            },
            Accion::Abrir { url, en_nueva } => {
                if en_nueva {
                    self.abrir_en_nueva(nucleo, url);
                } else {
                    self.navegar(nucleo, url);
                }
            },
            Accion::Atras => self.atras(),
            Accion::Adelante => self.adelante(nucleo),
            Accion::Recargar => self.recargar(nucleo),
            Accion::AbrirSinCifrar(url) => {
                if let Some(sitio) = url.host_str() {
                    cifrado::permitir(sitio);
                }
                self.navegar(nucleo, url);
            },
            Accion::Inicio => self.inicio(nucleo),
            Accion::MostrarPagina(pagina) => {
                // Se abre aparte para no perder lo que se esté viendo.
                if self.pestana().contenido == Contenido::Web {
                    let i = self.agregar_pestana(nucleo);
                    self.seleccionar(nucleo, i);
                }
                self.mostrar_pagina(pagina);
                // Viniendo de una pestaña nueva, el campo aún tenía el foco y tapaba la dirección.
                self.estado.soltar_direccion(&self.egui.egui_ctx);
            },
            Accion::EnfocarDireccion => {
                self.estado.enfocar_direccion();
                self.teclado_en_web = false;
            },
            Accion::VolverALaPagina => {
                self.teclado_en_web = self.pestana().contenido == Contenido::Web;
            },
            Accion::AlternarMarcador => {
                let pestana = &self.pestanas[self.activa];
                if pestana.contenido == Contenido::Web && !pestana.url.is_empty() {
                    let titulo = pestana.titulo_visible();
                    let url = pestana.url.clone();
                    nucleo.almacen.alternar_marcador(&titulo, &url);
                    let mensaje = if nucleo.almacen.es_marcador(&url) {
                        "Añadido a marcadores"
                    } else {
                        "Quitado de marcadores"
                    };
                    self.estado.avisar(mensaje);
                }
            },
            Accion::AlternarBarraMarcadores => {
                let ajustes = &mut nucleo.almacen.ajustes;
                ajustes.barra_marcadores = !ajustes.barra_marcadores;
                nucleo.almacen.marcar_ajustes();
            },
            Accion::Zoom(factor) => self.ajustar_zoom(self.pestana().zoom * factor),
            Accion::ZoomNormal => {
                self.ajustar_zoom(nucleo.almacen.ajustes.zoom_predeterminado);
            },
            Accion::PantallaCompleta => self.alternar_pantalla_completa(),
            Accion::AbrirBusqueda => {
                if self.pestana().contenido == Contenido::Web {
                    self.estado.abrir_busqueda();
                    self.teclado_en_web = false;
                }
            },
            Accion::BuscarSiguiente(paso) => {
                if let Some(consulta) = self.estado.consulta_buscada() {
                    self.ejecutar_en_pagina(buscar::guion(&consulta, paso), Respuesta::Buscar);
                }
            },
            Accion::CerrarBusqueda => {
                self.estado.cerrar_busqueda();
                self.ejecutar_en_pagina(buscar::guion("", 0), Respuesta::Buscar);
                self.teclado_en_web = true;
            },
            Accion::CapturaPantalla => self.capturar(),
            Accion::Imprimir => self.imprimir(nucleo, None),
            Accion::CancelarImpresion => self.cancelar_impresion(),
            Accion::VerCodigo => {
                if self.pestana().contenido == Contenido::Web {
                    self.ejecutar_en_pagina(
                        "document.documentElement.outerHTML".into(),
                        Respuesta::Codigo,
                    );
                }
            },
            Accion::GuardarPagina => {
                let url = Url::parse(&self.pestana().url)
                    .ok()
                    .filter(|u| matches!(u.scheme(), "http" | "https"));
                match url {
                    Some(url) => self.pedir_descarga(nucleo, url),
                    None => self.estado.avisar("Esta página no se puede guardar"),
                }
            },
            Accion::Descargar(url) => self.pedir_descarga(nucleo, url),
            Accion::DescargaConfirmada(oferta) => {
                nucleo.descargar(oferta);
                self.estado.avisar("Descarga iniciada");
            },
            Accion::BorrarDatos {
                historial,
                cookies,
                cache,
            } => self.borrar_datos(nucleo, historial, cookies, cache),
            Accion::NuevaVentana => return Some(Peticion::NuevaVentana),
            Accion::VentanaPrivada => {
                let lanzado = std::env::current_exe()
                    .and_then(|exe| std::process::Command::new(exe).arg("--privado").spawn());
                if lanzado.is_err() {
                    self.estado.avisar("No se pudo abrir la ventana privada");
                }
            },
            Accion::CerrarVentana => return Some(Peticion::Cerrar),
            Accion::ArrastrarVentana => {
                let _ = self.ventana.drag_window();
            },
            Accion::Minimizar => self.ventana.set_minimized(true),
            Accion::Maximizar => {
                self.ventana.set_maximized(!self.ventana.is_maximized());
            },
            Accion::MenuVentana => {
                let puntero = self.puntero;
                #[cfg(windows)]
                self.ventana.show_window_menu(puntero);
                #[cfg(not(windows))]
                let _ = puntero;
            },
            Accion::Salir => return Some(Peticion::Salir),
        }
        None
    }

    // ----- Avisos del motor -----

    /// Pasa al motor los ajustes que afectan a las páginas.
    fn sincronizar_ajustes(&self, nucleo: &mut Nucleo) {
        self.delegado
            .bloquear
            .set(nucleo.almacen.ajustes.bloquear_rastreadores);
        self.delegado
            .bloquear_emergentes
            .set(nucleo.almacen.ajustes.bloquear_emergentes);
        let exentos = &nucleo.almacen.ajustes.sitios_sin_escudo;
        if *self.delegado.sin_escudo.borrow() != *exentos {
            self.delegado.sin_escudo.borrow_mut().clone_from(exentos);
        }
        if nucleo.solo_https != nucleo.almacen.ajustes.solo_https {
            nucleo.solo_https = nucleo.almacen.ajustes.solo_https;
            nucleo.servo.set_preference(
                "network_enforce_tls_enabled",
                PrefValue::Bool(nucleo.solo_https),
            );
        }
    }

    pub fn procesar(&mut self, nucleo: &mut Nucleo) -> Option<Peticion> {
        self.sincronizar_ajustes(nucleo);
        let mut peticion = None;

        let avisos = std::mem::take(&mut *self.delegado.avisos.borrow_mut());
        let hubo_avisos = !avisos.is_empty();
        for aviso in avisos {
            if let Some(p) = self.aviso(nucleo, aviso) {
                peticion = Some(p);
            }
        }

        let respuestas = std::mem::take(&mut *self.respuestas.borrow_mut());
        for respuesta in respuestas {
            match respuesta {
                Respuesta::Mensaje(texto) => self.estado.avisar(texto),
                Respuesta::Buscar(texto) => self.estado.resultado_busqueda(texto),
                Respuesta::Hoja(imagen) => self.hoja_capturada(imagen),
                Respuesta::Codigo(codigo) => {
                    let i = self.agregar_pestana(nucleo);
                    self.seleccionar(nucleo, i);
                    self.mostrar_pagina(Contenido::Codigo(codigo.into()));
                },
            }
        }
        if hubo_avisos {
            self.ventana.request_redraw();
        }
        self.avanzar_impresion(nucleo);
        self.sincronizar_vistas();
        peticion
    }

    fn aviso(&mut self, nucleo: &mut Nucleo, aviso: Aviso) -> Option<Peticion> {
        match aviso {
            Aviso::Titulo(vista) => {
                let i = self.indice_vista(vista)?;
                let pestana = &mut self.pestanas[i];
                pestana.titulo = pestana.vista.as_ref()?.page_title().unwrap_or_default();
                nucleo
                    .almacen
                    .actualizar_titulo(&pestana.url, &pestana.titulo);
            },
            Aviso::Url(vista) => {
                let i = self.indice_vista(vista)?;
                let pestana = &mut self.pestanas[i];
                if let Some(url) = pestana.vista.as_ref()?.url() {
                    pestana.url = url.to_string();
                }
            },
            Aviso::Carga(vista, estado) => {
                let i = self.indice_vista(vista)?;
                let pestana = &mut self.pestanas[i];
                match estado {
                    LoadStatus::Started => {
                        pestana.cargando = true;
                        pestana.titulo.clear();
                        pestana.olvidar_bloqueos();
                        pestana.no_quiso_imprimir = false;
                        pestana.estado = None;
                    },
                    LoadStatus::Complete => {
                        pestana.cargando = false;
                        if let Some(url) = pestana.vista.as_ref()?.url() {
                            pestana.url = url.to_string();
                        }
                        nucleo.almacen.registrar_visita(
                            &pestana.titulo,
                            &pestana.url,
                            chrono::Utc::now().timestamp(),
                        );
                        // No se pudo abrir cifrada, y la dirección original no lo estaba.
                        if pestana.contenido == Contenido::Web
                            && TITULOS_DE_ERROR.contains(&pestana.titulo.as_str())
                            && let Some(original) = cifrado::original(&format!("{vista:?}"))
                        {
                            pestana.contenido = Contenido::SinCifrar(original);
                        }
                    },
                    LoadStatus::Stopped => pestana.cargando = false,
                    LoadStatus::HeadParsed => {},
                }
            },
            Aviso::Icono(vista) => {
                let i = self.indice_vista(vista)?;
                let imagen = self.pestanas[i].vista.as_ref()?.favicon().and_then(|img| {
                    ui::imagen_de_icono(&img)
                });
                let id = self.pestanas[i].id;
                if let Some(imagen) = &imagen
                    && let Some(sitio) = direccion::sitio(&self.pestanas[i].url)
                {
                    self.estado.iconos.guardar(
                        &self.egui.egui_ctx,
                        &nucleo.almacen,
                        &sitio,
                        imagen,
                    );
                }
                self.pestanas[i].icono = imagen.map(|imagen| {
                    IconoSitio::nuevo(&self.egui.egui_ctx, format!("icono-{id}"), imagen)
                });
            },
            Aviso::Estado(vista, texto) => {
                let i = self.indice_vista(vista)?;
                self.pestanas[i].estado = texto;
            },
            Aviso::Cerrada(vista) => {
                let i = self.indice_vista(vista)?;
                return self.cerrar_pestana(nucleo, self.pestanas[i].id);
            },
            Aviso::Nueva(vista, con_clic) => {
                let i = self.agregar_pestana(nucleo);
                let pestana = &mut self.pestanas[i];
                pestana.contenido = Contenido::Web;
                pestana.url = vista.url().map(|u| u.to_string()).unwrap_or_default();
                pestana.cargando = true;
                vista.set_page_zoom(pestana.zoom);
                pestana.vista = Some(vista);
                pestana.abierta_con_clic = con_clic;
                self.seleccionar(nucleo, i);
            },
            Aviso::Control(vista, control) => {
                let i = self.indice_vista(vista)?;
                self.control(i, control);
            },
            Aviso::OcultarControl(id) => {
                if self.estado.ocultar_ayuda(id) {
                    self.ventana.set_ime_allowed(false);
                }
                for pestana in &mut self.pestanas {
                    pestana
                        .pendientes
                        .retain(|p| !matches!(p, Pendiente::Control(c) if c.id() == id));
                }
            },
            Aviso::Permiso(vista, peticion) => {
                let i = self.indice_vista(vista)?;
                let sitio = Url::parse(&self.pestanas[i].url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_owned))
                    .unwrap_or_else(|| "esta página".into());
                // Un archivo del equipo no tiene un sitio al que recordar la decisión.
                let clave = direccion::origen(&self.pestanas[i].url)
                    .map(|origen| format!("{origen}|{:?}", peticion.feature()));
                match clave.as_ref().and_then(|c| nucleo.almacen.ajustes.permisos.get(c)) {
                    Some(true) => peticion.allow(),
                    Some(false) => peticion.deny(),
                    // Como en los demás navegadores: solo vale con la página a la vista.
                    None if matches!(peticion.feature(), servo::PermissionFeature::ScreenWakeLock(_)) => {
                        peticion.allow()
                    },
                    None => self.pestanas[i]
                        .pendientes
                        .push_back(Pendiente::Permiso { peticion, sitio, clave }),
                }
            },
            Aviso::Autenticacion(vista, peticion) => {
                let i = self.indice_vista(vista)?;
                self.pestanas[i]
                    .pendientes
                    .push_back(Pendiente::Autenticacion {
                        peticion,
                        usuario: String::new(),
                        clave: String::new(),
                    });
            },
            Aviso::PantallaCompleta(completa) => {
                self.completa_web = completa;
                if completa {
                    // Que una página no pueda fingir ser la interfaz sin avisar.
                    let sitio = Url::parse(&self.pestana().url)
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_owned))
                        .unwrap_or_else(|| "Esta página".into());
                    self.estado.avisar(format!(
                        "{sitio} está en pantalla completa. Pulsa Esc para salir."
                    ));
                }
                self.aplicar_pantalla_completa();
            },
            Aviso::Fallo(vista, motivo) => {
                let i = self.indice_vista(vista)?;
                let pestana = &mut self.pestanas[i];
                pestana.vista = None;
                pestana.cargando = false;
                pestana.pendientes.clear();
                // Un fallo suelto se arregla volviendo a cargar. Si se repite, se avisa.
                let reciente = pestana
                    .ultimo_fallo
                    .replace(Instant::now())
                    .is_some_and(|cuando| cuando.elapsed() < Duration::from_secs(60));
                if reciente || pestana.contenido != Contenido::Web {
                    pestana.contenido = Contenido::Fallo(motivo);
                } else {
                    self.crear_vista(nucleo, i);
                    if i == self.activa {
                        self.seleccionar(nucleo, i);
                    }
                }
            },
            Aviso::Notificacion(n) => {
                self.estado.avisar(format!("{}: {}", n.title, n.body));
            },
            Aviso::EmergenteBloqueada => {
                self.estado.avisar("Ventana emergente bloqueada");
            },
            Aviso::Descarga(vista, descarga) => self.descarga_de_pagina(nucleo, vista, descarga),
            Aviso::Imprimir(vista, documento) => {
                self.imprimir_a_peticion(nucleo, vista, documento);
            },
            Aviso::HojasRepartidas(vista, reparto) => {
                self.hojas_repartidas(nucleo, vista, reparto);
            },
            Aviso::Bloqueado(vista, dominio) => {
                let i = self.indice_vista(vista)?;
                self.pestanas[i].anotar_bloqueo(dominio);
                if !nucleo.almacen.privado {
                    nucleo.almacen.contar_bloqueo();
                }
            },
        }
        None
    }

    fn control(&mut self, i: usize, control: EmbedderControl) {
        match control {
            EmbedderControl::InputMethod(metodo) => {
                let posicion = metodo.position();
                let origen = self.estado.origen_web_px();
                self.ventana.set_ime_allowed(true);
                self.ventana.set_ime_cursor_area(
                    PhysicalPosition::new(
                        origen.0 + posicion.min.x as f64,
                        origen.1 + posicion.min.y as f64,
                    ),
                    PhysicalSize::new(
                        posicion.width().max(1) as u32,
                        posicion.height().max(1) as u32,
                    ),
                );
                self.estado.teclado_de_entrada(metodo.id());
            },
            EmbedderControl::Tooltip(ayuda) => self.estado.mostrar_ayuda(ayuda.id, ayuda.text),
            EmbedderControl::FilePicker(mut selector) => {
                let mut dialogo = rfd::FileDialog::new().set_parent(&*self.ventana);
                let extensiones: Vec<&str> = selector
                    .filter_patterns()
                    .iter()
                    .map(|f| f.0.as_str())
                    .collect();
                if !extensiones.is_empty() {
                    dialogo = dialogo.add_filter("Archivos admitidos", &extensiones);
                }
                let elegidos = if selector.select_directory() {
                    dialogo.pick_folder().map(|p| vec![p])
                } else if selector.allow_select_multiple() {
                    dialogo.pick_files()
                } else {
                    dialogo.pick_file().map(|p| vec![p])
                };
                match elegidos {
                    Some(rutas) => {
                        selector.select(&rutas);
                        selector.submit();
                    },
                    None => selector.dismiss(),
                }
            },
            otro => self.pestanas[i]
                .pendientes
                .push_back(Pendiente::Control(otro)),
        }
    }

    /// Ejecuta en la página el JavaScript del archivo RUSTNAV_JS y anota el resultado.
    #[cfg(feature = "pruebas")]
    pub fn consultar(&self) {
        // Una pulsación cerca de la esquina de la página, para lo que las webs no pueden hacer solas.
        if std::env::var_os("RUSTNAV_PULSA").is_some() {
            self.anotar_gesto();
            for accion in [MouseButtonAction::Down, MouseButtonAction::Up] {
                let punto = DevicePoint::new(40.0, 40.0);
                self.enviar(InputEvent::MouseButton(MouseButtonEvent::new(
                    accion,
                    BotonServo::Primary,
                    punto.into(),
                )));
            }
        }
        // Un golpe de rueda en el mismo sitio.
        if let Some(y) = std::env::var("RUSTNAV_RUEDA").ok().and_then(|y| y.parse().ok()) {
            self.enviar(InputEvent::Wheel(WheelEvent::new(
                WheelDelta { x: 0.0, y, z: 0.0, mode: WheelMode::DeltaPixel },
                DevicePoint::new(40.0, 40.0).into(),
                teclado::modificadores(self.mods),
            )));
        }
        let Some(ruta) = std::env::var_os("RUSTNAV_JS") else {
            return;
        };
        let (Some(vista), Ok(codigo)) =
            (&self.pestana().vista, std::fs::read_to_string(&ruta))
        else {
            return;
        };
        let _ = std::fs::remove_file(&ruta);
        vista.evaluate_javascript(codigo, |r| log::error!("JS> {r:?}"));
    }

    /// La pestaña tiene un vídeo o una canción en marcha.
    fn reproduce(&self, pestana: &Pestana) -> bool {
        pestana
            .vista
            .as_ref()
            .is_some_and(|vista| self.delegado.reproduce(vista.id()))
    }

    /// Las animaciones van más despacio cuando nadie usa la ventana.
    pub fn ajustar_ritmo(&self) {
        self.ritmo.fijar(ritmo::separacion(
            self.con_foco,
            self.ultimo_uso.elapsed(),
            self.completa || self.completa_web || self.reproduce(self.pestana()),
        ));
    }

    /// Solo la vista de la pestaña activa se dibuja y recibe el foco. Con la ventana
    /// minimizada, ninguna.
    fn sincronizar_vistas(&mut self) {
        let Some(pestana) = self.pestanas.get(self.activa) else {
            return;
        };
        let deseada = pestana
            .vista
            .as_ref()
            .filter(|_| {
                pestana.contenido == Contenido::Web
                    && (!self.minimizada || self.ocupada_imprimiendo())
            })
            .map(|v| v.id());
        if deseada == self.vista_visible {
            return;
        }
        for pestana in &self.pestanas {
            let Some(vista) = &pestana.vista else {
                continue;
            };
            if Some(vista.id()) == deseada {
                vista.show();
                vista.set_focused(true);
            } else {
                vista.hide();
                vista.set_focused(false);
            }
        }
        self.vista_visible = deseada;
    }

    /// Libera las páginas de pestañas que llevan mucho tiempo sin usarse.
    pub fn suspender_inactivas(&mut self, nucleo: &Nucleo) {
        if !nucleo.almacen.ajustes.suspender_pestanas {
            return;
        }
        let minutos = nucleo.almacen.ajustes.minutos_para_suspender.clamp(1, 24 * 60);
        let limite = Duration::from_secs(minutos * 60);
        let _ = self.lienzo_ventana.make_current();
        for (i, pestana) in self.pestanas.iter_mut().enumerate() {
            let suena = pestana
                .vista
                .as_ref()
                .is_some_and(|vista| self.delegado.reproduce(vista.id()));
            if suena {
                pestana.ultima_vez = Instant::now();
            }
            if i != self.activa
                && pestana.vista.is_some()
                && pestana.contenido == Contenido::Web
                && pestana.pendientes.is_empty()
                && pestana.ultima_vez.elapsed() > limite
            {
                pestana.vista = None;
                pestana.cargando = false;
            }
        }
    }

    pub fn pestanas_guardadas(&self) -> impl Iterator<Item = PestanaGuardada> {
        self.pestanas.iter().map(|p| PestanaGuardada {
            titulo: p.titulo.clone(),
            url: p.url.clone(),
            fijada: p.fijada,
        })
    }

    // ----- Dibujo -----

    /// Ajusta la barra de título al tema elegido.
    fn aplicar_tema(&mut self, tema: Tema) {
        use winit::window::Theme as TemaVentana;
        let preferencia = match tema {
            Tema::Claro => Some(TemaVentana::Light),
            Tema::Oscuro => Some(TemaVentana::Dark),
            Tema::Sistema => None,
        };
        if preferencia != self.tema_ventana {
            self.ventana.set_theme(preferencia);
            self.tema_ventana = preferencia;
        }
        let oscuro =
            preferencia.or_else(|| self.ventana.theme()) == Some(TemaVentana::Dark);
        self.tema_oscuro = oscuro;
    }

    /// `has_requested_repaint` no sirve: también cuenta lo que se ha pedido para más tarde, y la
    /// pestaña nueva se repintaba sin parar por el reloj.
    pub fn egui_pide_repintado(&self) -> bool {
        self.repintar_ya.swap(false, Ordering::Relaxed)
    }

    pub fn redibujar(&mut self, nucleo: &mut Nucleo) -> Vec<Accion> {
        let tamano = self.ventana.inner_size();
        // Minimizada mide casi nada: dibujarla recolocaría la página a ese ancho.
        if self.minimizada || tamano.width == 0 || tamano.height == 0 || self.pestanas.is_empty() {
            return Vec::new();
        }
        let _ = self.lienzo_ventana.make_current();

        self.aplicar_tema(nucleo.almacen.ajustes.tema);
        self.sincronizar_vistas();

        let mut acciones = Vec::new();
        let maximizada = self.ventana.is_maximized();
        let cursor_borde = if self.captura {
            Some(egui::CursorIcon::None)
        } else {
            self.borde_bajo_puntero().map(cursor_de_borde)
        };
        let Self {
            egui,
            ventana,
            delegado,
            pestanas,
            activa,
            estado,
            tema_oscuro,
            completa,
            completa_web,
            cerradas,
            ultimo_uso,
            ..
        } = self;
        let oscuro = *tema_oscuro;
        let pantalla_completa = *completa || *completa_web;
        egui.run(ventana, |ui| {
            let mut vista = ui::Contexto {
                pestanas,
                activa: *activa,
                estado,
                almacen: &mut nucleo.almacen,
                bloqueador: &nucleo.bloqueador,
                descargas: &mut nucleo.descargas,
                lienzo: &delegado.lienzo,
                oscuro,
                pantalla_completa,
                maximizada,
                cursor_borde,
                cerradas,
                acciones: &mut acciones,
                sin_tocar: ultimo_uso.elapsed(),
            };
            ui::dibujar(ui, &mut vista);
        });

        self.lienzo_ventana.prepare_for_rendering();
        self.egui.paint(&self.ventana);
        self.abrir_hueco();
        self.lienzo_ventana.present();
        let titulo = self.pestana().titulo_visible();
        let marca = if nucleo.almacen.privado {
            " (privado)"
        } else {
            ""
        };
        self.ventana
            .set_title(&format!("{titulo} - {NOMBRE_APP}{marca}"));
        acciones
    }

    /// Deja ver el vídeo protegido de la pestaña activa, que Windows dibuja bajo la ventana.
    fn abrir_hueco(&mut self) {
        let vista = match self.pestana().contenido {
            Contenido::Web => self.pestana().vista.as_ref().map(|vista| vista.id().to_string()),
            _ => None,
        };
        let vista = vista.unwrap_or_default();
        if self.hueco.is_none() {
            if !medios::protegido::hay(&vista) {
                return;
            }
            self.hueco = Some(Hueco::nuevo(&self.ventana, self.lienzo_ventana.glow_gl_api()));
            // La superficie cambia después de este fotograma: hace falta otro.
            self.repintar_ya.store(true, Ordering::Relaxed);
        }
        if let Some(Some(hueco)) = &mut self.hueco {
            let ppp = self.egui.egui_ctx.pixels_per_point();
            let esquina = (self.estado.zona_web.min * ppp).round();
            let medida = self.ventana.inner_size();
            hueco.abrir(&vista, (esquina.x, esquina.y), (medida.width as i32, medida.height as i32));
        }
    }

    // ----- Entrada -----

    fn atajo(&self, tecla: &Key) -> Option<Accion> {
        let ctrl = self.mods.control_key() && !self.mods.alt_key();
        let alt = self.mods.alt_key() && !self.mods.control_key();
        let mayus = self.mods.shift_key();
        let id = self.pestana().id;

        if let Key::Named(nombre) = tecla {
            return match nombre {
                NamedKey::F3 => Some(Accion::BuscarSiguiente(if mayus { -1 } else { 1 })),
                NamedKey::F4 if ctrl => Some(Accion::CerrarPestana(id)),
                NamedKey::F5 => Some(Accion::Recargar),
                NamedKey::F6 => Some(Accion::EnfocarDireccion),
                NamedKey::F11 => Some(Accion::PantallaCompleta),
                NamedKey::BrowserBack => Some(Accion::Atras),
                NamedKey::BrowserForward => Some(Accion::Adelante),
                NamedKey::ArrowLeft if alt => Some(Accion::Atras),
                NamedKey::ArrowRight if alt => Some(Accion::Adelante),
                NamedKey::Home if alt => Some(Accion::Inicio),
                NamedKey::Tab if ctrl => {
                    Some(Accion::SiguientePestana(if mayus { -1 } else { 1 }))
                },
                NamedKey::PageUp if ctrl => Some(Accion::SiguientePestana(-1)),
                NamedKey::PageDown if ctrl => Some(Accion::SiguientePestana(1)),
                NamedKey::Escape if self.estado.busqueda_abierta() => Some(Accion::CerrarBusqueda),
                NamedKey::Escape if self.completa_web => Some(Accion::PantallaCompleta),
                _ => None,
            };
        }

        let Key::Character(caracter) = tecla else {
            return None;
        };
        let caracter = caracter.to_lowercase();
        if alt && caracter == "d" {
            return Some(Accion::EnfocarDireccion);
        }
        if !ctrl {
            return None;
        }
        match (caracter.as_str(), mayus) {
            ("t", false) => Some(Accion::NuevaPestana),
            ("t", true) => Some(Accion::ReabrirPestana),
            ("w", false) => Some(Accion::CerrarPestana(id)),
            ("w", true) => Some(Accion::CerrarVentana),
            ("a", true) => Some(Accion::BuscarPestanas),
            ("q", true) => Some(Accion::Salir),
            ("n", false) => Some(Accion::NuevaVentana),
            ("n", true) => Some(Accion::VentanaPrivada),
            ("l" | "k", false) => Some(Accion::EnfocarDireccion),
            ("r", _) => Some(Accion::Recargar),
            ("d", false) => Some(Accion::AlternarMarcador),
            ("b", true) => Some(Accion::AlternarBarraMarcadores),
            ("o", true) => Some(Accion::MostrarPagina(Contenido::Marcadores)),
            ("h", false) => Some(Accion::MostrarPagina(Contenido::Historial)),
            ("j", false) => Some(Accion::MostrarPagina(Contenido::Descargas)),
            (",", _) => Some(Accion::MostrarPagina(Contenido::Ajustes)),
            ("f", false) => Some(Accion::AbrirBusqueda),
            ("g", _) => Some(Accion::BuscarSiguiente(if mayus { -1 } else { 1 })),
            ("+" | "=" | "*", _) => Some(Accion::Zoom(1.1)),
            ("-" | "_", _) => Some(Accion::Zoom(1.0 / 1.1)),
            ("0", false) => Some(Accion::ZoomNormal),
            ("u", false) => Some(Accion::VerCodigo),
            ("p", false) => Some(Accion::Imprimir),
            ("s", false) => Some(Accion::GuardarPagina),
            ("s", true) => Some(Accion::CapturaPantalla),
            ("9", false) => Some(Accion::SeleccionarIndice(usize::MAX)),
            (digito, false) => digito
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=8).contains(n))
                .map(|n| Accion::SeleccionarIndice(n - 1)),
            _ => None,
        }
    }

    /// Borde de la ventana bajo el puntero, para cambiar su tamaño arrastrando.
    fn borde_bajo_puntero(&self) -> Option<ResizeDirection> {
        if self.completa || self.completa_web || self.ventana.is_maximized() {
            return None;
        }
        let tamano = self.ventana.inner_size();
        borde(
            (self.puntero.x, self.puntero.y),
            (tamano.width as f64, tamano.height as f64),
            BORDE * self.ventana.scale_factor(),
        )
    }

    /// Posición del puntero relativa a la página, en píxeles físicos.
    fn punto_web(&self, posicion: PhysicalPosition<f64>) -> DevicePoint {
        let origen = self.estado.origen_web_px();
        DevicePoint::new(
            (posicion.x - origen.0) as f32,
            (posicion.y - origen.1) as f32,
        )
    }

    fn sobre_web(&self) -> bool {
        let pestana = self.pestana();
        if pestana.contenido != Contenido::Web
            || pestana.vista.is_none()
            || !pestana.pendientes.is_empty()
        {
            return false;
        }
        let ctx = &self.egui.egui_ctx;
        let ppp = ctx.pixels_per_point();
        let punto = egui::pos2(self.puntero.x as f32 / ppp, self.puntero.y as f32 / ppp);
        self.estado.zona_web.contains(punto)
            && !egui::Popup::is_any_open(ctx)
            && ctx
                .layer_id_at(punto)
                .is_none_or(|capa| capa.order == egui::Order::Background)
    }

    fn enviar(&self, evento: InputEvent) {
        if let Some(vista) = &self.pestana().vista {
            vista.notify_input_event(evento);
        }
    }

    /// Devuelve la orden de teclado, si la hubo; el resto de eventos se reparten
    /// entre la interfaz y la página.
    pub fn evento(&mut self, evento: &WindowEvent) -> Option<Accion> {
        if self.pestanas.is_empty() {
            return None;
        }
        match evento {
            WindowEvent::Focused(foco) => {
                self.con_foco = *foco;
                self.ultimo_uso = Instant::now();
                self.ajustar_ritmo();
            },
            WindowEvent::CursorMoved { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::KeyboardInput { .. }
            | WindowEvent::Touch(_) => {
                self.ultimo_uso = Instant::now();
                self.ajustar_ritmo();
            },
            _ => {},
        }
        if self.captura && self.evento_capturado(evento) {
            return None;
        }
        match evento {
            WindowEvent::Resized(tamano) => {
                self.minimizada = self.ventana.is_minimized() == Some(true);
                if !self.minimizada && tamano.width > 0 && tamano.height > 0 {
                    let _ = self.lienzo_ventana.make_current();
                    self.lienzo_ventana.resize(*tamano);
                }
            },
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if self.ocupada_imprimiendo() {
                    self.cancelar_impresion();
                }
                for pestana in &self.pestanas {
                    if let Some(vista) = &pestana.vista {
                        vista.set_hidpi_scale_factor(Scale::new(*scale_factor as f32));
                    }
                }
            },
            WindowEvent::ModifiersChanged(mods) => self.mods = mods.state(),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(lado) = self.borde_bajo_puntero() {
                    let _ = self.ventana.drag_resize_window(lado);
                    return None;
                }
            },
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
                if let Some(accion) = self.atajo(&event.logical_key) {
                    return Some(accion);
                }
            },
            _ => {},
        }

        let es_teclado = matches!(
            evento,
            WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_)
        );
        let para_la_pagina = es_teclado
            && self.teclado_en_web
            && self.pestana().contenido == Contenido::Web
            && self.pestana().pendientes.is_empty()
            && !self.estado.hay_dialogo();

        if !para_la_pagina && !matches!(evento, WindowEvent::RedrawRequested) {
            let respuesta = self.egui.on_window_event(&self.ventana, evento);
            if respuesta.repaint {
                self.ventana.request_redraw();
            }
        }

        match evento {
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if para_la_pagina => {
                if event.state == ElementState::Pressed {
                    self.anotar_gesto();
                }
                self.enviar(InputEvent::Keyboard(teclado::evento(event, self.mods)));
            },
            WindowEvent::Ime(ime) if para_la_pagina => self.ime(ime),
            WindowEvent::CursorMoved { position, .. } => {
                self.puntero = *position;
                // Al arrastrar desde la página, los movimientos siguen llegando a ella.
                let dentro = self.boton_en_web || self.sobre_web();
                if dentro {
                    let punto = self.punto_web(*position);
                    self.enviar(InputEvent::MouseMove(MouseMoveEvent::new(punto.into())));
                } else if self.puntero_en_web {
                    self.salir_de_la_pagina();
                }
                if dentro != self.puntero_en_web {
                    self.ventana.request_redraw();
                }
                self.puntero_en_web = dentro;
            },
            WindowEvent::CursorLeft { .. } => {
                if self.puntero_en_web {
                    self.salir_de_la_pagina();
                    self.puntero_en_web = false;
                }
            },
            WindowEvent::MouseInput { state, button, .. } => self.boton_raton(*state, *button),
            WindowEvent::MouseWheel { delta, .. } => {
                if self.sobre_web() {
                    let (x, y) = match delta {
                        MouseScrollDelta::LineDelta(x, y) => {
                            (*x as f64 * 76.0, *y as f64 * 76.0)
                        },
                        MouseScrollDelta::PixelDelta(p) => (p.x, p.y),
                    };
                    if self.mods.control_key() {
                        if y != 0.0 {
                            return Some(Accion::Zoom(if y > 0.0 { 1.1 } else { 1.0 / 1.1 }));
                        }
                    } else {
                        let punto = self.punto_web(self.puntero);
                        self.enviar(InputEvent::Wheel(WheelEvent::new(
                            WheelDelta {
                                x,
                                y,
                                z: 0.0,
                                mode: WheelMode::DeltaPixel,
                            },
                            punto.into(),
                            teclado::modificadores(self.mods),
                        )));
                    }
                }
            },
            WindowEvent::Touch(toque) => {
                if self.sobre_web() {
                    let tipo = match toque.phase {
                        TouchPhase::Started => TouchEventType::Down,
                        TouchPhase::Moved => TouchEventType::Move,
                        TouchPhase::Ended => TouchEventType::Up,
                        TouchPhase::Cancelled => TouchEventType::Cancel,
                    };
                    let punto = self.punto_web(toque.location);
                    self.enviar(InputEvent::Touch(TouchEvent::new(
                        tipo,
                        TouchId(toque.id as i32),
                        punto.into(),
                        TouchPointerType::Touch,
                    )));
                }
            },
            WindowEvent::DroppedFile(ruta) => {
                if let Ok(url) = Url::from_file_path(ruta) {
                    return Some(Accion::Abrir {
                        url,
                        en_nueva: true,
                    });
                }
            },
            _ => {},
        }
        None
    }

    // ----- Captura del ratón (ver el módulo `raton`) -----

    pub fn captura(&self) -> bool {
        self.captura
    }

    /// Sujeta o suelta el puntero según lo que haya pedido la página.
    pub fn revisar_captura(&mut self) {
        let duena = self.delegado.captura.borrow().duena();
        let quiere = duena.is_some_and(|(vista, _)| {
            self.con_foco && self.sobre_web() && self.vista_activa() == Some(vista)
        });
        if quiere == self.captura {
            return;
        }
        self.captura = quiere;
        if quiere {
            // Con el puntero oculto, queda fijo en el centro de la ventana.
            if let Err(error) = self.ventana.set_cursor_grab(CursorGrabMode::Confined) {
                log::warn!("No se ha podido sujetar el puntero: {error}");
            }
            self.ventana.set_cursor_visible(false);
            self.estado
                .avisar("La página está usando el ratón. Pulsa Esc para recuperarlo.");
        } else {
            self.quitar_captura(false);
            let _ = self.ventana.set_cursor_grab(CursorGrabMode::None);
            let _ = self.ventana.set_cursor_position(self.puntero);
            self.ventana.set_cursor_visible(true);
            // El puntero vuelve a estar a la vista, y la página tiene que saber dónde.
            let punto = self.punto_web(self.puntero);
            self.enviar(InputEvent::MouseMove(MouseMoveEvent::new(punto.into())));
        }
        self.ventana.request_redraw();
    }

    fn vista_activa(&self) -> Option<WebViewId> {
        self.pestana().vista.as_ref().map(|vista| vista.id())
    }

    /// Quita el ratón a la página que lo tenga y se lo dice.
    fn quitar_captura(&mut self, usuario: bool) {
        let duena = self.delegado.captura.borrow_mut().quitar(usuario);
        if let Some((id, turno)) = duena
            && let Some(vista) = self
                .pestanas
                .iter()
                .filter_map(|pestana| pestana.vista.as_ref())
                .find(|vista| vista.id() == id)
        {
            vista.notify_pointer_lock_lost(turno);
        }
    }

    /// Lo que se ha movido el ratón de verdad, aunque el puntero esté sujeto.
    pub fn mover_capturado(&mut self, (x, y): (f64, f64)) {
        if !self.captura {
            return;
        }
        self.ultimo_uso = Instant::now();
        let escala = self.ventana.scale_factor() * self.pestana().zoom as f64;
        let (duena, (x, y)) = {
            let mut captura = self.delegado.captura.borrow_mut();
            (captura.duena(), captura.mover(x / escala, y / escala))
        };
        let Some((_, lock)) = duena.filter(|_| (x, y) != (0, 0)) else {
            return;
        };
        let punto = self.punto_web(self.puntero);
        self.enviar(InputEvent::MouseMove(MouseMoveEvent::new_locked(
            punto.into(),
            LockedMovement { lock, x, y },
        )));
    }

    /// Dice si el evento termina aquí.
    fn evento_capturado(&mut self, evento: &WindowEvent) -> bool {
        match evento {
            // El movimiento llega por `mover_capturado`.
            WindowEvent::CursorMoved { .. } => true,
            WindowEvent::KeyboardInput { event, .. }
                if event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                if event.state == ElementState::Pressed {
                    self.quitar_captura(true);
                    self.revisar_captura();
                }
                true
            },
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                // Solo las teclas de función siguen siendo del navegador: en un juego es
                // fácil pulsar Ctrl y W a la vez, y se cerraría la pestaña.
                if matches!(event.logical_key, Key::Named(NamedKey::F11)) {
                    return false;
                }
                self.enviar(InputEvent::Keyboard(teclado::evento(event, self.mods)));
                true
            },
            WindowEvent::CursorLeft { .. } => true,
            WindowEvent::Focused(_) => {
                self.revisar_captura();
                false
            },
            _ => false,
        }
    }

    // ----- Mandos de juego -----

    pub fn mando(&mut self, suceso: &GamepadEvent) {
        if matches!(suceso, GamepadEvent::Updated(..)) {
            if !self.con_foco {
                return;
            }
            self.ultimo_uso = Instant::now();
            self.ajustar_ritmo();
        }
        self.enviar(InputEvent::Gamepad(suceso.clone()));
    }

    fn salir_de_la_pagina(&self) {
        self.enviar(InputEvent::MouseLeftViewport(MouseLeftViewportEvent {
            focus_moving_to_another_iframe: false,
        }));
    }

    /// El usuario acaba de actuar sobre la página activa.
    fn anotar_gesto(&self) {
        let gesto = self.pestana().vista.as_ref().map(|v| (v.id(), Instant::now()));
        self.delegado.gesto.set(gesto);
    }

    fn boton_raton(&mut self, estado: ElementState, boton: MouseButton) {
        let pulsado = estado == ElementState::Pressed;
        let dentro = self.sobre_web();
        let menu_abierto = self
            .pestana()
            .pendientes
            .iter()
            .any(|p| matches!(p, Pendiente::Control(EmbedderControl::ContextMenu(_))));
        if pulsado && (dentro || menu_abierto) {
            self.anotar_gesto();
        }
        if pulsado {
            self.teclado_en_web = dentro;
            self.estado.ocultar_ayuda_actual();
        }
        if !(dentro || (!pulsado && self.boton_en_web)) {
            return;
        }
        let boton = match boton {
            MouseButton::Left => BotonServo::Primary,
            MouseButton::Right => BotonServo::Secondary,
            MouseButton::Middle => BotonServo::Auxiliary,
            // Los botones laterales navegan por el historial.
            MouseButton::Back | MouseButton::Forward => {
                if pulsado && let Some(vista) = &self.pestana().vista {
                    if boton == MouseButton::Back {
                        vista.go_back(1);
                    } else {
                        vista.go_forward(1);
                    }
                }
                return;
            },
            MouseButton::Other(n) => BotonServo::Other(n),
        };
        self.boton_en_web = pulsado;
        let accion = if pulsado {
            self.egui.egui_ctx.memory_mut(|m| m.stop_text_input());
            MouseButtonAction::Down
        } else {
            MouseButtonAction::Up
        };
        let punto = self.punto_web(self.puntero);
        self.enviar(InputEvent::MouseButton(MouseButtonEvent::new(
            accion,
            boton,
            punto.into(),
        )));
    }

    fn ime(&mut self, ime: &Ime) {
        let composicion = |state, data: &str| {
            InputEvent::Ime(ImeEvent::Composition(CompositionEvent {
                state,
                data: data.to_owned(),
            }))
        };
        match ime {
            // El vacío solo anuncia que viene el texto definitivo, o que se ha cancelado.
            Ime::Preedit(texto, _) if !texto.is_empty() => {
                if !self.componiendo {
                    self.enviar(composicion(CompositionState::Start, ""));
                    self.componiendo = true;
                }
                self.enviar(composicion(CompositionState::Update, texto));
            },
            Ime::Commit(texto) => {
                if !self.componiendo {
                    self.enviar(composicion(CompositionState::Start, ""));
                }
                self.enviar(composicion(CompositionState::End, texto));
                self.componiendo = false;
            },
            Ime::Disabled if self.componiendo => {
                self.enviar(composicion(CompositionState::End, ""));
                self.componiendo = false;
            },
            _ => {},
        }
    }
}

/// Lado o esquina que toca un punto a menos de `grosor` del límite de la ventana.
fn borde(punto: (f64, f64), tamano: (f64, f64), grosor: f64) -> Option<ResizeDirection> {
    let (x, y) = punto;
    let (ancho, alto) = tamano;
    if x < 0.0 || y < 0.0 || x > ancho || y > alto {
        return None;
    }
    // Las esquinas agarran desde más lejos: son más difíciles de acertar.
    let esquina = grosor * 2.5;
    let toca = x < grosor || y < grosor || x >= ancho - grosor || y >= alto - grosor;
    if !toca {
        return None;
    }
    let (oeste, este) = (x < esquina, x >= ancho - esquina);
    let (norte, sur) = (y < esquina, y >= alto - esquina);
    Some(match (norte, sur, oeste, este) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (true, _, _, true) => ResizeDirection::NorthEast,
        (_, true, true, _) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::North,
        (_, true, ..) => ResizeDirection::South,
        (_, _, true, _) => ResizeDirection::West,
        _ => ResizeDirection::East,
    })
}

fn cursor_de_borde(lado: ResizeDirection) -> egui::CursorIcon {
    use egui::CursorIcon;
    match lado {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_bordes_cambian_el_tamano() {
        let en = |x, y| borde((x, y), (800.0, 600.0), 5.0);
        assert_eq!(en(2.0, 300.0), Some(ResizeDirection::West));
        assert_eq!(en(798.0, 300.0), Some(ResizeDirection::East));
        assert_eq!(en(400.0, 598.0), Some(ResizeDirection::South));
        assert_eq!(en(10.0, 1.0), Some(ResizeDirection::NorthWest));
        assert_eq!(en(797.0, 592.0), Some(ResizeDirection::SouthEast));
        assert_eq!(en(400.0, 300.0), None);
        assert_eq!(en(-3.0, 300.0), None);
    }
}

impl Drop for Ventana {
    fn drop(&mut self) {
        // Primero las páginas, mientras el contexto gráfico sigue activo.
        let _ = self.lienzo_ventana.make_current();
        self.delegado.avisos.borrow_mut().clear();
        self.pestanas.clear();
        self.egui.destroy();
    }
}
