//! A phaser: a cascade of one-pole allpasses whose corner an LFO sweeps, mixed back with the dry, with
//! feedback from the end of the cascade. The notches exist only in the sum with the dry, so the mix is
//! the depth of the notches, deepest at a half. Ported from `devices/src/device/PhaserDevice.cpp`.

// Every multiply-add fused where clang fuses the C++ device's (`zonus_dsp::contract`).
use zonus_dsp::contract::mul_add as fma;

pub const MAX_STAGES: usize = 12;
pub const MIN_HZ: f32 = 200.0;
pub const MAX_HZ: f32 = 6000.0;
/// The stage counts on offer, by choice: even, because a notch takes two stages.
pub const STAGE_CHOICES: [usize; 4] = [4, 6, 8, 12];

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub rate_hz: f32,
    /// 0..1: the sweep reaches 1.6 octaves either side of the centre at 1.
    pub depth: f32,
    pub centre_hz: f32,
    /// -0.9..0.9.
    pub feedback: f32,
    pub mix: f32,
    pub dry_coeff: f32,
    /// 0..1 -> 0..half a cycle of left/right LFO offset.
    pub spread: f32,
    pub stages: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            rate_hz: 0.35,
            depth: 0.8,
            centre_hz: 800.0,
            feedback: 0.4,
            mix: 0.5,
            dry_coeff: 0.5,
            spread: 0.4,
            stages: 4,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Phaser {
    sr: f64,
    x1: [[f32; MAX_STAGES]; 2],
    y1: [[f32; MAX_STAGES]; 2],
    feedback_state: [f32; 2],
    lfo_phase: [f64; 2],
    sweep_now_hz: [f32; 2],
}

impl Default for Phaser {
    fn default() -> Self {
        Self {
            sr: 48000.0,
            x1: [[0.0; MAX_STAGES]; 2],
            y1: [[0.0; MAX_STAGES]; 2],
            feedback_state: [0.0; 2],
            lfo_phase: [0.0; 2],
            sweep_now_hz: [MIN_HZ; 2],
        }
    }
}

impl Phaser {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48000.0
        };
        *self = Self {
            sr: self.sr,
            ..Self::default()
        };
    }

    /// Where each channel's allpass corner sits now, Hz: what an editor draws sweeping.
    pub fn sweep_now_hz(&self, channel: usize) -> f32 {
        self.sweep_now_hz.get(channel).copied().unwrap_or(MIN_HZ)
    }

    /// One sample of a stereo pair, in place.
    pub fn process_frame(&mut self, io: &mut [f32; 2], s: &Settings) {
        let count = s.stages.clamp(1, MAX_STAGES);
        let lfo_inc = s.rate_hz / self.sr as f32;
        let phase_offset = 0.5 * f64::from(s.spread);
        let centre = s.centre_hz.clamp(MIN_HZ, MAX_HZ);
        let octaves = 1.6 * s.depth;
        let nyquist_limit = (self.sr * 0.45) as f32;
        for ch in 0..2 {
            let phase = self.lfo_phase[ch] + if ch == 1 { phase_offset } else { 0.0 };
            let lfo = (phase * std::f64::consts::TAU).sin() as f32;
            let f = (centre * 2.0f32.powf(octaves * lfo)).clamp(20.0, nyquist_limit);
            let t = (std::f32::consts::PI * f / self.sr as f32).tan();
            let a = (t - 1.0) / (t + 1.0);
            let input = io[ch];
            let mut v = fma(s.feedback, self.feedback_state[ch], input);
            for st in 0..count {
                let out = fma(-a, self.y1[ch][st], fma(a, v, self.x1[ch][st]));
                self.x1[ch][st] = v;
                self.y1[ch][st] = out;
                v = out;
            }
            self.feedback_state[ch] = v;
            io[ch] = fma(input, s.dry_coeff, v * s.mix);
            self.sweep_now_hz[ch] = f;
        }
        for p in &mut self.lfo_phase {
            *p += f64::from(lfo_inc);
            if *p >= 1.0 {
                *p -= 1.0;
            }
        }
    }
}
