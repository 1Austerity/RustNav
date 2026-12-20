//! Puente entre Servo y la interfaz. Los avisos del motor se encolan y la ventana
//! los procesa después, para no modificar el estado mientras Servo está trabajando.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use euclid::Scale;
use servo::{
    AllowOrDenyRequest, AuthenticationRequest, CreateNewWebViewRequest, EmbedderControl,
    EmbedderControlId, GamepadDelegate, GamepadHapticEffectRequest,
    GamepadHapticEffectRequestType, GamepadHapticEffectType, LoadStatus, MediaSessionEvent, NavigationRequest, Notification,
    OffscreenRenderingContext, UserContentManager,
    PermissionRequest, RenderingContext, ServoDelegate, WebResourceLoad, WebResourceResponse,
    WebView, WebViewDelegate, WebViewId,
};
use url::Url;
use winit::window::Window;

use crate::{bloqueador, descargas, direccion};

pub enum Aviso {
    Titulo(WebViewId),
    Url(WebViewId),
    Carga(WebViewId, LoadStatus),
    Icono(WebViewId),
    Estado(WebViewId, Option<String>),
    Cerrada(WebViewId),
    Nueva(WebView),
    Control(WebViewId, EmbedderControl),
    OcultarControl(EmbedderControlId),
    Permiso(WebViewId, PermissionRequest),
    Autenticacion(WebViewId, AuthenticationRequest),
    PantallaCompleta(bool),
    Fallo(WebViewId, String),
    Notificacion(Notification),
    Descargar(Url),
    Bloqueado(WebViewId, String),
    EmergenteBloqueada,
    DescargaBloqueada,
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
    pub bloquear_emergentes: Cell<bool>,
    pub sin_escudo: RefCell<Vec<String>>,
    /// Último clic o tecla del usuario y la página que lo recibió; cada gesto
    /// autoriza una sola acción de esa misma página.
    pub gesto: Cell<Option<(WebViewId, Instant)>>,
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

    fn consumir_gesto(&self, vista: WebViewId) -> bool {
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
        self.avisar(Aviso::Fallo(vista.id(), motivo));
    }

    fn request_create_new(&self, padre: WebView, peticion: CreateNewWebViewRequest) {
        if !self.consumir_gesto(padre.id()) && self.bloquear_emergentes.get() {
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
        self.avisar(Aviso::Nueva(vista));
    }

    fn request_navigation(&self, vista: WebView, navegacion: NavigationRequest) {
        // Una página de internet no puede llevar al usuario a sus archivos.
        let desde_internet = vista
            .url()
            .is_some_and(|u| matches!(u.scheme(), "http" | "https"));
        if desde_internet && navegacion.url.scheme() == "file" {
            navegacion.deny();
        } else if descargas::parece_descarga(&navegacion.url) {
            // Sin un gesto del usuario sería una descarga forzada.
            self.avisar(if self.consumir_gesto(vista.id()) {
                Aviso::Descargar(navegacion.url.clone())
            } else {
                Aviso::DescargaBloqueada
            });
            navegacion.deny();
        } else {
            navegacion.allow();
        }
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
        let url = carga.request().url.clone().into_url();
        let Some(dominio) = url.host_str().filter(|h| bloqueador::esta_bloqueado(h)) else {
            return;
        };
        let exento = vista
            .url()
            .and_then(|u| direccion::sitio(u.as_str()))
            .is_some_and(|s| self.sin_escudo.borrow().contains(&s));
        if !exento {
            let dominio = dominio.to_owned();
            carga.intercept(WebResourceResponse::new(url)).cancel();
            self.avisar(Aviso::Bloqueado(vista.id(), dominio));
        }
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
