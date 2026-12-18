/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/media-capabilities/>.

use dom_struct::dom_struct;
use js::context::JSContext;
use js::realm::CurrentRealm;
use script_bindings::reflector::{Reflector, reflect_dom_object};

use crate::dom::RootedPromise;
use crate::dom::bindings::codegen::Bindings::MediaCapabilitiesBinding::{
    MediaCapabilitiesDecodingInfo, MediaCapabilitiesMethods, MediaDecodingConfiguration,
    MediaDecodingType,
};
use crate::dom::bindings::error::Error;
use crate::dom::bindings::root::DomRoot;
use crate::dom::globalscope::GlobalScope;
use crate::dom::promise::Promise;

#[dom_struct]
pub(crate) struct MediaCapabilities {
    reflector_: Reflector,
}

impl MediaCapabilities {
    pub(crate) fn new(cx: &mut JSContext, global: &GlobalScope) -> DomRoot<MediaCapabilities> {
        let capabilities = MediaCapabilities {
            reflector_: Reflector::new(),
        };
        reflect_dom_object(cx, Box::new(capabilities), global)
    }
}

impl MediaCapabilitiesMethods<crate::DomTypeHolder> for MediaCapabilities {
    /// <https://w3c.github.io/media-capabilities/#dom-mediacapabilities-decodinginfo>
    fn DecodingInfo(
        &self,
        cx: &mut CurrentRealm,
        configuration: &MediaDecodingConfiguration,
    ) -> RootedPromise {
        let promise = Promise::new_in_realm(cx);
        if configuration.video.is_none() && configuration.audio.is_none() {
            promise.reject_error(
                cx,
                Error::Type(c"Either \"video\" or \"audio\" is required".to_owned()),
            );
            return promise;
        }
        let admitted = |content_type: &str| match configuration.type_ {
            MediaDecodingType::File => medios::admite(content_type).is_some(),
            MediaDecodingType::Media_source => medios::admite_fragmentos(content_type),
            MediaDecodingType::Webrtc => false,
        };
        let video = configuration.video.as_ref().is_none_or(|video| {
            // No se sabe mostrar en HDR.
            admitted(&video.contentType.str()) && &*video.transferFunction.str() == "srgb"
        });
        let audio = configuration
            .audio
            .as_ref()
            .is_none_or(|audio| admitted(&audio.contentType.str()));
        // Por encima de 4K a 60 imágenes por segundo no es seguro que vaya fluido.
        let light = configuration.video.as_ref().is_none_or(|video| {
            video.width as f64 * video.height as f64 * *video.framerate <= 3840. * 2160. * 61.
        });
        let supported = video && audio;
        promise.resolve_native(
            cx,
            &MediaCapabilitiesDecodingInfo {
                supported,
                smooth: supported && light,
                powerEfficient: supported && light,
            },
        );
        promise
    }
}
