/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/encrypted-media/#mediakeysystemaccess-interface>.
//!
//! La página pregunta por un sistema de protección y unos formatos. Solo hay uno, PlayReady,
//! y el trabajo lo hace Windows (`medios::claves`) fuera del hilo de la página.

use std::path::PathBuf;
use std::sync::Arc;

use dom_struct::dom_struct;
use js::context::JSContext;
use js::realm::CurrentRealm;
use medios::claves::{self, Acceso, Capacidad, Configuracion, Hilo, Requisito};
use script_bindings::reflector::{Reflector, reflect_dom_object};
use servo_config::opts;
use servo_url::ImmutableOrigin;

use crate::dom::RootedPromise;
use crate::dom::bindings::codegen::Bindings::WindowBinding::WindowMethods;
use crate::dom::bindings::codegen::Bindings::MediaKeySystemAccessBinding::{
    MediaKeySystemAccessMethods, MediaKeySystemConfiguration, MediaKeySystemMediaCapability,
    MediaKeysRequirement,
};
use crate::dom::bindings::error::Error;
use crate::dom::bindings::refcounted::TrustedPromise;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::str::DOMString;
use crate::dom::document::permissions_policy::Feature;
use crate::dom::globalscope::GlobalScope;
use crate::dom::mediakeys::MediaKeys;
use crate::dom::promise::Promise;

#[dom_struct]
pub(crate) struct MediaKeySystemAccess {
    reflector_: Reflector,
    sistema: String,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    configuracion: Configuracion,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    acceso: Arc<Acceso>,
    #[ignore_malloc_size_of = "Windows"]
    #[no_trace]
    hilo: Hilo,
}

/// Hace `trabajo` en `hilo` y, al terminar, `despues` en el de la página.
pub(crate) fn en_segundo_plano<T: Send + 'static>(
    global: &GlobalScope,
    hilo: &Hilo,
    promesa: &RootedPromise,
    trabajo: impl FnOnce() -> T + Send + 'static,
    despues: impl FnOnce(&mut JSContext, &RootedPromise, T) + Send + 'static,
) {
    let promesa = TrustedPromise::new(promesa);
    let tareas = global
        .task_manager()
        .media_element_task_source()
        .to_sendable();
    hilo.hacer(move || {
        let resultado = trabajo();
        tareas.queue(task!(contenido_protegido: move |cx| {
            let promesa = promesa.root(cx);
            despues(cx, &promesa, resultado);
        }));
    });
}

fn leer(pedida: &MediaKeySystemConfiguration) -> Configuracion {
    let requisito = |requisito| match requisito {
        MediaKeysRequirement::Required => Requisito::Obligatorio,
        MediaKeysRequirement::Optional => Requisito::Opcional,
        MediaKeysRequirement::Not_allowed => Requisito::Prohibido,
    };
    let capacidades = |lista: &[MediaKeySystemMediaCapability]| {
        lista
            .iter()
            .map(|una| Capacidad {
                tipo: una.contentType.to_string(),
                robustez: una.robustness.to_string(),
                cifrado: una.encryptionScheme.as_ref().map(ToString::to_string),
            })
            .collect()
    };
    let textos = |lista: &[DOMString]| lista.iter().map(ToString::to_string).collect();
    Configuracion {
        etiqueta: pedida.label.to_string(),
        datos: textos(&pedida.initDataTypes),
        audio: capacidades(&pedida.audioCapabilities),
        video: capacidades(&pedida.videoCapabilities),
        identificador: requisito(pedida.distinctiveIdentifier),
        guardado: requisito(pedida.persistentState),
        sesiones: pedida
            .sessionTypes
            .as_ref()
            .map(|sesiones| textos(sesiones))
            .unwrap_or_default(),
    }
}

fn escribir(concedida: &Configuracion) -> MediaKeySystemConfiguration {
    let requisito = |requisito| match requisito {
        Requisito::Obligatorio => MediaKeysRequirement::Required,
        Requisito::Opcional => MediaKeysRequirement::Optional,
        Requisito::Prohibido => MediaKeysRequirement::Not_allowed,
    };
    let capacidades = |lista: &[Capacidad]| {
        lista
            .iter()
            .map(|una| MediaKeySystemMediaCapability {
                contentType: una.tipo.as_str().into(),
                robustness: una.robustez.as_str().into(),
                encryptionScheme: una.cifrado.as_deref().map(DOMString::from),
            })
            .collect()
    };
    let textos = |lista: &[String]| lista.iter().map(|uno| uno.as_str().into()).collect();
    MediaKeySystemConfiguration {
        label: concedida.etiqueta.as_str().into(),
        initDataTypes: textos(&concedida.datos),
        audioCapabilities: capacidades(&concedida.audio),
        videoCapabilities: capacidades(&concedida.video),
        distinctiveIdentifier: requisito(concedida.identificador),
        persistentState: requisito(concedida.guardado),
        sessionTypes: Some(textos(&concedida.sesiones)),
    }
}

/// Dónde guarda PlayReady lo de un sitio. Cada uno tiene su carpeta y, con ella, su propio
/// identificador: dos webs no pueden saber que hablan con el mismo equipo.
fn carpeta(origen: &ImmutableOrigin) -> Option<PathBuf> {
    let ImmutableOrigin::Tuple(esquema, servidor, puerto) = origen else {
        return None;
    };
    let nombre: String = format!("{esquema}%{servidor}%{puerto}")
        .chars()
        .map(|letra| match letra {
            'a'..='z' | '0'..='9' | '.' | '-' | '_' | '%' => letra,
            _ => '+',
        })
        .collect();
    let base = match &opts::get().config_dir {
        Some(perfil) => perfil.join("claves"),
        // En una ventana privada nada queda guardado: `MediaKeys` la borra al terminar.
        None => std::env::temp_dir().join(format!("rustnav-claves-{}", std::process::id())),
    };
    Some(base.join(nombre))
}

impl MediaKeySystemAccess {
    /// <https://w3c.github.io/encrypted-media/#dom-navigator-requestmediakeysystemaccess>
    pub(crate) fn pedir(
        cx: &mut CurrentRealm,
        global: &GlobalScope,
        sistema: DOMString,
        pedidas: Vec<MediaKeySystemConfiguration>,
    ) -> RootedPromise {
        let promesa = Promise::new_in_realm(cx);
        let documento = global.as_window().Document();
        // Paso 1.
        if !documento
            .permissions_policy()
            .allows(Feature::EncryptedMedia, documento.origin().immutable())
        {
            promesa.reject_error(
                cx,
                Error::Security(Some("\"encrypted-media\" is not allowed here".to_owned())),
            );
            return promesa;
        }
        // Pasos 2 y 3.
        if sistema.is_empty() || pedidas.is_empty() {
            promesa.reject_error(
                cx,
                Error::Type(c"A key system and a configuration are required".to_owned()),
            );
            return promesa;
        }
        let sistema = sistema.to_string();
        let no_admitido = || Error::NotSupported(Some("Unsupported key system or formats".into()));
        if !claves::conocido(&sistema) {
            promesa.reject_error(cx, no_admitido());
            return promesa;
        }
        // Paso 6.
        let pedidas = pedidas.iter().map(leer).collect();
        let hilo = Hilo::nuevo();
        let del_acceso = hilo.clone();
        en_segundo_plano(
            global,
            &hilo,
            &promesa,
            move || (claves::elegir(&sistema, pedidas), sistema),
            move |cx, promesa, (elegida, sistema)| {
                let Some((acceso, configuracion)) = elegida else {
                    promesa.reject_error(cx, no_admitido());
                    return;
                };
                let acceso = MediaKeySystemAccess {
                    reflector_: Reflector::new(),
                    sistema,
                    configuracion,
                    acceso: Arc::new(acceso),
                    hilo: del_acceso,
                };
                let acceso = reflect_dom_object(cx, Box::new(acceso), &*promesa.global());
                promesa.resolve_native(cx, &acceso);
            },
        );
        promesa
    }
}

impl MediaKeySystemAccessMethods<crate::DomTypeHolder> for MediaKeySystemAccess {
    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysystemaccess-keysystem>
    fn KeySystem(&self) -> DOMString {
        self.sistema.as_str().into()
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysystemaccess-getconfiguration>
    fn GetConfiguration(&self) -> MediaKeySystemConfiguration {
        escribir(&self.configuracion)
    }

    /// <https://w3c.github.io/encrypted-media/#dom-mediakeysystemaccess-createmediakeys>
    fn CreateMediaKeys(&self, cx: &mut CurrentRealm) -> RootedPromise {
        let promesa = Promise::new_in_realm(cx);
        let global = self.global();
        let Some(carpeta) = carpeta(global.origin().immutable()) else {
            promesa.reject_error(cx, Error::NotAllowed(None));
            return promesa;
        };
        let borrar = opts::get().config_dir.is_none().then(|| carpeta.clone());
        let acceso = self.acceso.clone();
        let hilo = self.hilo.clone();
        en_segundo_plano(
            &global,
            &self.hilo,
            &promesa,
            move || acceso.claves(&carpeta),
            move |cx, promesa, creadas| match creadas {
                Ok(creadas) => {
                    let claves = MediaKeys::new(cx, &promesa.global(), creadas, hilo, borrar);
                    promesa.resolve_native(cx, &claves);
                },
                Err(error) => {
                    warn!("No se ha podido preparar el contenido protegido: {error}");
                    promesa.reject_error(cx, Error::NotSupported(None));
                },
            },
        );
        promesa
    }
}
