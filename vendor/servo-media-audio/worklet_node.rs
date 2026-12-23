/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: el nodo cuyo sonido calcula el código de la página.
//!
//! El código corre en su propio hilo. Este nodo le entrega cada bloque y espera la respuesta; quien
//! sabe hablar con ese hilo es el [`WorkletProcessor`].

use malloc_size_of_derive::MallocSizeOf;

use crate::audio_node::{AudioNodeEngine, AudioNodeType, BlockInfo, ChannelInfo};
use crate::block::{Block, Chunk, FRAMES_PER_BLOCK, Tick};
use crate::param::{Param, ParamType};

/// Un bloque de camino al procesador, y de vuelta.
pub struct WorkletBlock {
    /// Muestra del contexto en la que empieza el bloque.
    pub frame: u64,
    /// Una por entrada. La que no tiene nada conectado no tiene canales.
    pub inputs: Vec<Block>,
    /// Una por salida, con sitio para todos sus canales.
    pub outputs: Vec<Block>,
    /// Un valor si el parámetro no cambia en todo el bloque, o uno por muestra.
    pub params: Vec<Vec<f32>>,
    /// Lo que ha devuelto el procesador: si quiere seguir aunque no le llegue nada.
    pub is_active: bool,
}

pub enum WorkletOutcome {
    Done(WorkletBlock),
    /// No ha contestado a tiempo.
    Late,
    /// Ha fallado, o ya no existe. No volverá a sonar.
    Gone,
}

pub trait WorkletProcessor: Send {
    fn process(&mut self, block: WorkletBlock) -> WorkletOutcome;
}

#[derive(Clone, Copy, Debug, MallocSizeOf)]
pub struct WorkletParam {
    pub default_value: f32,
    pub is_k_rate: bool,
}

#[derive(MallocSizeOf)]
pub struct AudioWorkletNodeOptions {
    pub inputs: u32,
    /// Canales de cada salida. Sin decirlos, la única salida tiene los de la única entrada.
    pub output_channels: Vec<Option<u8>>,
    pub params: Vec<WorkletParam>,
    #[ignore_malloc_size_of = "dyn"]
    pub processor: Box<dyn WorkletProcessor>,
}

#[derive(AudioNodeCommon)]
pub(crate) struct AudioWorkletNode {
    channel_info: ChannelInfo,
    output_channels: Vec<Option<u8>>,
    params: Vec<Param>,
    connected: Vec<bool>,
    processor: Option<Box<dyn WorkletProcessor>>,
    /// <https://webaudio.github.io/web-audio-api/#dom-audioworkletprocessor-active-source-slot>
    is_active: bool,
}

impl AudioWorkletNode {
    pub fn new(options: AudioWorkletNodeOptions, channel_info: ChannelInfo) -> Self {
        Self {
            channel_info,
            output_channels: options.output_channels,
            params: options
                .params
                .iter()
                .map(|param| match param.is_k_rate {
                    true => Param::new_krate(param.default_value),
                    false => Param::new(param.default_value),
                })
                .collect(),
            connected: vec![false; options.inputs as usize],
            processor: Some(options.processor),
            is_active: true,
        }
    }

    fn silence(&self) -> Chunk {
        let mut chunk = Chunk::default();
        chunk
            .blocks
            .resize(self.output_channels.len(), Default::default());
        chunk
    }
}

/// Los valores de un parámetro durante el bloque: uno solo si no cambia.
fn values_in_block(param: &mut Param, info: &BlockInfo) -> Vec<f32> {
    param.update(info, Tick(0));
    let first = param.value();
    let mut values = vec![first];
    for frame in 1..FRAMES_PER_BLOCK.0 {
        param.update(info, Tick(frame));
        let value = param.value();
        if values.len() == 1 {
            if value == first {
                continue;
            }
            values.resize(frame as usize, first);
        }
        values.push(value);
    }
    values
}

impl AudioNodeEngine for AudioWorkletNode {
    fn node_type(&self) -> AudioNodeType {
        AudioNodeType::AudioWorkletNode
    }

    fn process(&mut self, inputs: Chunk, info: &BlockInfo) -> Chunk {
        // Los parámetros siguen su curso aunque no haya a quién dárselos.
        let params = self
            .params
            .iter_mut()
            .map(|param| values_in_block(param, info))
            .collect();
        if !self.is_active && !self.connected.contains(&true) {
            return self.silence();
        }
        let Some(processor) = &mut self.processor else {
            return self.silence();
        };

        let input_channels = inputs.blocks.first().map_or(1, |block| block.chan_count());
        let outputs = self
            .output_channels
            .iter()
            .map(|channels| Block::for_channels_explicit(channels.unwrap_or(input_channels).max(1)))
            .collect();
        let inputs = inputs
            .blocks
            .into_iter()
            .zip(&self.connected)
            .map(|(block, connected)| if *connected { block } else { Block::empty() })
            .collect();
        match processor.process(WorkletBlock {
            frame: info.frame.0,
            inputs,
            outputs,
            params,
            is_active: false,
        }) {
            WorkletOutcome::Done(block) => {
                self.is_active = block.is_active;
                Chunk {
                    blocks: block.outputs.into_iter().collect(),
                }
            },
            WorkletOutcome::Late => self.silence(),
            WorkletOutcome::Gone => {
                self.processor = None;
                self.is_active = false;
                self.silence()
            },
        }
    }

    fn mute_node(&mut self) -> Chunk {
        self.silence()
    }

    fn is_active(&self) -> bool {
        self.is_active
    }

    fn set_input_connected(&mut self, input: usize, connected: bool) {
        self.connected[input] = connected;
    }

    fn input_count(&self) -> u32 {
        self.connected.len() as u32
    }

    fn output_count(&self) -> u32 {
        self.output_channels.len() as u32
    }

    fn get_param(&mut self, id: ParamType) -> &mut Param {
        match id {
            ParamType::Worklet(index) => &mut self.params[index as usize],
            _ => panic!("Unknown param {:?} for AudioWorkletNode", id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Suma a cada muestra de la entrada el valor del parámetro.
    struct Adds {
        is_active: bool,
    }

    impl WorkletProcessor for Adds {
        fn process(&mut self, mut block: WorkletBlock) -> WorkletOutcome {
            if block.frame >= 1024 {
                return WorkletOutcome::Gone;
            }
            for channel in 0..block.outputs[0].chan_count() {
                for frame in 0..FRAMES_PER_BLOCK.0 as usize {
                    let input = match block.inputs[0].chan_count() {
                        0 => 0.,
                        _ => block.inputs[0].data_chan_frame(frame, channel),
                    };
                    let param = &block.params[0];
                    block.outputs[0].data_chan_mut(channel)[frame] =
                        input + param.get(frame).unwrap_or(&param[0]);
                }
            }
            block.is_active = self.is_active;
            WorkletOutcome::Done(block)
        }
    }

    fn node(is_active: bool, channels: Option<u8>) -> AudioWorkletNode {
        AudioWorkletNode::new(
            AudioWorkletNodeOptions {
                inputs: 1,
                output_channels: vec![channels],
                params: vec![WorkletParam {
                    default_value: 0.5,
                    is_k_rate: false,
                }],
                processor: Box::new(Adds { is_active }),
            },
            ChannelInfo::default(),
        )
    }

    fn info(frame: u64) -> BlockInfo {
        BlockInfo {
            sample_rate: 128.,
            frame: Tick(frame),
            time: frame as f64 / 128.,
        }
    }

    fn input(channels: u8) -> Chunk {
        let mut block = Block::for_channels_explicit(channels);
        block.data_mut().fill(1.);
        Chunk::new(block)
    }

    #[test]
    fn copies_the_channels_of_its_input() {
        let mut node = node(true, None);
        node.set_input_connected(0, true);
        let output = node.process(input(2), &info(0));
        assert_eq!(output.blocks[0].chan_count(), 2);
        assert_eq!(output.blocks[0].data_chan_frame(127, 1), 1.5);
    }

    #[test]
    fn rests_when_nothing_arrives_and_it_does_not_want_to_continue() {
        let mut node = node(false, Some(1));
        let output = node.process(Chunk::new(Block::default()), &info(0));
        assert_eq!(output.blocks[0].data_chan_frame(0, 0), 0.5);
        assert!(!node.is_active());
        let output = node.process(Chunk::new(Block::default()), &info(128));
        assert!(output.blocks[0].is_silence());
        node.set_input_connected(0, true);
        let output = node.process(input(1), &info(256));
        assert_eq!(output.blocks[0].data_chan_frame(0, 0), 1.5);
    }

    #[test]
    fn is_silent_once_the_processor_is_gone() {
        let mut node = node(true, Some(1));
        node.process(Chunk::new(Block::default()), &info(1024));
        assert!(!node.is_active());
        node.set_input_connected(0, true);
        assert!(node.process(input(1), &info(0)).blocks[0].is_silence());
    }

    #[test]
    fn a_param_that_changes_has_a_value_per_frame() {
        use crate::audio_node::AudioNodeMessage;
        use crate::param::{RampKind, UserAutomationEvent};
        let mut node = node(true, Some(1));
        node.message(
            AudioNodeMessage::SetParam(
                ParamType::Worklet(0),
                UserAutomationEvent::SetValueAtTime(0., 0.),
            ),
            128.,
        );
        node.message(
            AudioNodeMessage::SetParam(
                ParamType::Worklet(0),
                UserAutomationEvent::RampToValueAtTime(RampKind::Linear, 1., 1.),
            ),
            128.,
        );
        let output = node.process(Chunk::new(Block::default()), &info(0));
        assert_eq!(output.blocks[0].data_chan_frame(0, 0), 0.);
        assert!((output.blocks[0].data_chan_frame(64, 0) - 0.5).abs() < 0.01);
    }
}
