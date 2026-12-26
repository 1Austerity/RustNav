//! Puente entre Servo y la interfaz. Los avisos del motor se encolan y la ventana
//! los procesa después, para no modificar el estado mientras Servo está trabajando.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use euclid::Scale;
use http::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
use servo::{
    AllowOrDenyRequest, AuthenticationRequest, CreateNewWebViewRequest, Download, EmbedderControl,
    EmbedderControlId, GamepadDelegate, GamepadHapticEffectRequest,
    GamepadHapticEffectRequestType, GamepadHapticEffectType, LoadStatus, MediaSessionEvent, NavigationRequest, Notification,
    OffscreenRenderingContext, UserContentManager,
    PermissionRequest, PipelineId, PointerLockId, PrintLayout, RenderingContext, ServoDelegate, WebResourceLoad, WebResourceResponse,
    WebView, WebViewDelegate, WebViewId,
};
use url::Url;
use winit::window::Window;

use crate::bloqueador::Bloqueador;
use crate::direccion;
use crate::raton::Captura;

pub enum Aviso {
    Titulo(WebViewId),
    Url(WebViewId),
    Carga(WebViewId, LoadStatus),
    Icono(WebViewId),
    Estado(WebViewId, Option<String>),
    Cerrada(WebViewId),
    /// Una página abre otra pestaña; dice si fue con un clic del usuario.
    Nueva(WebView, bool),
    Control(WebViewId, EmbedderControl),
    OcultarControl(EmbedderControlId),
    Permiso(WebViewId, PermissionRequest),
    Autenticacion(WebViewId, AuthenticationRequest),
    PantallaCompleta(bool),
    Fallo(WebViewId, String),
    Notificacion(Notification),
    Descarga(WebViewId, Download),
    /// Un documento de la página llama a `window.print()`.
    Imprimir(WebViewId, PipelineId),
    HojasRepartidas(WebViewId, PrintLayout),
    Bloqueado(WebViewId, String),
    EmergenteBloqueada,
}

/// Margen para considerar que una acción de la página la provocó el usuario.
const VIGENCIA_DEL_GESTO: Duration = Duration::from_secs(5);

/// Un delegado por ventana.
pub struct Delegado {
    pub avisos: RefCell<Vec<Aviso>>,
    pub ventana: Rc<Window>,
    pub lienzo: Rc<OffscreenRenderingContext>,
    pub contenidos: Rc<UserContentManager>,
    pub bloquear: Cell<bool>,
    pub bloqueador: Rc<Bloqueador>,
    pub bloquear_emergentes: Cell<bool>,
    pub sin_escudo: RefCell<Vec<String>>,
    /// Último clic o tecla del usuario y la página que lo recibió; cada gesto
    /// autoriza una sola acción de esa misma página.
    pub gesto: Cell<Option<(WebViewId, Instant)>>,
    pub captura: RefCell<Captura>,
    /// Última vez que avanzó un vídeo o una canción en cada página.
    pub reproduciendo: RefCell<Vec<(WebViewId, Instant)>>,
}

impl Delegado {
    /// La página está reproduciendo algo ahora mismo.
    pub fn reproduce(&self, vista: WebViewId) -> bool {
        self.reproduciendo
            .borrow()
            .iter()
            .any(|(id, t)| *id == vista && t.elapsed() < Duration::from_secs(2))
    }

    pub fn consumir_gesto(&self, vista: WebViewId) -> bool {
        let gesto = self.gesto.take();
        match gesto {
            Some((origen, t)) if origen == vista => t.elapsed() < VIGENCIA_DEL_GESTO,
            _ => {
                // Una página no puede gastar el gesto hecho en otra.
                self.gesto.set(gesto);
                false
            },
        }
    }

    fn avisar(&self, aviso: Aviso) {
        self.avisos.borrow_mut().push(aviso);
        self.ventana.request_redraw();
    }
}

impl WebViewDelegate for Delegado {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.ventana.request_redraw();
    }

    fn request_print(&self, vista: WebView, documento: PipelineId) {
        self.avisar(Aviso::Imprimir(vista.id(), documento));
    }

    fn notify_print_layout_ready(&self, vista: WebView, reparto: PrintLayout) {
        self.avisar(Aviso::HojasRepartidas(vista.id(), reparto));
    }

    fn notify_page_title_changed(&self, vista: WebView, _: Option<String>) {
        self.avisar(Aviso::Titulo(vista.id()));
    }

    fn notify_url_changed(&self, vista: WebView, _: Url) {
        self.avisar(Aviso::Url(vista.id()));
    }

    fn notify_history_changed(&self, vista: WebView, _: Vec<Url>, _: usize) {
        self.avisar(Aviso::Url(vista.id()));
    }

    fn notify_load_status_changed(&self, vista: WebView, estado: LoadStatus) {
        // El clic que abrió esta página no autoriza nada de lo que ella haga.
        if matches!(estado, LoadStatus::Started)
            && self.gesto.get().is_some_and(|(origen, _)| origen == vista.id())
        {
            self.gesto.set(None);
        }
        if matches!(estado, LoadStatus::Started) {
            self.captura.borrow_mut().olvidar(vista.id());
        }
        self.avisar(Aviso::Carga(vista.id(), estado));
    }

    fn notify_favicon_changed(&self, vista: WebView) {
        self.avisar(Aviso::Icono(vista.id()));
    }

    fn notify_status_text_changed(&self, vista: WebView, texto: Option<String>) {
        self.avisar(Aviso::Estado(vista.id(), texto));
    }

    fn notify_cursor_changed(&self, _: WebView, _: servo::Cursor) {
        self.ventana.request_redraw();
    }

    fn request_pointer_lock(&self, vista: WebView, gesto: bool) -> Option<PointerLockId> {
        // Una pestaña que no se ve no puede quitárselo a la que sí.
        if !vista.focused() {
            return None;
        }
        // Otro marco de la página podía tenerlo ya, y ha de saber que lo pierde.
        let anterior = self.captura.borrow().duena();
        let turno = self.captura.borrow_mut().pedir(vista.id(), gesto)?;
        if let Some((_, anterior)) = anterior.filter(|(duena, _)| *duena == vista.id()) {
            vista.notify_pointer_lock_lost(anterior);
        }
        self.ventana.request_redraw();
        Some(turno)
    }

    fn notify_pointer_lock_released(&self, vista: WebView, turno: PointerLockId) {
        self.captura.borrow_mut().soltar(vista.id(), turno);
        self.ventana.request_redraw();
    }

    fn notify_media_session_event(&self, vista: WebView, suceso: MediaSessionEvent) {
        if let MediaSessionEvent::SetPositionState(_) = suceso {
            let mut lista = self.reproduciendo.borrow_mut();
            lista.retain(|(id, t)| *id != vista.id() && t.elapsed() < Duration::from_secs(2));
            lista.push((vista.id(), Instant::now()));
        }
    }

    fn notify_closed(&self, vista: WebView) {
        self.avisar(Aviso::Cerrada(vista.id()));
    }

    fn notify_fullscreen_state_changed(&self, _: WebView, completa: bool) {
        self.avisar(Aviso::PantallaCompleta(completa));
    }

    /// Los errores de las páginas, para diagnosticar: se ven con `RUST_LOG=pagina=debug`.
    fn show_console_message(&self, _: WebView, nivel: servo::ConsoleLogLevel, mensaje: String) {
        log::debug!(target: "pagina", "{nivel:?}: {mensaje}");
    }

    fn notify_crashed(&self, vista: WebView, motivo: String, _: Option<String>) {
        self.captura.borrow_mut().olvidar(vista.id());
        self.avisar(Aviso::Fallo(vista.id(), motivo));
    }

    fn request_create_new(&self, padre: WebView, peticion: CreateNewWebViewRequest) {
        let con_clic = self.consumir_gesto(padre.id());
        if !con_clic && self.bloquear_emergentes.get() {
            // Al soltar la petición sin responder, el motor no abre la ventana.
            self.avisar(Aviso::EmergenteBloqueada);
            return;
        }
        let vista = peticion
            .builder(self.lienzo.clone() as Rc<dyn RenderingContext>)
            .hidpi_scale_factor(Scale::new(self.ventana.scale_factor() as f32))
            .user_content_manager(self.contenidos.clone())
            .delegate(padre.delegate())
            .gamepad_delegate(padre.gamepad_delegate())
            .build();
        self.avisar(Aviso::Nueva(vista, con_clic));
    }

    fn request_navigation(&self, vista: WebView, navegacion: NavigationRequest) {
        // Una página de internet no puede llevar al usuario a sus archivos.
        let desde_internet = vista
            .url()
            .is_some_and(|u| matches!(u.scheme(), "http" | "https"));
        if desde_internet && navegacion.url.scheme() == "file" {
            navegacion.deny();
        } else {
            navegacion.allow();
        }
    }

    fn request_download(&self, vista: WebView, descarga: Download) {
        self.avisar(Aviso::Descarga(vista.id(), descarga));
    }

    fn show_embedder_control(&self, vista: WebView, control: EmbedderControl) {
        self.avisar(Aviso::Control(vista.id(), control));
    }

    fn hide_embedder_control(&self, _: WebView, id: EmbedderControlId) {
        self.avisar(Aviso::OcultarControl(id));
    }

    fn request_permission(&self, vista: WebView, peticion: PermissionRequest) {
        self.avisar(Aviso::Permiso(vista.id(), peticion));
    }

    fn request_authentication(&self, vista: WebView, peticion: AuthenticationRequest) {
        self.avisar(Aviso::Autenticacion(vista.id(), peticion));
    }

    fn request_unload(&self, _: WebView, peticion: AllowOrDenyRequest) {
        peticion.allow();
    }

    fn show_notification(&self, _: WebView, notificacion: Notification) {
        self.avisar(Aviso::Notificacion(notificacion));
    }

    fn load_web_resource(&self, vista: WebView, carga: WebResourceLoad) {
        if !self.bloquear.get() || carga.request().is_for_main_frame {
            return;
        }
        let peticion = carga.request();
        let url = peticion.url.clone().into_url();
        let Some(dominio) = url.host_str().map(str::to_owned) else {
            return;
        };
        let pagina = vista.url();
        // Quien pide es a veces un marco; si la página oculta quién es, se toma la principal.
        let origen = peticion.referrer_url.as_ref().map(|u| u.as_str());
        let origen = origen.or(pagina.as_ref().map(|u| u.as_str())).unwrap_or_default();
        let tipo = peticion.destination.as_str();
        if !self.bloqueador.bloquea(url.as_str(), &dominio, origen, tipo, peticion.method.as_str()) {
            return;
        }
        let exento = pagina
            .and_then(|u| direccion::sitio(u.as_str()))
            .is_some_and(|s| self.sin_escudo.borrow().contains(&s));
        if exento {
            return;
        }
        if matches!(tipo, "iframe" | "frame") {
            // Vacío: con un error, el hueco del anuncio enseñaría la página de «no se puede abrir».
            let mut cabeceras = HeaderMap::new();
            cabeceras.insert(CONTENT_TYPE, HeaderValue::from_static("text/html"));
            carga.intercept(WebResourceResponse::new(url).headers(cabeceras)).finish();
        } else {
            carga.intercept(WebResourceResponse::new(url)).cancel();
        }
        self.avisar(Aviso::Bloqueado(vista.id(), dominio));
    }
}

/// Avisos globales del motor (no ligados a una pestaña).
pub struct DelegadoMotor {
    pub permitir_herramientas: Cell<bool>,
}

impl ServoDelegate for DelegadoMotor {
    fn request_devtools_connection(&self, peticion: AllowOrDenyRequest) {
        if self.permitir_herramientas.get() {
            peticion.allow();
        } else {
            peticion.deny();
        }
    }
}

/// La vibración de los mandos.
impl GamepadDelegate for Delegado {
    fn handle_haptic_effect_request(&self, peticion: GamepadHapticEffectRequest) {
        let mando = peticion.gamepad_index();
        let efecto = match peticion.request_type() {
            GamepadHapticEffectRequestType::Stop => None,
            GamepadHapticEffectRequestType::Play(GamepadHapticEffectType::DualRumble(efecto)) => {
                Some(efecto.clone())
            },
        };
        let Some(efecto) = efecto else {
            medios::mandos::vibrar(mando, 0.0, 0.0);
            peticion.succeeded();
            return;
        };
        let hilo = std::thread::Builder::new().name("vibrar".into()).spawn(move || {
            // Windows vibra hasta que se le dice que pare. El estándar limita a 5 segundos.
            let esperar = |ms: f64| {
                std::thread::sleep(Duration::from_millis(ms.clamp(0.0, 5_000.0) as u64));
            };
            esperar(efecto.start_delay);
            if medios::mandos::vibrar(mando, efecto.strong_magnitude, efecto.weak_magnitude) {
                esperar(efecto.duration);
                medios::mandos::vibrar(mando, 0.0, 0.0);
                peticion.succeeded();
            }
        });
        if let Err(error) = hilo {
            log::warn!("El mando no ha podido vibrar: {error}");
        }
    }
}
