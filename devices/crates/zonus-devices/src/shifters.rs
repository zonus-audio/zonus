//! What the melodic shifters (the detune, the harmoniser and the whammy) share: their QUALITY
//! choice, and the voices they run on the stretch engine with the dry path delayed to meet them.
//!
//! Each C++ device (`DetuneDevice`, `HarmoniserDevice`, `WhammyDevice`) holds a `dsp::ShifterBank`,
//! a buffer per voice and a mono sum; one block is the same four steps in each: the mono sum of the
//! input, a copy of it through every voice, the input itself through the dry delay, and the mix.
//! [`Voices`] is those buffers and steps once; the mix is each device's own.
//!
//! The latency is the selected quality's, whatever it is; a change of quality while active is a
//! switch to voices built in `activate` and a new latency the SDK announces after the block (the
//! C++ `setLatencySamples`).

use zonus_device_sdk::{Block, ParamSpec};
use zonus_stretch::{Quality, ShifterBank};

/// The QUALITY choice's labels: a latency, not a tuning (C++ `DetuneDevice::createLayout`).
pub static QUALITY_LABELS: [&str; 3] = ["Low (30 ms)", "Medium (60 ms)", "High (120 ms)"];

/// The QUALITY parameter, defaulting to `default` (Medium for the detune and the harmoniser, Low
/// for the whammy).
pub const fn quality_param(default: i32) -> ParamSpec {
    ParamSpec::choice("quality", "Quality", &QUALITY_LABELS, default)
}

/// The QUALITY index the C++ reads: `(int) jlimit (0, 2, value)`.
pub fn quality_index(v: f64) -> i32 {
    (v as f32).clamp(0.0, 2.0) as i32
}

/// What the latency is at QUALITY index `choice`.
pub fn quality_for(v: f64) -> Quality {
    ShifterBank::quality_for_choice(quality_index(v))
}

/// The coefficient of the dry in a MIX crossfade (C++ `Device::dryCoeff`): `1 - mix`, or nothing
/// when MUTE DRY is on.
pub fn dry_coeff(mix: f32, drymute: f64) -> f32 {
    (1.0 - mix) * if drymute as f32 >= 0.5 { 0.0 } else { 1.0 }
}

/// The voices of a device at every quality, the mono sum they are made from, and the dry they meet.
#[derive(Default)]
pub struct Voices {
    pub bank: ShifterBank,
    /// The mono sum of the block, `max_block` long.
    pub mono: Vec<f32>,
    /// Each voice's output, `max_block` long.
    pub wet: Vec<Vec<f32>>,
    /// The input, delayed by the latency: one per main channel up to two.
    pub dry: [Vec<f32>; 2],
}

impl Voices {
    /// Allocates: `voices` mono shifters at every quality, with `quality` selected.
    pub fn activate(&mut self, sample_rate: f64, max_frames: u32, voices: usize, quality: Quality) {
        let n = (max_frames as usize).max(1);
        self.mono = vec![0.0; n];
        self.wet = vec![vec![0.0; n]; voices];
        self.dry = [vec![0.0; n], vec![0.0; n]];
        self.bank.prepare(sample_rate, voices, 2, quality, n);
    }

    /// The samples the selected quality costs.
    pub fn latency(&self) -> u32 {
        self.bank.latency_samples() as u32
    }

    /// Whether the block fits the buffers (it always does when the host keeps its maximum).
    pub fn fits(&self, n: usize) -> bool {
        n <= self.mono.len()
    }

    /// The mono sum of the block's first `chans` channels: halved when there are two, so a centred
    /// mono source does not arrive 6 dB hotter than it left. Also keeps the input for the dry.
    pub fn take_input(&mut self, block: &mut Block, chans: usize, n: usize) {
        for c in 0..chans {
            self.dry[c][..n].copy_from_slice(block.channel_mut(c));
        }
        if chans == 1 {
            self.mono[..n].copy_from_slice(&self.dry[0][..n]);
        } else {
            for i in 0..n {
                self.mono[i] = (self.dry[0][i] + self.dry[1][i]) * 0.5;
            }
        }
    }

    /// Voice `v`: the mono sum through its shifter, into `wet[v]`.
    pub fn shift(&mut self, v: usize, n: usize) {
        let wet = &mut self.wet[v][..n];
        wet.copy_from_slice(&self.mono[..n]);
        self.bank.voice(v).process_mono(wet);
    }

    /// The kept input through the dry delay, to meet the voices.
    pub fn delay_dry(&mut self, chans: usize, n: usize) {
        let [l, r] = &mut self.dry;
        if chans == 1 {
            self.bank.delay_dry(&mut [&mut l[..n]], n);
        } else {
            self.bank.delay_dry(&mut [&mut l[..n], &mut r[..n]], n);
        }
    }
}
