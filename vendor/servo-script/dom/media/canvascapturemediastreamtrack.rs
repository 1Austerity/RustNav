/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/mediacapture-fromelement/#the-canvascapturemediastreamtrack>.

use std::cell::Cell;
use std::time::{Duration, Instant};

use dom_struct::dom_struct;
use js::context::JSContext;
use pixels::{SnapshotAlphaMode, SnapshotPixelFormat};
use script_bindings::reflector::reflect_dom_object;
use servo_media::streams::MediaStreamType;
use servo_media::streams::registry::MediaStreamId;

use crate::dom::bindings::codegen::Bindings::CanvasCaptureMediaStreamTrackBinding::CanvasCaptureMediaStreamTrackMethods;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::globalscope::GlobalScope;
use crate::dom::html::htmlcanvaselement::HTMLCanvasElement;
use crate::dom::mediastreamtrack::MediaStreamTrack;

/// Lo que puede adelantarse una imagen: las pantallas no dibujan a intervalos exactos.
const JITTER: Duration = Duration::from_millis(4);

#[dom_struct]
pub(crate) struct CanvasCaptureMediaStreamTrack {
    track: MediaStreamTrack,
    canvas: Dom<HTMLCanvasElement>,
    /// Tiempo entre imágenes. `None`: solo cuando las pida la página.
    interval: Option<Duration>,
    last_frame: Cell<Option<Instant>>,
    /// Si el lienzo ha cambiado después de la última imagen.
    is_behind: Cell<bool>,
}

impl CanvasCaptureMediaStreamTrack {
    pub(crate) fn new(
        cx: &mut JSContext,
        global: &GlobalScope,
        canvas: &HTMLCanvasElement,
        interval: Option<Duration>,
    ) -> DomRoot<CanvasCaptureMediaStreamTrack> {
        reflect_dom_object(
            cx,
            Box::new(CanvasCaptureMediaStreamTrack {
                track: MediaStreamTrack::new_inherited(
                    MediaStreamId::new(),
                    MediaStreamType::Video,
                ),
                canvas: Dom::from_ref(canvas),
                interval,
                last_frame: Cell::default(),
                is_behind: Cell::new(false),
            }),
            global,
        )
    }

    /// Otra pista del mismo lienzo.
    pub(crate) fn duplicate(&self, cx: &mut JSContext) -> DomRoot<CanvasCaptureMediaStreamTrack> {
        let global = self.canvas.global();
        let track = Self::new(cx, &global, &self.canvas, self.interval);
        self.canvas.add_capture_track(&track);
        track
    }

    /// El lienzo ha cambiado.
    pub(crate) fn canvas_painted(&self) {
        let is_due = self.interval.is_some_and(|interval| {
            self.last_frame
                .get()
                .is_none_or(|last| last.elapsed() + JITTER >= interval)
        });
        self.is_behind.set(true);
        if is_due {
            self.capture();
        }
    }

    /// Entrega el último cambio, si se había dejado pasar por ir demasiado seguido.
    pub(crate) fn catch_up(&self) {
        if self.is_behind.get() && self.interval.is_some() {
            self.capture();
        }
    }

    /// Copia el lienzo a quienes estén grabando.
    pub(crate) fn capture(&self) {
        let recorders: Vec<_> = self
            .track
            .recorders()
            .into_iter()
            .filter(|recorder| recorder.wants_frame())
            .collect();
        // Un lienzo con imágenes de otra web no se puede leer, tampoco así.
        if recorders.is_empty() || self.track.is_ended() || !self.canvas.origin_is_clean() {
            return;
        }
        let Some(mut frame) = self.canvas.get_image_data() else {
            return;
        };
        self.last_frame.set(Some(Instant::now()));
        self.is_behind.set(false);
        let size = frame.size();
        if self.track.is_enabled() {
            // Lo transparente se ve negro, que es lo que queda al multiplicar por la opacidad.
            frame.transform(
                SnapshotAlphaMode::Transparent {
                    premultiplied: true,
                },
                SnapshotPixelFormat::BGRA,
            );
        } else {
            frame.as_raw_bytes_mut().fill(0);
        }
        for recorder in recorders {
            recorder.push_frame(size.width, size.height, frame.as_raw_bytes());
        }
    }
}

impl CanvasCaptureMediaStreamTrackMethods<crate::DomTypeHolder> for CanvasCaptureMediaStreamTrack {
    /// <https://w3c.github.io/mediacapture-fromelement/#dom-canvascapturemediastreamtrack-canvas>
    fn Canvas(&self) -> DomRoot<HTMLCanvasElement> {
        DomRoot::from_ref(&self.canvas)
    }

    /// <https://w3c.github.io/mediacapture-fromelement/#dom-canvascapturemediastreamtrack-requestframe>
    fn RequestFrame(&self) {
        self.capture();
    }
}
