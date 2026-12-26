//! Estado de una pestaña.

use std::collections::VecDeque;
use std::time::Instant;

use servo::{AuthenticationRequest, EmbedderControl, PermissionRequest, WebView};

/// Qué muestra la pestaña. Todo salvo `Web` lo dibuja la propia interfaz.
#[derive(Clone, PartialEq)]
pub enum Contenido {
    Web,
    Inicio,
    Historial,
    Marcadores,
    Descargas,
    Ajustes,
    /// Código fuente de una página.
    Codigo(std::sync::Arc<str>),
    /// La página dejó de funcionar.
    Fallo(String),
    /// La web solo existe sin cifrar: su dirección.
    SinCifrar(String),
}

impl Contenido {
    pub fn titulo(&self) -> &'static str {
        match self {
            Contenido::Web => "",
            Contenido::Inicio => "Nueva pestaña",
            Contenido::Historial => "Historial",
            Contenido::Marcadores => "Marcadores",
            Contenido::Descargas => "Descargas",
            Contenido::Ajustes => "Ajustes",
            Contenido::Codigo(_) => "Código de la página",
            Contenido::Fallo(_) => "Algo salió mal",
            Contenido::SinCifrar(_) => "Conexión sin cifrar",
        }
    }

    pub fn direccion(&self) -> &'static str {
        match self {
            Contenido::Historial => "rustnav://historial",
            Contenido::Marcadores => "rustnav://marcadores",
            Contenido::Descargas => "rustnav://descargas",
            Contenido::Ajustes => "rustnav://ajustes",
            Contenido::Codigo(_) => "rustnav://codigo",
            _ => "",
        }
    }
}

/// Algo que la página está esperando que el usuario responda.
pub enum Pendiente {
    Control(EmbedderControl),
    Permiso {
        peticion: PermissionRequest,
        sitio: String,
        /// Con qué clave se recuerda la decisión, si se puede.
        clave: Option<String>,
    },
    Autenticacion {
        peticion: AuthenticationRequest,
        usuario: String,
        clave: String,
    },
}

pub struct Pestana {
    pub id: u64,
    /// Sin vista: pestaña interna, o web aún sin cargar o suspendida.
    pub vista: Option<WebView>,
    pub contenido: Contenido,
    pub url: String,
    pub titulo: String,
    pub icono: Option<crate::ui::sitios::IconoSitio>,
    pub cargando: bool,
    pub zoom: f32,
    pub bloqueados: u32,
    /// El usuario canceló cuando la página quiso imprimirse: para insistir hace falta un clic.
    pub no_quiso_imprimir: bool,
    /// Dominios que el escudo paró en esta página y cuántas veces.
    pub dominios_bloqueados: Vec<(String, u32)>,
    pub fijada: bool,
    /// Enlace bajo el cursor.
    pub estado: Option<String>,
    pub ultima_vez: Instant,
    pub pendientes: VecDeque<Pendiente>,
    /// La pestaña empezó en la página de inicio: «atrás» puede volver a ella.
    pub desde_inicio: bool,
    /// La abrió un clic en otra página: si solo sirve para descargar, el usuario lo ha pedido.
    pub abierta_con_clic: bool,
    /// Cuándo dejó de funcionar la página por última vez.
    pub ultimo_fallo: Option<Instant>,
}

impl Pestana {
    pub fn nueva(id: u64, zoom: f32) -> Self {
        Self {
            id,
            vista: None,
            contenido: Contenido::Inicio,
            url: String::new(),
            titulo: String::new(),
            icono: None,
            cargando: false,
            zoom,
            bloqueados: 0,
            no_quiso_imprimir: false,
            dominios_bloqueados: Vec::new(),
            fijada: false,
            estado: None,
            ultima_vez: Instant::now(),
            pendientes: VecDeque::new(),
            desde_inicio: false,
            abierta_con_clic: false,
            ultimo_fallo: None,
        }
    }

    pub fn anotar_bloqueo(&mut self, dominio: String) {
        self.bloqueados += 1;
        match self.dominios_bloqueados.iter_mut().find(|(d, _)| *d == dominio) {
            Some((_, veces)) => *veces += 1,
            None => self.dominios_bloqueados.push((dominio, 1)),
        }
    }

    pub fn olvidar_bloqueos(&mut self) {
        self.bloqueados = 0;
        self.dominios_bloqueados.clear();
    }

    pub fn titulo_visible(&self) -> String {
        if self.contenido != Contenido::Web {
            return self.contenido.titulo().to_owned();
        }
        if !self.titulo.is_empty() {
            self.titulo.clone()
        } else if !self.url.is_empty() {
            self.url.clone()
        } else {
            "Nueva pestaña".into()
        }
    }

    pub fn direccion_visible(&self) -> String {
        match &self.contenido {
            Contenido::Web | Contenido::Fallo(_) => crate::direccion::legible(&self.url),
            Contenido::SinCifrar(original) => crate::direccion::legible(original),
            otra => otra.direccion().to_owned(),
        }
    }

    pub fn puede_volver(&self) -> bool {
        match self.contenido {
            Contenido::Web => {
                self.desde_inicio || self.vista.as_ref().is_some_and(|v| v.can_go_back())
            },
            Contenido::Inicio => false,
            // Las páginas internas abiertas sobre una web pueden volver a ella.
            _ => !self.url.is_empty(),
        }
    }

    pub fn puede_avanzar(&self) -> bool {
        match self.contenido {
            Contenido::Web => self.vista.as_ref().is_some_and(|v| v.can_go_forward()),
            Contenido::Inicio => !self.url.is_empty(),
            _ => false,
        }
    }
}
