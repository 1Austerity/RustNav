/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use dom_struct::dom_struct;
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::reflect_dom_object;
use servo_media::streams::MediaStreamType;
use servo_media::streams::registry::MediaStreamId;

use crate::dom::bindings::codegen::Bindings::MediaStreamTrackBinding::{
    MediaStreamTrackMethods, MediaStreamTrackState,
};
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::bindings::str::DOMString;
use crate::dom::canvascapturemediastreamtrack::CanvasCaptureMediaStreamTrack;
use crate::dom::eventtarget::EventTarget;
use crate::dom::globalscope::GlobalScope;
use crate::dom::mediarecorder::MediaRecorder;

#[dom_struct]
pub(crate) struct MediaStreamTrack {
    eventtarget: EventTarget,
    /// De dónde sale lo que lleva la pista. Sus copias comparten origen.
    #[no_trace]
    id: MediaStreamId,
    #[no_trace]
    ty: MediaStreamType,
    /// Cambio local de Oxido: el identificador que ve la página.
    #[no_trace]
    public_id: MediaStreamId,
    /// Cambio local de Oxido: lo consulta también el hilo del sonido.
    #[no_trace]
    #[conditional_malloc_size_of]
    is_enabled: Arc<AtomicBool>,
    /// Cambio local de Oxido.
    is_ended: Cell<bool>,
    /// Cambio local de Oxido: los que la están grabando.
    recorders: DomRefCell<Vec<Dom<MediaRecorder>>>,
}

impl MediaStreamTrack {
    pub(crate) fn new_inherited(id: MediaStreamId, ty: MediaStreamType) -> MediaStreamTrack {
        MediaStreamTrack {
            eventtarget: EventTarget::new_inherited(),
            id,
            ty,
            public_id: id,
            is_enabled: Arc::new(AtomicBool::new(true)),
            is_ended: Cell::new(false),
            recorders: Default::default(),
        }
    }

    pub(crate) fn new(
        cx: &mut js::context::JSContext,
        global: &GlobalScope,
        id: MediaStreamId,
        ty: MediaStreamType,
    ) -> DomRoot<MediaStreamTrack> {
        reflect_dom_object(
            cx,
            Box::new(MediaStreamTrack::new_inherited(id, ty)),
            global,
        )
    }

    pub(crate) fn id(&self) -> MediaStreamId {
        self.id
    }

    pub(crate) fn ty(&self) -> MediaStreamType {
        self.ty
    }

    pub(crate) fn is_ended(&self) -> bool {
        self.is_ended.get()
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.is_enabled.load(Ordering::Relaxed)
    }

    pub(crate) fn enabled_flag(&self) -> Arc<AtomicBool> {
        self.is_enabled.clone()
    }

    pub(crate) fn add_recorder(&self, recorder: &MediaRecorder) {
        self.recorders.borrow_mut().push(Dom::from_ref(recorder));
    }

    pub(crate) fn remove_recorder(&self, recorder: &MediaRecorder) {
        self.recorders
            .borrow_mut()
            .retain(|other| **other != *recorder);
    }

    pub(crate) fn recorders(&self) -> Vec<DomRoot<MediaRecorder>> {
        self.recorders
            .borrow()
            .iter()
            .map(|recorder| DomRoot::from_ref(&**recorder))
            .collect()
    }
}

impl MediaStreamTrackMethods<crate::DomTypeHolder> for MediaStreamTrack {
    /// <https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-kind>
    fn Kind(&self) -> DOMString {
        match self.ty {
            MediaStreamType::Video => DOMString::from_static("video"),
            MediaStreamType::Audio => DOMString::from_static("audio"),
        }
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-id>
    fn Id(&self) -> DOMString {
        self.public_id.id().to_string().into()
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-clone>
    fn Clone(&self, cx: &mut js::context::JSContext) -> DomRoot<MediaStreamTrack> {
        // Cambio local de Oxido: la copia tiene su propio identificador y su propio estado.
        let copy = match self.downcast::<CanvasCaptureMediaStreamTrack>() {
            Some(track) => DomRoot::upcast(track.duplicate(cx)),
            None => {
                let mut copy = MediaStreamTrack::new_inherited(self.id, self.ty);
                copy.public_id = MediaStreamId::new();
                reflect_dom_object(cx, Box::new(copy), &*self.global())
            },
        };
        copy.SetEnabled(self.Enabled());
        copy.is_ended.set(self.is_ended.get());
        copy
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-label>
    fn Label(&self) -> DOMString {
        DOMString::new()
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-enabled>
    fn Enabled(&self) -> bool {
        self.is_enabled()
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-enabled>
    fn SetEnabled(&self, is_enabled: bool) {
        self.is_enabled.store(is_enabled, Ordering::Relaxed);
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-muted>
    fn Muted(&self) -> bool {
        false
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-readystate>
    fn ReadyState(&self) -> MediaStreamTrackState {
        if self.is_ended.get() {
            MediaStreamTrackState::Ended
        } else {
            MediaStreamTrackState::Live
        }
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-stop>
    fn Stop(&self) {
        if !self.is_ended.replace(true) {
            for recorder in self.recorders() {
                recorder.track_ended();
            }
        }
    }

    // https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-onmute
    event_handler!(mute, GetOnmute, SetOnmute);

    // https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-onunmute
    event_handler!(unmute, GetOnunmute, SetOnunmute);

    // https://w3c.github.io/mediacapture-main/#dom-mediastreamtrack-onended
    event_handler!(ended, GetOnended, SetOnended);
}
