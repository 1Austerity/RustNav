/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cambio local de Oxido.

use std::rc::Rc;

use dom_struct::dom_struct;
use indexmap::IndexMap;
use js::context::JSContext;
use js::conversions::ToJSValConvertible;
use js::gc::HandleValue;
use js::jsval::{ObjectValue, UndefinedValue};
use js::rust::HandleObject;
use script_bindings::reflector::{DomObject, reflect_weak_referenceable_dom_object_with_proto};
use servo_media::audio::audio_node::{AudioNodeInit, AudioNodeType};
use servo_media::audio::param::ParamType;
use servo_media::audio::worklet_node::{
    AudioWorkletNodeOptions as EngineOptions, WorkletParam,
};

use crate::dom::audio::audionode::{AudioNode, AudioNodeOptionsHelper, MAX_CHANNEL_COUNT};
use crate::dom::audio::audioparam::AudioParam;
use crate::dom::audio::audioparammap::AudioParamMap;
use crate::dom::audio::audioworklet::AudioWorkletNodeId;
use crate::dom::audio::baseaudiocontext::BaseAudioContext;
use crate::dom::audio::offlineaudiocontext::OfflineAudioContext;
use crate::dom::bindings::codegen::Bindings::AudioNodeBinding::{
    ChannelCountMode, ChannelInterpretation,
};
use crate::dom::bindings::codegen::Bindings::AudioParamBinding::{
    AudioParamMethods, AutomationRate,
};
use crate::dom::bindings::codegen::Bindings::AudioWorkletNodeBinding::{
    AudioWorkletNodeMethods, AudioWorkletNodeOptions,
};
use crate::dom::bindings::codegen::Bindings::BaseAudioContextBinding::BaseAudioContextMethods;
use crate::dom::bindings::codegen::Bindings::MessageChannelBinding::MessageChannelMethods;
use crate::dom::bindings::error::{Error, ErrorInfo, Fallible};
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::num::Finite;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::bindings::str::DOMString;
use crate::dom::bindings::structuredclone;
use crate::dom::errorevent::ErrorEvent;
use crate::dom::event::{Event, EventBubbles, EventCancelable};
use crate::dom::globalscope::GlobalScope;
use crate::dom::messagechannel::MessageChannel;
use crate::dom::messageport::MessagePort;
use crate::dom::window::Window;

/// Más entradas o salidas de las que nadie necesita, para no reservar memoria sin límite.
const MAX_PORTS: u32 = 1024;

/// <https://webaudio.github.io/web-audio-api/#audioworkletnode>
#[dom_struct]
pub(crate) struct AudioWorkletNode {
    node: AudioNode,
    parameters: Dom<AudioParamMap>,
    port: Dom<MessagePort>,
}

/// <https://webaudio.github.io/web-audio-api/#configuring-channels-with-audioworkletnodeoptions>
fn output_channels(options: &AudioWorkletNodeOptions) -> Fallible<Vec<Option<u8>>> {
    let (inputs, outputs) = (options.numberOfInputs, options.numberOfOutputs);
    if (inputs == 0 && outputs == 0) || inputs > MAX_PORTS || outputs > MAX_PORTS {
        return Err(Error::NotSupported(Some(
            "Invalid number of inputs or outputs".into(),
        )));
    }
    let Some(channels) = &options.outputChannelCount else {
        // Con una entrada y una salida, la salida se adapta a lo que llega.
        let is_simple = inputs == 1 && outputs == 1;
        return Ok(vec![(!is_simple).then_some(1); outputs as usize]);
    };
    if channels
        .iter()
        .any(|count| AudioNode::channel_count_check(*count))
    {
        return Err(Error::NotSupported(Some(format!(
            "The number of output channels must be between 1 and {MAX_CHANNEL_COUNT}"
        ))));
    }
    if channels.len() != outputs as usize {
        return Err(Error::IndexSize(Some(
            "outputChannelCount must have one value per output".into(),
        )));
    }
    Ok(channels.iter().map(|count| Some(*count as u8)).collect())
}

impl AudioWorkletNode {
    pub(crate) fn fire_processor_error(&self, cx: &mut JSContext, error: ErrorInfo) {
        let event = ErrorEvent::new(
            cx,
            &self.global(),
            atom!("processorerror"),
            EventBubbles::DoesNotBubble,
            EventCancelable::NotCancelable,
            error.message.into(),
            error.filename.into(),
            error.lineno,
            error.column,
            HandleValue::null(),
        );
        event.upcast::<Event>().fire(cx, self.upcast());
    }
}

impl AudioWorkletNodeMethods<crate::DomTypeHolder> for AudioWorkletNode {
    /// <https://webaudio.github.io/web-audio-api/#dom-audioworkletnode-audioworkletnode>
    fn Constructor(
        cx: &mut JSContext,
        window: &Window,
        proto: Option<HandleObject>,
        context: &BaseAudioContext,
        name: DOMString,
        options: &AudioWorkletNodeOptions,
    ) -> Fallible<DomRoot<AudioWorkletNode>> {
        let name = String::from(name);
        let worklet = context.AudioWorklet(cx);
        let id = AudioWorkletNodeId::new();
        let processor = worklet.processor_handle(id, context.is::<OfflineAudioContext>());
        let (Some(descriptors), Some(processor)) = (worklet.descriptors(&name), processor) else {
            return Err(Error::InvalidState(Some(format!(
                "'{name}' is not registered in this context's AudioWorklet"
            ))));
        };

        // Los canales se comprueban antes que nada: no hay que deshacer nada si están mal.
        let output_channels = output_channels(options)?;
        let node_options =
            options
                .parent
                .unwrap_or(2, ChannelCountMode::Max, ChannelInterpretation::Speakers);
        if AudioNode::channel_count_check(node_options.count) {
            return Err(Error::NotSupported(Some(String::from(
                "Channel count not supported",
            ))));
        }

        // El procesador recibe una copia de las opciones y el otro extremo del canal.
        rooted!(&in(cx) let mut value = UndefinedValue());
        options.to_jsval(cx, value.handle_mut());
        let serialized_options = structuredclone::write(cx, value.handle(), None)?;
        let channel = MessageChannel::Constructor(cx, window.upcast::<GlobalScope>(), None);
        let processor_port = channel.Port2();
        let port_object = processor_port.reflector().get_jsobject().get();
        value.set(ObjectValue(port_object));
        auto_root!(&in(cx) let transfer = vec![port_object]);
        let serialized_port = structuredclone::write(cx, value.handle(), Some(transfer))?;
        processor.run(move |cx, global, node| {
            global.create_processor(cx, node, &name, serialized_options, serialized_port)
        });

        let params = descriptors
            .iter()
            .map(|descriptor| WorkletParam {
                default_value: descriptor.default_value,
                is_k_rate: descriptor.is_k_rate,
            })
            .collect();
        let number_of_outputs = output_channels.len() as u32;
        let node_id = AudioNode::generate_audio_node_id(
            cx,
            &node_options,
            AudioNodeInit::AudioWorkletNode(EngineOptions {
                inputs: options.numberOfInputs,
                output_channels,
                params,
                processor: Box::new(processor),
            }),
            context,
        );

        let mut params = IndexMap::new();
        for (index, descriptor) in descriptors.into_iter().enumerate() {
            let param = AudioParam::new(
                cx,
                window,
                context,
                node_id,
                AudioNodeType::AudioWorkletNode,
                ParamType::Worklet(index as u32),
                if descriptor.is_k_rate {
                    AutomationRate::K_rate
                } else {
                    AutomationRate::A_rate
                },
                descriptor.default_value,
                descriptor.min_value,
                descriptor.max_value,
            );
            let key = DOMString::from(descriptor.name);
            let initial = options
                .parameterData
                .as_ref()
                .and_then(|data| data.get(&key));
            if let Some(initial) = initial {
                param.SetValue(Finite::wrap(**initial as f32));
            }
            params.insert(key, param);
        }
        let parameters = AudioParamMap::new(cx, window, params);

        let node = reflect_weak_referenceable_dom_object_with_proto(
            cx,
            Rc::new(AudioWorkletNode {
                node: AudioNode::new_inherited(
                    node_id,
                    context,
                    node_options,
                    options.numberOfInputs,
                    number_of_outputs,
                ),
                parameters: Dom::from_ref(&parameters),
                port: Dom::from_ref(&channel.Port1()),
            }),
            window,
            proto,
        );
        window.track_audio_worklet_node(id, &node);
        Ok(node)
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-audioworkletnode-parameters>
    fn Parameters(&self) -> DomRoot<AudioParamMap> {
        DomRoot::from_ref(&self.parameters)
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-audioworkletnode-port>
    fn Port(&self) -> DomRoot<MessagePort> {
        DomRoot::from_ref(&self.port)
    }

    // https://webaudio.github.io/web-audio-api/#dom-audioworkletnode-onprocessorerror
    event_handler!(
        processorerror,
        GetOnprocessorerror,
        SetOnprocessorerror
    );
}
