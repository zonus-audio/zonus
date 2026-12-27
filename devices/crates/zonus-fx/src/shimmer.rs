//! A shimmer: a reverb whose feedback is pitch-shifted, so the tail climbs; and the crossfaded
//! delay-line pitch shifter it uses (two read heads half a grain apart, raised-cosine weighted).
//! Ported from `devices/src/device/ShimmerDevice.cpp` and `PitchShifter.cpp`; the reverb inside is
//! Freeverb written from its published algorithm, so this is held to
//! the C++ device by behaviour rather than sample for sample.

use crate::freeverb::{self, Freeverb};
use zonus_dsp::biquad::{BUTTERWORTH_Q, Biquad, Coefficients};
use zonus_dsp::delay_line::FractionalDelayLine;

#[derive(Clone, Debug, Default)]
pub struct PitchShifter {
    line: FractionalDelayLine,
    offset: [f32; 2],
    grain: f32,
    max_grain: f32,
    step: f32,
}

impl PitchShifter {
    pub fn prepare(&mut self, sample_rate: f64, grain_ms: f32) {
        self.grain = ((sample_rate * f64::from(grain_ms) / 1000.0) as f32).max(16.0);
        self.max_grain = self.grain;
        self.line.prepare(2, (self.grain * 2.0).ceil() as usize + 4);
        self.offset = [self.grain * 0.5; 2];
    }

    /// Forgets what it heard; the read heads half a grain back.
    pub fn reset(&mut self) {
        self.line.reset();
        self.offset = [self.grain * 0.5; 2];
    }

    /// The grain after `prepare`, never longer than the one prepared (the line holds no more);
    /// a move under half a sample is ignored, a real one brings the heads into the new grain.
    pub fn set_grain_ms(&mut self, sample_rate: f64, grain_ms: f32) {
        let want = ((sample_rate * f64::from(grain_ms) / 1000.0) as f32).max(16.0);
        let next = want.min(self.max_grain);
        if (next - self.grain).abs() < 0.5 {
            return;
        }
        self.grain = next;
        for o in &mut self.offset {
            *o = o.abs() % self.grain;
        }
    }

    pub fn set_semitones(&mut self, semitones: f32) {
        self.step = 1.0 - 2.0f32.powf(semitones.clamp(-48.0, 48.0) / 12.0);
    }

    pub fn process(&mut self, ch: usize, x: f32) -> f32 {
        let g = self.grain;
        self.line.write(ch, x);
        let d1 = self.offset[ch];
        let d2 = (d1 + g * 0.5) % g;
        let window = |d: f32| 0.5 * (1.0 - (std::f32::consts::TAU * d / g).cos());
        let out = window(d1) * self.line.read(ch, d1) + window(d2) * self.line.read(ch, d2);
        let o = &mut self.offset[ch];
        *o += self.step;
        while *o < 0.0 {
            *o += g;
        }
        while *o >= g {
            *o -= g;
        }
        out
    }
}

/// The loop's feedback is delayed by a chunk, as the C++ device runs its loop in 64-sample chunks.
const CHUNK: usize = 64;
const MAX_FEEDBACK: f32 = 0.92;
const MAX_ROOM: f32 = 0.92;
const LOOP_SCALE: f32 = 0.55;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub shift_semitones: f32,
    pub feedback: f32,
    pub size: f32,
    pub damping: f32,
    pub low_cut_hz: f32,
    pub high_cut_hz: f32,
    pub width: f32,
    pub mix: f32,
    pub dry_coeff: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Shimmer {
    sr: f64,
    reverb: Freeverb,
    shifter: PitchShifter,
    low_cut: [Biquad; 2],
    high_cut: [Biquad; 2],
    cuts: (f32, f32),
    tail: Vec<[f32; 2]>,
    at: usize,
}

impl Shimmer {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = sample_rate;
        self.reverb.prepare(sample_rate);
        self.shifter.prepare(sample_rate, 80.0);
        self.cuts = (-1.0, -1.0);
        self.tail = vec![[0.0; 2]; CHUNK];
        self.at = 0;
        for f in self.low_cut.iter_mut().chain(&mut self.high_cut) {
            f.reset();
        }
    }

    pub fn process_frame(&mut self, io: &mut [f32; 2], s: &Settings) {
        if (s.low_cut_hz, s.high_cut_hz) != self.cuts {
            self.cuts = (s.low_cut_hz, s.high_cut_hz);
            let top = (self.sr * 0.45) as f32;
            let hp = Coefficients::high_pass(
                self.sr,
                f64::from(s.low_cut_hz.clamp(20.0, top)),
                BUTTERWORTH_Q,
            );
            let lp = Coefficients::low_pass(
                self.sr,
                f64::from(s.high_cut_hz.clamp(20.0, top)),
                BUTTERWORTH_Q,
            );
            for ch in 0..2 {
                self.low_cut[ch].c = hp;
                self.high_cut[ch].c = lp;
            }
        }
        self.shifter.set_semitones(s.shift_semitones);
        let filtering = s.low_cut_hz > 20.5 || s.high_cut_hz < 19500.0;
        let fb = s.feedback.clamp(0.0, MAX_FEEDBACK);
        let p = freeverb::Params {
            room_size: s.size * MAX_ROOM,
            damping: s.damping,
            width: s.width,
        };
        let i = self.at;
        let (wl, wr) = self
            .reverb
            .process(io[0] + self.tail[i][0], io[1] + self.tail[i][1], &p);
        for (ch, wet) in [wl, wr].into_iter().enumerate() {
            let mut v = self.shifter.process(ch, wet);
            if filtering {
                v = self.high_cut[ch].process(self.low_cut[ch].process(v));
            }
            self.tail[i][ch] = (v * fb * LOOP_SCALE).tanh();
            io[ch] = io[ch] * s.dry_coeff + wet * s.mix;
        }
        self.at = (i + 1) % CHUNK;
    }
}
