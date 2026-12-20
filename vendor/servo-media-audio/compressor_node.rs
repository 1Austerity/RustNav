/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cambio local de Oxido: Servo no trae este nodo, y casi todos los juegos lo ponen al final
// para que no sature el sonido.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use malloc_size_of_derive::MallocSizeOf;

use crate::audio_node::{AudioNodeEngine, AudioNodeType, BlockInfo, ChannelInfo};
use crate::block::{Chunk, FRAMES_PER_BLOCK_USIZE, Tick};
use crate::param::{Param, ParamType};

/// <https://webaudio.github.io/web-audio-api/#DynamicsCompressorOptions>
#[derive(Clone, Debug, MallocSizeOf)]
pub struct DynamicsCompressorNodeOptions {
    pub threshold: f32,
    pub knee: f32,
    pub ratio: f32,
    pub attack: f32,
    pub release: f32,
    /// Decibelios que se están quitando (los bits de un `f32`), para el atributo `reduction`.
    #[conditional_malloc_size_of]
    pub reduction: Arc<AtomicU32>,
}

impl Default for DynamicsCompressorNodeOptions {
    fn default() -> Self {
        Self {
            threshold: -24.,
            knee: 30.,
            ratio: 12.,
            attack: 0.003,
            release: 0.25,
            reduction: Default::default(),
        }
    }
}

/// Cuánto se adelanta la medida al sonido, en segundos.
const PRE_DELAY: f32 = 0.006;

#[derive(AudioNodeCommon)]
pub(crate) struct DynamicsCompressorNode {
    channel_info: ChannelInfo,
    threshold: Param,
    knee: Param,
    ratio: Param,
    attack: Param,
    release: Param,
    reduction: Arc<AtomicU32>,
    delay: Vec<Vec<f32>>,
    delay_position: usize,
    silent_frames: usize,
    average: f32,
    gain: f32,
}

fn to_decibels(linear: f32) -> f32 {
    20. * linear.log10()
}

fn to_linear(decibels: f32) -> f32 {
    10f32.powf(decibels / 20.)
}

/// <https://webaudio.github.io/web-audio-api/#compression-curve>, con todo en decibelios.
fn curve(input: f32, threshold: f32, knee: f32, ratio: f32) -> f32 {
    let over = input - threshold;
    let slope = 1. / ratio - 1.;
    if over <= 0. {
        input
    } else if over < knee {
        input + slope * over * over / (2. * knee)
    } else {
        input + slope * (over - knee / 2.)
    }
}

impl DynamicsCompressorNode {
    pub fn new(options: DynamicsCompressorNodeOptions, channel_info: ChannelInfo) -> Self {
        Self {
            channel_info,
            threshold: Param::new_krate(options.threshold),
            knee: Param::new_krate(options.knee),
            ratio: Param::new_krate(options.ratio),
            attack: Param::new_krate(options.attack),
            release: Param::new_krate(options.release),
            reduction: options.reduction,
            delay: Vec::new(),
            delay_position: 0,
            silent_frames: 0,
            average: 1.,
            gain: 1.,
        }
    }
}

impl AudioNodeEngine for DynamicsCompressorNode {
    fn node_type(&self) -> AudioNodeType {
        AudioNodeType::DynamicsCompressionNode
    }

    fn process(&mut self, mut inputs: Chunk, info: &BlockInfo) -> Chunk {
        debug_assert!(inputs.len() == 1);
        for param in [
            &mut self.threshold,
            &mut self.knee,
            &mut self.ratio,
            &mut self.attack,
            &mut self.release,
        ] {
            param.update(info, Tick(0));
        }

        let delay_length = ((PRE_DELAY * info.sample_rate) as usize).max(1);
        let block = &mut inputs.blocks[0];
        if block.is_silence() {
            if self.silent_frames > delay_length {
                self.average = 1.;
                self.gain = 1.;
                self.reduction.store(0, Ordering::Relaxed);
                return inputs;
            }
            self.silent_frames += FRAMES_PER_BLOCK_USIZE;
            let channels = self.delay.len().max(1) as u8;
            block.resize_silence(channels);
            block.explicit_silence();
        } else {
            self.silent_frames = 0;
            block.explicit_repeat();
        }

        let channels = block.chan_count() as usize;
        if self.delay.len() != channels || self.delay[0].len() != delay_length {
            self.delay = vec![vec![0.; delay_length]; channels];
            self.delay_position = 0;
        }

        let threshold = self.threshold.value().clamp(-100., 0.);
        let knee = self.knee.value().clamp(0., 40.);
        let ratio = self.ratio.value().clamp(1., 20.);
        let smoothing = |seconds: f32| 1. - (-1. / (seconds.max(0.0005) * info.sample_rate)).exp();
        let attack = smoothing(self.attack.value().clamp(0., 1.));
        let release = smoothing(self.release.value().clamp(0., 1.));
        let detector_release = smoothing(0.0025);
        let makeup = to_linear(-0.6 * curve(0., threshold, knee, ratio));

        let data = block.data_mut();
        for frame in 0..FRAMES_PER_BLOCK_USIZE {
            let mut peak = 0f32;
            for channel in 0..channels {
                let sample = &mut data[channel * FRAMES_PER_BLOCK_USIZE + frame];
                if sample.is_finite() {
                    peak = peak.max(sample.abs());
                } else {
                    *sample = 0.;
                }
            }
            let attenuation = if peak < 0.0001 {
                1.
            } else {
                let input = to_decibels(peak);
                to_linear(curve(input, threshold, knee, ratio) - input)
            };
            if attenuation < self.average {
                self.average = attenuation;
            } else {
                self.average += (attenuation - self.average) * detector_release;
            }
            let rate = if self.average < self.gain { attack } else { release };
            self.gain += (self.average - self.gain) * rate;

            let total = self.gain * makeup;
            for (channel, delay) in self.delay.iter_mut().enumerate() {
                let sample = &mut data[channel * FRAMES_PER_BLOCK_USIZE + frame];
                let delayed = std::mem::replace(&mut delay[self.delay_position], *sample);
                *sample = delayed * total;
            }
            self.delay_position = (self.delay_position + 1) % delay_length;
        }
        self.reduction
            .store(to_decibels(self.gain).to_bits(), Ordering::Relaxed);
        inputs
    }

    fn get_param(&mut self, id: ParamType) -> &mut Param {
        match id {
            ParamType::Threshold => &mut self.threshold,
            ParamType::Knee => &mut self.knee,
            ParamType::Ratio => &mut self.ratio,
            ParamType::Attack => &mut self.attack,
            ParamType::Release => &mut self.release,
            _ => panic!("Unknown param {:?} for DynamicsCompressorNode", id),
        }
    }
}
