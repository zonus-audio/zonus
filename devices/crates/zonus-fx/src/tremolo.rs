//! A tremolo and auto-pan: the level dipped by an LFO, the right channel up to half a cycle behind
//! the left (half a cycle is an auto-pan). A square's edges are ramped over 1.5 ms so the chop does
//! not click. Ported from `devices/src/device/TremoloDevice.cpp`.

// Every multiply-add fused where clang fuses the C++ device's (`zonus_dsp::contract`).
use zonus_dsp::contract::mul_add as fma;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Sine,
    Triangle,
    Square,
    SawDown,
    SawUp,
}

impl Shape {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Shape::Triangle,
            2 => Shape::Square,
            3 => Shape::SawDown,
            4 => Shape::SawUp,
            _ => Shape::Sine,
        }
    }

    /// The LFO's value at `phase`, 0..1.
    pub fn at(self, phase: f32) -> f32 {
        let p = phase - phase.floor();
        match self {
            Shape::Triangle => {
                if p < 0.5 {
                    p * 2.0
                } else {
                    fma(-p, 2.0, 2.0)
                }
            }
            Shape::Square => {
                if p < 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            Shape::SawDown => 1.0 - p,
            Shape::SawUp => p,
            Shape::Sine => fma(0.5, (p * std::f32::consts::TAU).sin(), 0.5),
        }
    }
}

const SQUARE_EDGE_MS: f32 = 1.5;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub rate_hz: f32,
    /// 0..1: how far below unity the level dips.
    pub depth: f32,
    pub shape: Shape,
    /// 0..1 -> 0..half a cycle between the channels.
    pub stereo: f32,
    /// Linear gain after.
    pub output: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            rate_hz: 5.0,
            depth: 0.6,
            shape: Shape::Sine,
            stereo: 0.0,
            output: 1.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Tremolo {
    sr: f64,
    lfo_phase: f64,
    slewed: [f32; 2],
}

impl Default for Tremolo {
    fn default() -> Self {
        Self {
            sr: 48000.0,
            lfo_phase: 0.0,
            slewed: [1.0; 2],
        }
    }
}

impl Tremolo {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48000.0
        };
        self.lfo_phase = 0.0;
        self.slewed = [1.0; 2];
    }

    /// Each channel's gain now (before the output gain): what an editor draws moving.
    pub fn gain_now(&self, channel: usize) -> f32 {
        self.slewed.get(channel).copied().unwrap_or(1.0)
    }

    /// Where the LFO is in its cycle, 0..1.
    pub fn phase(&self) -> f64 {
        self.lfo_phase
    }

    /// One sample of a stereo pair, in place.
    pub fn process_frame(&mut self, io: &mut [f32; 2], s: &Settings) {
        let d = s.depth.clamp(0.0, 1.0);
        let off = 0.5 * f64::from(s.stereo.clamp(0.0, 1.0));
        let inc = s.rate_hz / self.sr as f32;
        let max_step = 1.0 / (SQUARE_EDGE_MS * 0.001 * self.sr as f32).max(1.0);
        for ch in 0..2 {
            let raw = s
                .shape
                .at((self.lfo_phase + if ch == 1 { off } else { 0.0 }) as f32);
            let want = fma(-d, 1.0 - raw, 1.0);
            let g = &mut self.slewed[ch];
            if s.shape == Shape::Square {
                *g += (want - *g).clamp(-max_step, max_step);
            } else {
                *g = want;
            }
            io[ch] = io[ch] * *g * s.output;
        }
        self.lfo_phase += f64::from(inc);
        if self.lfo_phase >= 1.0 {
            self.lfo_phase -= 1.0;
        }
    }
}
