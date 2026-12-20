/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cambio local de Oxido: Servo ya tiene el nodo por dentro, pero no se lo ofrece a la página.

use std::cell::Cell;

use dom_struct::dom_struct;
use js::context::JSContext;
use js::rust::{CustomAutoRooterGuard, HandleObject};
use js::typedarray::{Float32, Float32Array, HeapFloat32Array};
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::reflect_dom_object_with_proto;
use script_bindings::trace::RootedTraceableBox;
use servo_media::audio::audio_node::{AudioNodeInit, AudioNodeMessage};
use servo_media::audio::graph::NodeId;
use servo_media::audio::wave_shaper_node::{
    OverSampleType as ServoMediaOverSampleType, WaveShaperNodeMessage, WaveShaperNodeOptions,
};

use crate::dom::audio::audionode::{AudioNode, AudioNodeOptionsHelper, UnwrappedAudioNodeOptions};
use crate::dom::audio::baseaudiocontext::BaseAudioContext;
use crate::dom::bindings::buffer_source::HeapBufferSource;
use crate::dom::bindings::codegen::Bindings::AudioNodeBinding::{
    ChannelCountMode, ChannelInterpretation,
};
use crate::dom::bindings::codegen::Bindings::WaveShaperNodeBinding::{
    OverSampleType, WaveShaperNodeMethods, WaveShaperOptions,
};
use crate::dom::bindings::error::{Error, ErrorResult, Fallible};
use crate::dom::bindings::root::DomRoot;
use crate::dom::window::Window;

/// <https://webaudio.github.io/web-audio-api/#WaveShaperNode>
#[dom_struct]
pub(crate) struct WaveShaperNode {
    node: AudioNode,
    #[ignore_malloc_size_of = "mozjs"]
    curve: DomRefCell<HeapBufferSource<Float32>>,
    oversample: Cell<OverSampleType>,
}

fn convert(oversample: OverSampleType) -> ServoMediaOverSampleType {
    match oversample {
        OverSampleType::None => ServoMediaOverSampleType::None,
        OverSampleType::_2x => ServoMediaOverSampleType::Double,
        OverSampleType::_4x => ServoMediaOverSampleType::Quadruple,
    }
}

impl WaveShaperNode {
    #[cfg_attr(crown, expect(crown::unrooted_must_root))]
    fn new_inherited(
        node_id: Option<NodeId>,
        context: &BaseAudioContext,
        node_options: UnwrappedAudioNodeOptions,
        oversample: OverSampleType,
    ) -> Self {
        WaveShaperNode {
            node: AudioNode::new_inherited(node_id, context, node_options, 1, 1),
            curve: DomRefCell::new(HeapBufferSource::default()),
            oversample: Cell::new(oversample),
        }
    }

    fn store(&self, cx: &mut JSContext, curve: Option<Vec<f32>>) -> ErrorResult {
        if curve.as_ref().is_some_and(|curve| curve.len() < 2) {
            return Err(Error::InvalidState(Some(
                "The curve needs at least two values".into(),
            )));
        }
        let stored = HeapBufferSource::default();
        if let Some(curve) = &curve {
            stored
                .set_data(cx, curve)
                .map_err(|_| Error::JSFailed)?;
        }
        *self.curve.safe_borrow_mut(cx.no_gc()) = stored;
        self.node.message(AudioNodeMessage::WaveShaperNode(
            WaveShaperNodeMessage::SetCurve(curve),
        ));
        Ok(())
    }
}

impl WaveShaperNodeMethods<crate::DomTypeHolder> for WaveShaperNode {
    /// <https://webaudio.github.io/web-audio-api/#dom-waveshapernode-waveshapernode>
    fn Constructor(
        cx: &mut JSContext,
        window: &Window,
        proto: Option<HandleObject>,
        context: &BaseAudioContext,
        options: &WaveShaperOptions,
    ) -> Fallible<DomRoot<WaveShaperNode>> {
        let node_options =
            options
                .parent
                .unwrap_or(2, ChannelCountMode::Max, ChannelInterpretation::Speakers);
        if AudioNode::channel_count_check(node_options.count) {
            return Err(Error::NotSupported(Some(String::from(
                "Channel count not supported",
            ))));
        }
        let node_id = AudioNode::generate_audio_node_id(
            cx,
            &node_options,
            AudioNodeInit::WaveShaperNode(WaveShaperNodeOptions {
                curve: None,
                oversample: convert(options.oversample),
            }),
            context,
        );
        let node = reflect_dom_object_with_proto(
            cx,
            Box::new(WaveShaperNode::new_inherited(
                node_id,
                context,
                node_options,
                options.oversample,
            )),
            window,
            proto,
        );
        if let Some(curve) = &options.curve {
            node.store(cx, Some(curve.iter().map(|value| **value).collect()))?;
        }
        Ok(node)
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-waveshapernode-curve>
    fn GetCurve(&self) -> Option<RootedTraceableBox<HeapFloat32Array>> {
        self.curve.borrow().typed_array_to_option()
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-waveshapernode-curve>
    fn SetCurve(
        &self,
        cx: &mut JSContext,
        curve: CustomAutoRooterGuard<Option<Float32Array>>,
    ) -> ErrorResult {
        let curve = (*curve).as_ref().and_then(|curve| curve.to_vec());
        self.store(cx, curve)
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-waveshapernode-oversample>
    fn Oversample(&self) -> OverSampleType {
        self.oversample.get()
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-waveshapernode-oversample>
    fn SetOversample(&self, oversample: OverSampleType) {
        self.oversample.set(oversample);
        self.node.message(AudioNodeMessage::WaveShaperNode(
            WaveShaperNodeMessage::SetOversample(convert(oversample)),
        ));
    }
}
