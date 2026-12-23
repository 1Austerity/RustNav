//! Contenido protegido (DRM) con PlayReady, el sistema que trae Windows.
//!
//! La página pide la clave a su servidor y se la da al módulo de Windows, que descifra
//! dentro de su propio proceso protegido. RustNav no ve ni las claves ni el contenido
//! descifrado: solo lleva los mensajes de un lado a otro. Son las piezas que Windows
//! publica para que un navegador ofrezca <https://w3c.github.io/encrypted-media/>.

use std::mem::ManuallyDrop;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::sync::mpsc::{Sender, channel};

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::{
    CABSTR, CAPROPVARIANT, PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Variant::{
    VARENUM, VT_BSTR, VT_UI4, VT_UNKNOWN, VT_VARIANT, VT_VECTOR,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PSCreateMemoryPropertyStore};
use windows::core::{BSTR, GUID, IUnknown, Interface, Result, implement};

use crate::{Libre, fabrica};

/// Los nombres por los que las páginas piden PlayReady. Falta el nivel 3000 (descifrado en la
/// tarjeta gráfica), que no se ha probado.
const SISTEMAS: [&str; 2] = [
    "com.microsoft.playready",
    "com.microsoft.playready.recommendation",
];

pub fn conocido(sistema: &str) -> bool {
    SISTEMAS.contains(&sistema)
}

/// Los avisos de una sesión. Llegan desde hilos de Windows.
pub trait OyenteClaves: Send + Sync {
    fn mensaje(&self, motivo: Motivo, datos: Vec<u8>);
    fn estados(&self);
}

/// Los avisos de un reproductor que se encuentra contenido cifrado.
pub trait OyenteCifrado: Send + Sync {
    fn cifrado(&self, tipo: String, datos: Vec<u8>);
    fn espera_clave(&self);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motivo {
    Peticion,
    Renovacion,
    Liberacion,
    Individualizacion,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EstadoClave {
    Utilizable,
    Caducada,
    Liberada,
    SalidaRestringida,
    SalidaReducida,
    Pendiente,
    Fallo,
}

/// Una propiedad de las que describen lo que se pide. Las cadenas y los objetos que
/// lleva dentro se copian al guardarla, y los originales se sueltan aquí.
struct Valor(PROPVARIANT);

impl Valor {
    fn nuevo(tipo: VARENUM, dato: PROPVARIANT_0_0_0) -> Self {
        Self(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: tipo,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: dato,
                }),
            },
        })
    }

    fn texto(texto: &str) -> Self {
        Self::nuevo(VT_BSTR, PROPVARIANT_0_0_0 {
            bstrVal: ManuallyDrop::new(BSTR::from(texto)),
        })
    }

    fn numero(numero: u32) -> Self {
        Self::nuevo(VT_UI4, PROPVARIANT_0_0_0 { ulVal: numero })
    }
}

const fn clave(grupo: u128, numero: u32) -> PROPERTYKEY {
    PROPERTYKEY {
        fmtid: GUID::from_u128(grupo),
        pid: numero,
    }
}

// Los `MF_EME_*` de mfmediaengine.h, que la librería de Rust no trae.
const TIPOS_DE_DATOS: PROPERTYKEY = clave(0x497d231b_4eb9_4df0_b474_b9afeb0adf38, 3);
const IDENTIFICADOR: PROPERTYKEY = clave(0x7dc9c4a5_12be_497e_8bff_9b60b2dc5845, 4);
const GUARDADO: PROPERTYKEY = clave(0x5d4df6ae_9af1_4e3d_955b_0e4bd22fedf0, 5);
const SONIDO: PROPERTYKEY = clave(0x980fbb84_297d_4ea7_895f_bcf28a462881, 6);
const IMAGEN: PROPERTYKEY = clave(0xb172f83d_30dd_4c10_8006_ed53da4d3bdb, 7);
const ROBUSTEZ: PROPERTYKEY = clave(0x9d3d2b9e_7023_4944_a8f5_ecca52a46990, 3);
const TIPO: PROPERTYKEY = clave(0x289fb1fc_d9c4_4cc7_b2be_972b0e9b283a, 4);
const CARPETA: PROPERTYKEY = clave(0xf795841e_99f9_44d7_afc0_d309c04c94ab, 4);
const CARPETA_PRIVADA: PROPERTYKEY = clave(0xec305fd9_039f_4ac8_98da_e7921e006a90, 3);

fn almacen() -> Result<IPropertyStore> {
    let mut puntero = std::ptr::null_mut();
    // SAFETY: si la llamada va bien, el puntero es un `IPropertyStore` que ya es nuestro.
    unsafe {
        PSCreateMemoryPropertyStore(&IPropertyStore::IID, &mut puntero)?;
        Ok(IPropertyStore::from_raw(puntero))
    }
}

/// Un formato que la página quiere reproducir cifrado.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Capacidad {
    pub tipo: String,
    pub robustez: String,
    /// `None` si a la página le da igual.
    pub cifrado: Option<String>,
}

impl Capacidad {
    /// El tipo tal como lo entiende Windows, o `None` si no se va a poder.
    fn tipo_limpio(&self) -> Option<String> {
        let nivel = self.robustez.parse::<u32>();
        if !(self.robustez.is_empty() || nivel.is_ok_and(|nivel| nivel < 3000)) {
            return None;
        }
        if self.cifrado.as_deref().is_some_and(|cifrado| cifrado != "cenc") {
            return None;
        }
        crate::limpiar_tipo(&self.tipo, true)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Requisito {
    Obligatorio,
    #[default]
    Opcional,
    Prohibido,
}

/// Lo que pide la página en cada opción, y lo que se le concede.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Configuracion {
    pub etiqueta: String,
    pub datos: Vec<String>,
    pub audio: Vec<Capacidad>,
    pub video: Vec<Capacidad>,
    pub identificador: Requisito,
    pub guardado: Requisito,
    pub sesiones: Vec<String>,
}

/// La primera de las configuraciones pedidas que se puede cumplir.
/// <https://w3c.github.io/encrypted-media/#get-supported-configuration>
///
/// Tarda: la primera vez Windows carga el módulo de PlayReady.
pub fn elegir(sistema: &str, pedidas: Vec<Configuracion>) -> Option<(Acceso, Configuracion)> {
    if !conocido(sistema) {
        return None;
    }
    pedidas.into_iter().find_map(|pedida| {
        let posible = reducir(pedida, |tipo, robustez| {
            Acceso::admite(sistema, tipo, robustez)
        })?;
        match Acceso::crear(sistema, &posible.audio, &posible.video) {
            Ok(acceso) => Some((acceso, posible)),
            Err(error) => {
                log::debug!("PlayReady no admite {posible:?}: {error}");
                None
            },
        }
    })
}

/// Deja de cada opción lo que se admite, o `None` si le falta algo imprescindible.
fn reducir(
    mut pedida: Configuracion,
    admite: impl Fn(&str, &str) -> bool,
) -> Option<Configuracion> {
    if !pedida.datos.is_empty() {
        pedida.datos.retain(|tipo| tipo == "cenc");
        if pedida.datos.is_empty() {
            return None;
        }
    }
    // PlayReady identifica al equipo y guarda ese identificador: sin eso no funciona.
    if pedida.identificador == Requisito::Prohibido || pedida.guardado == Requisito::Prohibido {
        return None;
    }
    pedida.identificador = Requisito::Obligatorio;
    pedida.guardado = Requisito::Obligatorio;
    if pedida.sesiones.iter().any(|sesion| sesion != "temporary") {
        return None;
    }
    pedida.sesiones = vec!["temporary".to_owned()];
    if pedida.audio.is_empty() && pedida.video.is_empty() {
        return None;
    }
    for (clase, lista) in [("audio/", &mut pedida.audio), ("video/", &mut pedida.video)] {
        if lista.is_empty() {
            continue;
        }
        lista.retain(|una| {
            una.tipo_limpio()
                .is_some_and(|tipo| tipo.starts_with(clase) && admite(&tipo, &una.robustez))
        });
        if lista.is_empty() {
            return None;
        }
    }
    Some(pedida)
}

/// Para lo que Windows tarda en hacer: la primera petición de un sitio, varios segundos.
/// Todo va en orden, y el hilo acaba cuando ya nadie puede pedirle nada.
#[derive(Clone)]
pub struct Hilo(Sender<Box<dyn FnOnce() + Send>>);

impl Hilo {
    pub fn nuevo() -> Self {
        let (enviar, recibir) = channel::<Box<dyn FnOnce() + Send>>();
        let hilo = std::thread::Builder::new()
            .name("claves".into())
            .spawn(move || recibir.into_iter().for_each(|tarea| tarea()));
        if let Err(error) = hilo {
            log::warn!("No se ha podido atender el contenido protegido: {error}");
        }
        Self(enviar)
    }

    pub fn hacer(&self, tarea: impl FnOnce() + Send + 'static) {
        let _ = self.0.send(Box::new(tarea));
    }
}

/// El permiso para usar PlayReady con unos formatos concretos.
pub struct Acceso(Libre<IMFMediaKeySystemAccess>);

impl Acceso {
    fn admite(sistema: &str, tipo: &str, robustez: &str) -> bool {
        let una = [Capacidad {
            tipo: tipo.to_owned(),
            robustez: robustez.to_owned(),
            cifrado: None,
        }];
        let (audio, video): (&[_], &[_]) = if tipo.starts_with("audio/") {
            (&una, &[])
        } else {
            (&[], &una)
        };
        Self::crear(sistema, audio, video).is_ok()
    }

    fn crear(sistema: &str, audio: &[Capacidad], video: &[Capacidad]) -> Result<Self> {
        // SAFETY: los vectores apuntan a `cenc` y a `capacidades`, que siguen vivos cuando
        // `SetValue` se queda con una copia. Van en `ManuallyDrop` porque lo que señalan no
        // es suyo: así nadie lo suelta dos veces.
        unsafe {
            let pedido = almacen()?;
            for (pista, lista) in [(&SONIDO, audio), (&IMAGEN, video)] {
                if lista.is_empty() {
                    continue;
                }
                let mut capacidades = lista
                    .iter()
                    .map(|una| {
                        let tipo = una.tipo_limpio().unwrap_or_default();
                        let formato = almacen()?;
                        formato.SetValue(&TIPO, &Valor::texto(&tipo).0)?;
                        formato.SetValue(&ROBUSTEZ, &Valor::texto(&una.robustez).0)?;
                        let formato: IUnknown = formato.cast()?;
                        Ok(Valor::nuevo(VT_UNKNOWN, PROPVARIANT_0_0_0 {
                            punkVal: ManuallyDrop::new(Some(formato)),
                        })
                        .0)
                    })
                    .collect::<Result<Vec<PROPVARIANT>>>()?;
                let vector = ManuallyDrop::new(Valor::nuevo(
                    VARENUM(VT_VECTOR.0 | VT_VARIANT.0),
                    PROPVARIANT_0_0_0 {
                        capropvar: CAPROPVARIANT {
                            cElems: capacidades.len() as u32,
                            pElems: capacidades.as_mut_ptr(),
                        },
                    },
                ));
                pedido.SetValue(pista, &vector.0)?;
            }
            let mut cenc = BSTR::from("cenc");
            let datos = ManuallyDrop::new(Valor::nuevo(
                VARENUM(VT_VECTOR.0 | VT_BSTR.0),
                PROPVARIANT_0_0_0 {
                    cabstr: CABSTR {
                        cElems: 1,
                        pElems: &mut cenc,
                    },
                },
            ));
            pedido.SetValue(&TIPOS_DE_DATOS, &datos.0)?;
            let obligatorio = MF_MEDIAKEYS_REQUIREMENT_REQUIRED.0 as u32;
            pedido.SetValue(&IDENTIFICADOR, &Valor::numero(obligatorio).0)?;
            pedido.SetValue(&GUARDADO, &Valor::numero(obligatorio).0)?;
            fabrica()?
                .cast::<IMFMediaEngineClassFactory3>()?
                .CreateMediaKeySystemAccess(&BSTR::from(sistema), &[Some(pedido)])
                .map(|acceso| Self(Libre(acceso)))
        }
    }

    /// `carpeta` guarda el identificador y las licencias: tiene que ser una por sitio,
    /// para que dos páginas no puedan saber que se trata del mismo equipo.
    pub fn claves(&self, carpeta: &Path) -> Result<Claves> {
        // PlayReady falla a veces (E_INVALIDARG) si dos hilos preparan a la vez la misma carpeta,
        // que es lo que pasa al abrir varias pestañas del mismo sitio.
        static DE_UNA_EN_UNA: Mutex<()> = Mutex::new(());
        let _turno = DE_UNA_EN_UNA.lock().unwrap_or_else(PoisonError::into_inner);
        std::fs::create_dir_all(carpeta)?;
        let ruta = carpeta.to_string_lossy();
        unsafe {
            let opciones = almacen()?;
            opciones.SetValue(&CARPETA, &Valor::texto(&ruta).0)?;
            opciones.SetValue(&CARPETA_PRIVADA, &Valor::texto(&ruta).0)?;
            self.0
                .0
                .CreateMediaKeys(&opciones)
                .map(|claves| Claves(Libre(claves)))
        }
    }
}

/// Un `MediaKeys`.
pub struct Claves(Libre<IMFMediaKeys2>);

impl Claves {
    pub(crate) fn objeto(&self) -> &IMFMediaKeys2 {
        &self.0.0
    }

    pub fn sesion(&self, oyente: Arc<dyn OyenteClaves>) -> Result<Sesion> {
        let avisos: IMFMediaKeySessionNotify2 = AvisosSesion(oyente).into();
        unsafe {
            self.0
                .0
                .CreateSession2(MF_MEDIAKEYSESSION_TYPE_TEMPORARY, &avisos)
                .map(|sesion| Sesion(Libre(sesion)))
        }
    }

    pub fn certificado(&self, datos: &[u8]) -> Result<()> {
        unsafe { self.0.0.SetServerCertificate(Some(datos)) }
    }
}

impl Drop for Claves {
    fn drop(&mut self) {
        let _ = unsafe { self.0.0.Shutdown() };
    }
}

#[implement(IMFMediaKeySessionNotify2)]
struct AvisosSesion(Arc<dyn OyenteClaves>);

impl AvisosSesion {
    fn mensaje(&self, motivo: Motivo, datos: *const u8, largo: u32) {
        if !datos.is_null() {
            // SAFETY: Windows garantiza `largo` bytes mientras dura la llamada.
            let datos = unsafe { std::slice::from_raw_parts(datos, largo as usize) };
            self.0.mensaje(motivo, datos.to_vec());
        }
    }
}

impl IMFMediaKeySessionNotify_Impl for AvisosSesion_Impl {
    fn KeyMessage(&self, _: &BSTR, datos: *const u8, largo: u32) {
        self.mensaje(Motivo::Peticion, datos, largo);
    }
    fn KeyAdded(&self) {}
    fn KeyError(&self, codigo: u16, sistema: u32) {
        log::warn!("Fallo de una clave de contenido protegido: {codigo} ({sistema:08x})");
    }
}

impl IMFMediaKeySessionNotify2_Impl for AvisosSesion_Impl {
    fn KeyMessage2(
        &self,
        tipo: MF_MEDIAKEYSESSION_MESSAGETYPE,
        _: &BSTR,
        datos: *const u8,
        largo: u32,
    ) {
        let motivo = match tipo {
            MF_MEDIAKEYSESSION_MESSAGETYPE_LICENSE_RENEWAL => Motivo::Renovacion,
            MF_MEDIAKEYSESSION_MESSAGETYPE_LICENSE_RELEASE => Motivo::Liberacion,
            MF_MEDIAKEYSESSION_MESSAGETYPE_INDIVIDUALIZATION_REQUEST => Motivo::Individualizacion,
            _ => Motivo::Peticion,
        };
        self.mensaje(motivo, datos, largo);
    }
    fn KeyStatusChange(&self) {
        self.0.estados();
    }
}

/// Un `MediaKeySession`.
pub struct Sesion(Libre<IMFMediaKeySession2>);

impl Sesion {
    pub fn pedir(&self, tipo: &str, datos: &[u8]) -> Result<()> {
        unsafe { self.0.0.GenerateRequest(&BSTR::from(tipo), datos) }
    }

    pub fn actualizar(&self, respuesta: &[u8]) -> Result<()> {
        unsafe { self.0.0.Update(respuesta) }
    }

    pub fn nombre(&self) -> String {
        unsafe { self.0.0.SessionId() }
            .map(|nombre| nombre.to_string())
            .unwrap_or_default()
    }

    /// En milisegundos desde 1970; `NaN` si no caduca.
    pub fn caducidad(&self) -> f64 {
        unsafe { self.0.0.Expiration() }.unwrap_or(f64::NAN)
    }

    pub fn estados(&self) -> Vec<(Vec<u8>, EstadoClave)> {
        let (mut lista, mut cuantas) = (std::ptr::null_mut(), 0);
        // SAFETY: si va bien, `lista` tiene `cuantas` claves y hay que soltarla.
        unsafe {
            if self.0.0.get_KeyStatuses(&mut lista, &mut cuantas).is_err() || lista.is_null() {
                return Vec::new();
            }
            let claves = std::slice::from_raw_parts(lista, cuantas as usize)
                .iter()
                .filter(|una| !una.pbKeyId.is_null())
                .map(|una| {
                    let nombre = std::slice::from_raw_parts(una.pbKeyId, una.cbKeyId as usize);
                    (en_orden_de_cenc(nombre), estado(una.eMediaKeyStatus))
                })
                .collect();
            CoTaskMemFree(Some(lista as *const _));
            claves
        }
    }

    pub fn cerrar(&self) -> Result<()> {
        unsafe { self.0.0.Close() }
    }
}

impl Drop for Sesion {
    fn drop(&mut self) {
        let _ = unsafe { self.0.0.Shutdown() };
    }
}

/// PlayReady escribe los nombres de las claves como GUID de Windows, con los tres primeros
/// campos del revés; las páginas los esperan como están en el vídeo.
fn en_orden_de_cenc(nombre: &[u8]) -> Vec<u8> {
    let mut nombre = nombre.to_vec();
    if nombre.len() == 16 {
        nombre[..4].reverse();
        nombre[4..6].reverse();
        nombre[6..8].reverse();
    }
    nombre
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nombres_de_claves() {
        let guid = [4, 3, 2, 1, 6, 5, 8, 7, 9, 10, 11, 12, 13, 14, 15, 16];
        assert_eq!(en_orden_de_cenc(&guid), (1..=16).collect::<Vec<u8>>());
        assert_eq!(en_orden_de_cenc(&[1, 2]), [1, 2]);
    }

    fn pedida(audio: &[(&str, &str)], video: &[(&str, &str)]) -> Configuracion {
        let lista = |pares: &[(&str, &str)]| {
            pares
                .iter()
                .map(|(tipo, robustez)| Capacidad {
                    tipo: tipo.to_string(),
                    robustez: robustez.to_string(),
                    cifrado: None,
                })
                .collect()
        };
        Configuracion {
            audio: lista(audio),
            video: lista(video),
            ..Default::default()
        }
    }

    const AAC: &str = "audio/mp4; codecs=\"mp4a.40.2\"";
    const AVC: &str = "video/mp4; codecs=\"avc1.42E01E\"";

    #[test]
    fn se_queda_con_lo_que_puede() {
        let bien = reducir(
            pedida(&[(AAC, "SW_SECURE_CRYPTO"), (AAC, "2000")], &[(AVC, "3000"), (AVC, "")]),
            |_, _| true,
        )
        .unwrap();
        assert_eq!(bien.audio.len(), 1);
        assert_eq!(bien.audio[0].robustez, "2000");
        assert_eq!(bien.video[0].robustez, "");
        assert_eq!(bien.identificador, Requisito::Obligatorio);
        assert_eq!(bien.sesiones, ["temporary"]);
    }

    #[test]
    fn rechaza_lo_imposible() {
        let todo = |_: &str, _: &str| true;
        assert!(reducir(pedida(&[], &[]), todo).is_none());
        assert!(reducir(pedida(&[(AAC, "3000")], &[]), todo).is_none());
        assert!(reducir(pedida(&[(AVC, "")], &[]), todo).is_none());
        assert!(reducir(pedida(&[(AAC, "")], &[]), |_, _| false).is_none());
        // Si pide imagen y no se puede, no vale con el sonido.
        assert!(reducir(pedida(&[(AAC, "")], &[(AVC, "3000")]), todo).is_none());
        for cambio in [
            |c: &mut Configuracion| c.datos = vec!["webm".into()],
            |c: &mut Configuracion| c.identificador = Requisito::Prohibido,
            |c: &mut Configuracion| c.guardado = Requisito::Prohibido,
            |c: &mut Configuracion| c.sesiones = vec!["persistent-license".into()],
            |c: &mut Configuracion| c.audio[0].cifrado = Some("cbcs".into()),
        ] {
            let mut una = pedida(&[(AAC, "")], &[]);
            cambio(&mut una);
            assert!(reducir(una, todo).is_none());
        }
    }

    #[test]
    fn solo_playready() {
        assert!(elegir("com.widevine.alpha", vec![pedida(&[(AAC, "")], &[])]).is_none());
    }
}

fn estado(estado: MF_MEDIAKEY_STATUS) -> EstadoClave {
    match estado {
        MF_MEDIAKEY_STATUS_USABLE => EstadoClave::Utilizable,
        MF_MEDIAKEY_STATUS_EXPIRED => EstadoClave::Caducada,
        MF_MEDIAKEY_STATUS_RELEASED => EstadoClave::Liberada,
        MF_MEDIAKEY_STATUS_OUTPUT_DOWNSCALED => EstadoClave::SalidaReducida,
        MF_MEDIAKEY_STATUS_OUTPUT_NOT_ALLOWED | MF_MEDIAKEY_STATUS_OUTPUT_RESTRICTED => {
            EstadoClave::SalidaRestringida
        },
        MF_MEDIAKEY_STATUS_STATUS_PENDING => EstadoClave::Pendiente,
        _ => EstadoClave::Fallo,
    }
}
