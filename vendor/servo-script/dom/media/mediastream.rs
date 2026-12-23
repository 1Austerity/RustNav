/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use dom_struct::dom_struct;
use js::rust::HandleObject;
use script_bindings::cell::{DomRefCell, Ref};
use script_bindings::reflector::reflect_dom_object_with_proto;
use servo_media::streams::MediaStreamType;
use servo_media::streams::registry::MediaStreamId;

use crate::dom::bindings::codegen::Bindings::MediaStreamBinding::MediaStreamMethods;
use crate::dom::bindings::codegen::Bindings::MediaStreamTrackBinding::MediaStreamTrackMethods;
use crate::dom::bindings::error::Fallible;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::bindings::str::DOMString;
use crate::dom::eventtarget::EventTarget;
use crate::dom::globalscope::GlobalScope;
use crate::dom::media::mediarecorder::MediaRecorder;
use crate::dom::media::mediastreamtrack::MediaStreamTrack;
use crate::dom::window::Window;

#[dom_struct]
pub(crate) struct MediaStream {
    eventtarget: EventTarget,
    tracks: DomRefCell<Vec<Dom<MediaStreamTrack>>>,
    /// Cambio local de Oxido.
    #[no_trace]
    id: MediaStreamId,
    /// Cambio local de Oxido: los que lo están grabando.
    recorders: DomRefCell<Vec<Dom<MediaRecorder>>>,
}

impl MediaStream {
    pub(crate) fn new_inherited() -> MediaStream {
        MediaStream {
            eventtarget: EventTarget::new_inherited(),
            tracks: DomRefCell::new(vec![]),
            id: MediaStreamId::new(),
            recorders: Default::default(),
        }
    }

    pub(crate) fn new(
        cx: &mut js::context::JSContext,
        global: &GlobalScope,
    ) -> DomRoot<MediaStream> {
        Self::new_with_proto(cx, global, None)
    }

    fn new_with_proto(
        cx: &mut js::context::JSContext,
        global: &GlobalScope,
        proto: Option<HandleObject>,
    ) -> DomRoot<MediaStream> {
        reflect_dom_object_with_proto(cx, Box::new(MediaStream::new_inherited()), global, proto)
    }

    pub(crate) fn new_single(
        cx: &mut js::context::JSContext,
        global: &GlobalScope,
        id: MediaStreamId,
        ty: MediaStreamType,
    ) -> DomRoot<MediaStream> {
        let this = Self::new(cx, global);
        let track = MediaStreamTrack::new(cx, global, id, ty);
        this.AddTrack(&track);
        this
    }

    pub(crate) fn get_tracks(&self) -> Ref<'_, [Dom<MediaStreamTrack>]> {
        Ref::map(self.tracks.borrow(), |tracks| &**tracks)
    }

    pub(crate) fn add_track(&self, track: &MediaStreamTrack) {
        self.tracks.borrow_mut().push(Dom::from_ref(track))
    }

    pub(crate) fn add_recorder(&self, recorder: &MediaRecorder) {
        self.recorders.borrow_mut().push(Dom::from_ref(recorder));
    }

    pub(crate) fn remove_recorder(&self, recorder: &MediaRecorder) {
        self.recorders
            .borrow_mut()
            .retain(|other| **other != *recorder);
    }

    fn notify_recorders(&self) {
        for recorder in &*self.recorders.borrow() {
            recorder.stream_changed();
        }
    }
}

impl MediaStreamMethods<crate::DomTypeHolder> for MediaStream {
    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-constructor>
    fn Constructor(
        cx: &mut js::context::JSContext,
        global: &Window,
        proto: Option<HandleObject>,
    ) -> Fallible<DomRoot<MediaStream>> {
        Ok(MediaStream::new_with_proto(cx, &global.global(), proto))
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-constructor>
    fn Constructor_(
        cx: &mut js::context::JSContext,
        _: &Window,
        proto: Option<HandleObject>,
        stream: &MediaStream,
    ) -> Fallible<DomRoot<MediaStream>> {
        Ok(stream.clone_with_proto(cx, proto, false))
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-constructor>
    fn Constructor__(
        cx: &mut js::context::JSContext,
        global: &Window,
        proto: Option<HandleObject>,
        tracks: Vec<DomRoot<MediaStreamTrack>>,
    ) -> Fallible<DomRoot<MediaStream>> {
        let new = MediaStream::new_with_proto(cx, &global.global(), proto);
        for track in tracks {
            // this is quadratic, but shouldn't matter much
            // if this becomes a problem we can use a hash map
            new.AddTrack(&track)
        }
        Ok(new)
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-gettracks>
    fn GetTracks(&self) -> Vec<DomRoot<MediaStreamTrack>> {
        self.tracks
            .borrow()
            .iter()
            .map(|x| DomRoot::from_ref(&**x))
            .collect()
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-getaudiotracks>
    fn GetAudioTracks(&self) -> Vec<DomRoot<MediaStreamTrack>> {
        self.tracks
            .borrow()
            .iter()
            .filter(|x| x.ty() == MediaStreamType::Audio)
            .map(|x| DomRoot::from_ref(&**x))
            .collect()
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-getvideotracks>
    fn GetVideoTracks(&self) -> Vec<DomRoot<MediaStreamTrack>> {
        self.tracks
            .borrow()
            .iter()
            .filter(|x| x.ty() == MediaStreamType::Video)
            .map(|x| DomRoot::from_ref(&**x))
            .collect()
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-gettrackbyid>
    fn GetTrackById(&self, id: DOMString) -> Option<DomRoot<MediaStreamTrack>> {
        self.tracks
            .borrow()
            .iter()
            .find(|x| x.Id() == id)
            .map(|x| DomRoot::from_ref(&**x))
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-addtrack>
    fn AddTrack(&self, track: &MediaStreamTrack) {
        let existing = self.tracks.borrow().iter().any(|x| x == &track);

        if existing {
            return;
        }
        self.add_track(track);
        self.notify_recorders();
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-removetrack>
    fn RemoveTrack(&self, track: &MediaStreamTrack) {
        let before = self.tracks.borrow().len();
        self.tracks.borrow_mut().retain(|x| *x != track);
        if self.tracks.borrow().len() != before {
            self.notify_recorders();
        }
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-id>
    fn Id(&self) -> DOMString {
        self.id.id().to_string().into()
    }

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-active>
    fn Active(&self) -> bool {
        self.tracks.borrow().iter().any(|track| !track.is_ended())
    }

    // https://w3c.github.io/mediacapture-main/#dom-mediastream-onaddtrack
    event_handler!(addtrack, GetOnaddtrack, SetOnaddtrack);

    // https://w3c.github.io/mediacapture-main/#dom-mediastream-onremovetrack
    event_handler!(removetrack, GetOnremovetrack, SetOnremovetrack);

    /// <https://w3c.github.io/mediacapture-main/#dom-mediastream-clone>
    fn Clone(&self, cx: &mut js::context::JSContext) -> DomRoot<MediaStream> {
        self.clone_with_proto(cx, None, true)
    }
}

impl MediaStream {
    fn clone_with_proto(
        &self,
        cx: &mut js::context::JSContext,
        proto: Option<HandleObject>,
        is_copy: bool,
    ) -> DomRoot<MediaStream> {
        let new = MediaStream::new_with_proto(cx, &self.global(), proto);
        // Cambio local de Oxido: se copian también las pistas.
        // <https://w3c.github.io/mediacapture-main/#dom-mediastream-clone>
        let tracks = self.GetTracks();
        for track in tracks {
            let track = if is_copy { track.Clone(cx) } else { track };
            new.add_track(&track)
        }
        new
    }
}
