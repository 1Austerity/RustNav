/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/mediacapture-record/>.
//!
//! Graba en MP4 (H.264 y AAC) lo que llega de un lienzo o de Web Audio. Codifica
//! [`medios::Grabador`] en su propio hilo, con los codificadores de Windows, y lo que entrega vuelve a
//! la página como un mensaje al hilo de la página.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use dom_struct::dom_struct;
use js::context::JSContext;
use js::conversions::ToJSValConvertible;
use js::jsval::UndefinedValue;
use js::rust::HandleObject;
use medios::{Canal, Formato, Grabador, Suceso};
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::reflect_dom_object_with_proto;
use servo_constellation_traits::BlobImpl;
use servo_media::streams::MediaStreamType;
use servo_media::streams::registry::get_stream;
use stylo_atoms::Atom;

use crate::dom::bindings::codegen::Bindings::WindowBinding::WindowMethods;
use crate::dom::bindings::codegen::Bindings::MediaRecorderBinding::{
    BitrateMode, MediaRecorderMethods, MediaRecorderOptions, RecordingState,
};
use crate::dom::bindings::error::{Error, ErrorResult, Fallible};
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::refcounted::Trusted;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::bindings::str::DOMString;
use crate::dom::blob::Blob;
use crate::dom::blobevent::BlobEvent;
use crate::dom::canvascapturemediastreamtrack::CanvasCaptureMediaStreamTrack;
use crate::dom::domexception::{DOMErrorName, DOMException};
use crate::dom::errorevent::ErrorEvent;
use crate::dom::event::{Event, EventBubbles, EventCancelable};
use crate::dom::eventtarget::EventTarget;
use crate::dom::mediastream::MediaStream;
use crate::dom::mediastreamtrack::MediaStreamTrack;
use crate::dom::window::Window;
use crate::messaging::MainThreadScriptMsg;

const DEFAULT_VIDEO_BITS: u32 = 2_500_000;
const DEFAULT_AUDIO_BITS: u32 = 128_000;

/// Distingue los grabadores fuera del hilo de la página.
#[derive(Clone, Copy, Debug, Eq, Hash, MallocSizeOf, PartialEq)]
pub(crate) struct MediaRecorderId(u64);

/// Lo que cuenta el hilo que codifica.
#[derive(Debug)]
pub(crate) enum MediaRecorderNotice {
    Data(Vec<u8>),
    End(Vec<u8>),
    Failed(String),
}

#[dom_struct]
pub(crate) struct MediaRecorder {
    eventtarget: EventTarget,
    #[no_trace]
    id: MediaRecorderId,
    stream: Dom<MediaStream>,
    /// Las pistas que se graban ahora.
    tracks: DomRefCell<Vec<Dom<MediaStreamTrack>>>,
    /// El tipo que ha pedido la página, o vacío.
    requested_type: String,
    mime_type: DomRefCell<String>,
    state: Cell<RecordingState>,
    video_bits: u32,
    audio_bits: u32,
    audio_bitrate_mode: BitrateMode,
    #[no_trace]
    #[ignore_malloc_size_of = "Arc"]
    recording: DomRefCell<Option<Arc<Grabador>>>,
    /// Grabaciones que aún tienen algo que entregar. Se puede empezar otra antes de que acabe de
    /// entregarse la anterior.
    unfinished: Cell<usize>,
    /// Milisegundos en los que empieza el siguiente trozo.
    next_timecode: Cell<f64>,
}

/// Los tipos que se saben grabar, o `None`.
fn parse_type(mime_type: &str) -> Option<MediaStreamType> {
    let mut parts = mime_type.split(';');
    let kind = match &*parts.next()?.trim().to_ascii_lowercase() {
        "video/mp4" => MediaStreamType::Video,
        "audio/mp4" => MediaStreamType::Audio,
        _ => return None,
    };
    for part in parts {
        let Some((name, value)) = part.split_once('=') else {
            continue;
        };
        if !name.trim().eq_ignore_ascii_case("codecs") {
            continue;
        }
        let are_known = value.trim().trim_matches('"').split(',').all(|codec| {
            let codec = codec.trim().to_ascii_lowercase();
            let is_video = codec == "h264" || codec.starts_with("avc1") || codec.starts_with("avc3");
            codec == "aac" ||
                codec.starts_with("mp4a.40") ||
                (is_video && kind == MediaStreamType::Video)
        });
        if !are_known {
            return None;
        }
    }
    Some(kind)
}

impl MediaRecorder {
    pub(crate) fn id(&self) -> MediaRecorderId {
        self.id
    }

    /// Si vale la pena copiar otra imagen.
    pub(crate) fn wants_frame(&self) -> bool {
        self.state.get() == RecordingState::Recording &&
            self.recording
                .borrow()
                .as_ref()
                .is_some_and(|recording| recording.cabe())
    }

    /// `pixels` es BGRA.
    pub(crate) fn push_frame(&self, width: u32, height: u32, pixels: &[u8]) {
        if let Some(recording) = &*self.recording.borrow() {
            recording.imagen(width, height, pixels.to_vec());
        }
    }

    fn is_page_active(&self) -> bool {
        self.global().as_window().Document().is_fully_active()
    }

    fn queue_event(&self, name: &'static str) {
        self.global()
            .task_manager()
            .dom_manipulation_task_source()
            .queue_simple_event(self.upcast(), Atom::from(name));
    }

    /// Una de las pistas ha terminado. Si era la última, no hay más que grabar.
    pub(crate) fn track_ended(&self) {
        if self.tracks.borrow().iter().any(|track| !track.is_ended()) {
            return;
        }
        let this = Trusted::new(self);
        self.global()
            .task_manager()
            .dom_manipulation_task_source()
            .queue(task!(media_recorder_tracks_ended: move || {
                this.root().finish();
            }));
    }

    /// La página ha puesto o quitado pistas a mitad de la grabación.
    ///
    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-start>, paso 14.4
    pub(crate) fn stream_changed(&self) {
        let this = Trusted::new(self);
        self.global()
            .task_manager()
            .dom_manipulation_task_source()
            .queue(task!(media_recorder_stream_changed: move |cx| {
                let this = this.root();
                if this.state.get() != RecordingState::Inactive {
                    this.finish();
                    this.fire_error(
                        cx,
                        DOMErrorName::InvalidModificationError,
                        "The tracks of the stream have changed",
                    );
                }
            }));
    }

    fn fire_error(&self, cx: &mut JSContext, name: DOMErrorName, message: &str) {
        let global = self.global();
        let exception = DOMException::new_with_custom_message(cx, &global, name, message.into());
        rooted!(&in(cx) let mut error = UndefinedValue());
        exception.to_jsval(cx, error.handle_mut());
        let event = ErrorEvent::new(
            cx,
            &global,
            atom!("error"),
            EventBubbles::DoesNotBubble,
            EventCancelable::NotCancelable,
            message.into(),
            DOMString::new(),
            0,
            0,
            error.handle(),
        );
        event.upcast::<Event>().fire(cx, self.upcast());
    }

    /// Deja de grabar. Lo que falta llega con [`MediaRecorderNotice::End`].
    fn finish(&self) {
        if self.state.get() == RecordingState::Inactive {
            return;
        }
        for track in &*self.tracks.borrow() {
            if let Some(track) = track.downcast::<CanvasCaptureMediaStreamTrack>() {
                track.catch_up();
            }
        }
        self.release();
        if let Some(recording) = self.recording.borrow_mut().take() {
            recording.terminar();
        }
    }

    fn release(&self) {
        self.state.set(RecordingState::Inactive);
        self.stream.remove_recorder(self);
        for track in self.tracks.borrow_mut().drain(..) {
            track.remove_recorder(self);
        }
    }

    pub(crate) fn handle_notice(&self, cx: &mut JSContext, notice: MediaRecorderNotice) {
        let is_last = !matches!(notice, MediaRecorderNotice::Data(_));
        match notice {
            MediaRecorderNotice::Data(data) | MediaRecorderNotice::End(data) => {
                self.fire_data(cx, data)
            },
            MediaRecorderNotice::Failed(message) => {
                warn!("Recording failed: {message}");
                // Solo puede haber fallado la que está en marcha, o una que ya había acabado.
                if self.unfinished.get() == 1 && self.state.get() != RecordingState::Inactive {
                    self.release();
                    self.recording.borrow_mut().take();
                }
                self.fire_error(cx, DOMErrorName::EncodingError, &message);
                self.fire_data(cx, Vec::new());
            },
        }
        if is_last {
            // La página puede haber quitado el marco al recibir los datos.
            if self.is_page_active() {
                self.upcast::<EventTarget>()
                    .fire_event(cx, Atom::from("stop"));
            }
            self.unfinished.set(self.unfinished.get() - 1);
            if self.unfinished.get() == 0 {
                self.global().as_window().untrack_media_recorder(self);
            }
        }
    }

    fn fire_data(&self, cx: &mut JSContext, data: Vec<u8>) {
        let global = self.global();
        let blob = BlobImpl::new_from_bytes(data, self.mime_type.borrow().clone());
        let blob = Blob::new(cx, &global, blob);
        let timecode = self.next_timecode.get();
        if let Some(recording) = &*self.recording.borrow() {
            self.next_timecode
                .set(recording.lleva().as_secs_f64() * 1000.);
        }
        let event = BlobEvent::new(cx, &global, Atom::from("dataavailable"), &blob, timecode);
        event.upcast::<Event>().fire(cx, self.upcast());
    }

    /// Conecta el sonido de la pista con la grabación.
    fn listen(&self, track: &MediaStreamTrack, recording: &Arc<Grabador>) {
        let Some(stream) = get_stream(&track.id()) else {
            return;
        };
        let stream = stream.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(channel) = stream.as_any().downcast_ref::<Arc<Canal>>() else {
            return;
        };
        let recording = Arc::downgrade(recording);
        let is_enabled = track.enabled_flag();
        channel.escuchar(Box::new(move |sample_rate, samples| {
            let Some(recording) = recording.upgrade() else {
                return false;
            };
            // Lo que no llega se graba como silencio.
            if is_enabled.load(Ordering::Relaxed) {
                recording.sonido(sample_rate, samples.to_vec());
            }
            true
        }));
    }
}

impl MediaRecorderMethods<crate::DomTypeHolder> for MediaRecorder {
    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-mediarecorder>
    fn Constructor(
        cx: &mut JSContext,
        window: &Window,
        proto: Option<HandleObject>,
        stream: &MediaStream,
        options: &MediaRecorderOptions,
    ) -> Fallible<DomRoot<MediaRecorder>> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);

        if !window.Document().is_fully_active() {
            return Err(Error::NotSupported(Some("The page is not active".into())));
        }
        let requested_type = options.mimeType.to_string();
        if !Self::IsTypeSupported(window, options.mimeType.clone()) {
            return Err(Error::NotSupported(Some(format!(
                "'{requested_type}' cannot be recorded"
            ))));
        }
        let audio_bits = options.audioBitsPerSecond.unwrap_or_else(|| {
            let share = options.bitsPerSecond.map(|bits| bits / 10);
            share.map_or(DEFAULT_AUDIO_BITS, |share| share.min(DEFAULT_AUDIO_BITS))
        });
        let video_bits = options.videoBitsPerSecond.unwrap_or_else(|| {
            let rest = options.bitsPerSecond.map(|bits| bits.saturating_sub(audio_bits));
            rest.unwrap_or(DEFAULT_VIDEO_BITS)
        });
        let recorder = MediaRecorder {
            eventtarget: EventTarget::new_inherited(),
            id: MediaRecorderId(NEXT_ID.fetch_add(1, Ordering::Relaxed)),
            stream: Dom::from_ref(stream),
            tracks: Default::default(),
            mime_type: DomRefCell::new(requested_type.clone()),
            requested_type,
            state: Cell::new(RecordingState::Inactive),
            video_bits,
            audio_bits,
            audio_bitrate_mode: options.audioBitrateMode,
            recording: Default::default(),
            unfinished: Cell::new(0),
            next_timecode: Cell::new(0.),
        };
        Ok(reflect_dom_object_with_proto(
            cx,
            Box::new(recorder),
            window,
            proto,
        ))
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-stream>
    fn Stream(&self) -> DomRoot<MediaStream> {
        DomRoot::from_ref(&self.stream)
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-mimetype>
    fn MimeType(&self) -> DOMString {
        self.mime_type.borrow().as_str().into()
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-state>
    fn State(&self) -> RecordingState {
        self.state.get()
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-videobitspersecond>
    fn VideoBitsPerSecond(&self) -> u32 {
        self.video_bits
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-audiobitspersecond>
    fn AudioBitsPerSecond(&self) -> u32 {
        self.audio_bits
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-audiobitratemode>
    fn AudioBitrateMode(&self) -> BitrateMode {
        self.audio_bitrate_mode
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-start>
    fn Start(&self, cx: &mut JSContext, timeslice: Option<u32>) -> ErrorResult {
        if self.state.get() != RecordingState::Inactive {
            return Err(Error::InvalidState(Some("It is already recording".into())));
        }
        if !self.is_page_active() {
            return Err(Error::NotSupported(Some("The page is not active".into())));
        }
        let live: Vec<_> = self
            .stream
            .get_tracks()
            .iter()
            .filter(|track| !track.is_ended())
            .map(|track| DomRoot::from_ref(&**track))
            .collect();
        if live.is_empty() {
            return Err(Error::NotSupported(Some(
                "The stream has no live tracks".into(),
            )));
        }
        // Se graba una pista de cada clase.
        let first = |kind| live.iter().find(|track| track.ty() == kind);
        let video = first(MediaStreamType::Video);
        let audio = first(MediaStreamType::Audio);
        if video.is_some() && parse_type(&self.requested_type) == Some(MediaStreamType::Audio) {
            return Err(Error::NotSupported(Some(format!(
                "'{}' cannot hold video",
                self.requested_type
            ))));
        }

        let global = self.global();
        let window = global.as_window();
        let sender = window.main_thread_script_chan().clone();
        let (pipeline_id, id) = (window.pipeline_id(), self.id);
        let recording = Arc::new(Grabador::nuevo(
            Formato {
                imagen: video.map(|_| self.video_bits),
                sonido: audio.map(|_| self.audio_bits),
                tramo: timeslice.map(|slice| Duration::from_millis(slice.into())),
            },
            Box::new(move |notice| {
                let notice = match notice {
                    Suceso::Datos(data) => MediaRecorderNotice::Data(data),
                    Suceso::Fin(data) => MediaRecorderNotice::End(data),
                    Suceso::Fallo(message) => MediaRecorderNotice::Failed(message),
                };
                let _ = sender.send(MainThreadScriptMsg::MediaRecorderNotice {
                    pipeline_id,
                    recorder: id,
                    notice,
                });
            }),
        ));
        *self.recording.borrow_mut() = Some(recording.clone());
        self.next_timecode.set(0.);
        self.unfinished.set(self.unfinished.get() + 1);
        self.state.set(RecordingState::Recording);
        window.track_media_recorder(self);
        self.stream.add_recorder(self);
        for track in video.into_iter().chain(audio) {
            track.add_recorder(self);
            self.tracks.borrow_mut().push(Dom::from_ref(track));
        }

        let mut codecs = Vec::new();
        if let Some(video) = video {
            codecs.push("avc1.4d0028");
            // La primera imagen es lo que ya hay en el lienzo.
            if let Some(video) = video.downcast::<CanvasCaptureMediaStreamTrack>() {
                video.capture();
            }
        }
        if let Some(audio) = audio {
            codecs.push("mp4a.40.2");
            self.listen(audio, &recording);
        }
        let kind = if video.is_some() { "video" } else { "audio" };
        let mime_type = format!("{kind}/mp4;codecs={}", codecs.join(","));

        let this = Trusted::new(self);
        global
            .task_manager()
            .dom_manipulation_task_source()
            .queue(task!(media_recorder_start: move |cx| {
                let this = this.root();
                *this.mime_type.borrow_mut() = mime_type;
                this.upcast::<EventTarget>().fire_event(cx, Atom::from("start"));
            }));
        let _ = cx;
        Ok(())
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-stop>
    fn Stop(&self, _: &mut JSContext) {
        self.finish();
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-pause>
    fn Pause(&self) -> ErrorResult {
        match self.state.get() {
            RecordingState::Inactive => Err(Error::InvalidState(Some("It is not recording".into()))),
            RecordingState::Paused => Ok(()),
            RecordingState::Recording => {
                self.state.set(RecordingState::Paused);
                if let Some(recording) = &*self.recording.borrow() {
                    recording.pausar();
                }
                self.queue_event("pause");
                Ok(())
            },
        }
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-resume>
    fn Resume(&self) -> ErrorResult {
        match self.state.get() {
            RecordingState::Inactive => Err(Error::InvalidState(Some("It is not recording".into()))),
            RecordingState::Recording => Ok(()),
            RecordingState::Paused => {
                self.state.set(RecordingState::Recording);
                if let Some(recording) = &*self.recording.borrow() {
                    recording.seguir();
                }
                // Lo dibujado durante la pausa se ve desde ahora.
                for track in &*self.tracks.borrow() {
                    if let Some(track) = track.downcast::<CanvasCaptureMediaStreamTrack>() {
                        track.catch_up();
                    }
                }
                self.queue_event("resume");
                Ok(())
            },
        }
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-requestdata>
    fn RequestData(&self) -> ErrorResult {
        match &*self.recording.borrow() {
            Some(recording) => {
                recording.cortar();
                Ok(())
            },
            None => Err(Error::InvalidState(Some("It is not recording".into()))),
        }
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-mediarecorder-istypesupported>
    fn IsTypeSupported(_: &Window, mime_type: DOMString) -> bool {
        let mime_type = mime_type.to_string();
        mime_type.is_empty() || parse_type(&mime_type).is_some()
    }

    // https://w3c.github.io/mediacapture-record/#dom-mediarecorder-onstart
    event_handler!(start, GetOnstart, SetOnstart);

    // https://w3c.github.io/mediacapture-record/#dom-mediarecorder-onstop
    event_handler!(stop, GetOnstop, SetOnstop);

    // https://w3c.github.io/mediacapture-record/#dom-mediarecorder-ondataavailable
    event_handler!(dataavailable, GetOndataavailable, SetOndataavailable);

    // https://w3c.github.io/mediacapture-record/#dom-mediarecorder-onpause
    event_handler!(pause, GetOnpause, SetOnpause);

    // https://w3c.github.io/mediacapture-record/#dom-mediarecorder-onresume
    event_handler!(resume, GetOnresume, SetOnresume);

    // https://w3c.github.io/mediacapture-record/#dom-mediarecorder-onerror
    event_handler!(error, GetOnerror, SetOnerror);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_it_can_record() {
        for supported in [
            "video/mp4",
            "audio/mp4",
            "VIDEO/MP4; codecs=\"avc1.42E01E, mp4a.40.2\"",
            "video/mp4;codecs=avc1",
            "audio/mp4;codecs=mp4a.40.2",
        ] {
            assert!(parse_type(supported).is_some(), "{supported}");
        }
        for unsupported in [
            "",
            "video/webm",
            "video/webm;codecs=vp9,opus",
            "audio/ogg",
            "audio/mp4;codecs=avc1",
            "video/mp4;codecs=vp9",
        ] {
            assert!(parse_type(unsupported).is_none(), "{unsupported}");
        }
    }
}
