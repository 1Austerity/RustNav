/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cambio local de Oxido: ver `compressor_node.rs` en servo-media-audio.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use dom_struct::dom_struct;
use js::context::JSContext;
use js::rust::HandleObject;
use script_bindings::reflector::reflect_dom_object_with_proto;
use servo_media::audio::audio_node::{AudioNodeInit, AudioNodeType};
use servo_media::audio::compressor_node::DynamicsCompressorNodeOptions;
use servo_media::audio::param::ParamType;

use crate::dom::audio::audionode::{AudioNode, AudioNodeOptionsHelper, MAX_CHANNEL_COUNT};
use crate::dom::audio::audioparam::AudioParam;
use crate::dom::audio::baseaudiocontext::BaseAudioContext;
use crate::dom::bindings::codegen::Bindings::AudioNodeBinding::{
    ChannelCountMode, ChannelInterpretation,
};
use crate::dom::bindings::codegen::Bindings::AudioParamBinding::AutomationRate;
use crate::dom::bindings::codegen::Bindings::DynamicsCompressorNodeBinding::{
    DynamicsCompressorNodeMethods, DynamicsCompressorOptions,
};
use crate::dom::bindings::error::{Error, Fallible};
use crate::dom::bindings::num::Finite;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::window::Window;

/// <https://webaudio.github.io/web-audio-api/#DynamicsCompressorNode>
#[dom_struct]
pub(crate) struct DynamicsCompressorNode {
    node: AudioNode,
    threshold: Dom<AudioParam>,
    knee: Dom<AudioParam>,
    ratio: Dom<AudioParam>,
    attack: Dom<AudioParam>,
    release: Dom<AudioParam>,
    #[no_trace]
    #[conditional_malloc_size_of]
    reduction: Arc<AtomicU32>,
}

impl DynamicsCompressorNodeMethods<crate::DomTypeHolder> for DynamicsCompressorNode {
    /// <https://webaudio.github.io/web-audio-api/#dom-dynamicscompressornode-dynamicscompressornode>
    #[cfg_attr(crown, expect(crown::unrooted_must_root))]
    fn Constructor(
        cx: &mut JSContext,
        window: &Window,
        proto: Option<HandleObject>,
        context: &BaseAudioContext,
        options: &DynamicsCompressorOptions,
    ) -> Fallible<DomRoot<DynamicsCompressorNode>> {
        let node_options = options.parent.unwrap_or(
            2,
            ChannelCountMode::Clamped_max,
            ChannelInterpretation::Speakers,
        );
        if node_options.mode == ChannelCountMode::Max ||
            node_options.count > 2 ||
            node_options.count == 0
        {
            debug_assert!(MAX_CHANNEL_COUNT > 2);
            return Err(Error::NotSupported(Some("Channel count must be 1 or 2".into())));
        }
        let reduction = Arc::new(AtomicU32::new(0));
        let node_id = AudioNode::generate_audio_node_id(
            cx,
            &node_options,
            AudioNodeInit::DynamicsCompressionNode(DynamicsCompressorNodeOptions {
                threshold: *options.threshold,
                knee: *options.knee,
                ratio: *options.ratio,
                attack: *options.attack,
                release: *options.release,
                reduction: reduction.clone(),
            }),
            context,
        );
        let mut param = |param_type, value: Finite<f32>, min, max| {
            AudioParam::new(
                cx,
                window,
                context,
                node_id,
                AudioNodeType::DynamicsCompressionNode,
                param_type,
                AutomationRate::K_rate,
                *value,
                min,
                max,
            )
        };
        let threshold = param(ParamType::Threshold, options.threshold, -100., 0.);
        let knee = param(ParamType::Knee, options.knee, 0., 40.);
        let ratio = param(ParamType::Ratio, options.ratio, 1., 20.);
        let attack = param(ParamType::Attack, options.attack, 0., 1.);
        let release = param(ParamType::Release, options.release, 0., 1.);
        Ok(reflect_dom_object_with_proto(
            cx,
            Box::new(DynamicsCompressorNode {
                node: AudioNode::new_inherited(node_id, context, node_options, 1, 1),
                threshold: Dom::from_ref(&threshold),
                knee: Dom::from_ref(&knee),
                ratio: Dom::from_ref(&ratio),
                attack: Dom::from_ref(&attack),
                release: Dom::from_ref(&release),
                reduction,
            }),
            window,
            proto,
        ))
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-dynamicscompressornode-threshold>
    fn Threshold(&self) -> DomRoot<AudioParam> {
        DomRoot::from_ref(&self.threshold)
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-dynamicscompressornode-knee>
    fn Knee(&self) -> DomRoot<AudioParam> {
        DomRoot::from_ref(&self.knee)
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-dynamicscompressornode-ratio>
    fn Ratio(&self) -> DomRoot<AudioParam> {
        DomRoot::from_ref(&self.ratio)
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-dynamicscompressornode-reduction>
    fn Reduction(&self) -> Finite<f32> {
        Finite::new(f32::from_bits(self.reduction.load(Ordering::Relaxed)))
            .unwrap_or_else(|| Finite::wrap(0.))
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-dynamicscompressornode-attack>
    fn Attack(&self) -> DomRoot<AudioParam> {
        DomRoot::from_ref(&self.attack)
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-dynamicscompressornode-release>
    fn Release(&self) -> DomRoot<AudioParam> {
        DomRoot::from_ref(&self.release)
    }
}
