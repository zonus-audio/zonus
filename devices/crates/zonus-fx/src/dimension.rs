//! An ensemble in the manner of a dimension widener: the side high-passed so the bass stays in the
//! middle, and two short, slowly modulated delays of the mid decorrelating the channels into new side,
//! all scaled by the width. Ported from `devices/src/device/DimensionDevice.cpp`; its side high-pass is
//! the cookbook's, so it is compared by behaviour.

use zonus_dsp::biquad::{BUTTERWORTH_Q, Biquad, Coefficients};
use zonus_dsp::delay_line::FractionalDelayLine;

const BASE_MS: f32 = 6.0;
const SWEEP_MS: f32 = 4.0;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// 0..2: the side's gain.
    pub width: f32,
    /// Hz below which the side is removed; 20 or less is off.
    pub bass_mono_hz: f32,
    /// 0..1: how much decorrelated side is made from the mid.
    pub space: f32,
    pub rate_hz: f32,
    pub mix: f32,
    pub dry_coeff: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Dimension {
    sr: f64,
    side_high_pass: Biquad,
    last_bass_mono: f32,
    line: FractionalDelayLine,
    lfo_phase: [f64; 2],
}

impl Dimension {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = sample_rate;
        self.side_high_pass.reset();
        self.last_bass_mono = -1.0;
        self.line
            .prepare(2, (0.02 * sample_rate).ceil() as usize + 4);
        self.lfo_phase = [0.0, 0.25];
    }

    pub fn process_frame(&mut self, io: &mut [f32; 2], s: &Settings) {
        if (s.bass_mono_hz - self.last_bass_mono).abs() > 0.5 {
            self.side_high_pass.c = Coefficients::high_pass(
                self.sr,
                f64::from(s.bass_mono_hz).clamp(20.0, self.sr * 0.45),
                BUTTERWORTH_Q,
            );
            self.last_bass_mono = s.bass_mono_hz;
        }
        let (in_l, in_r) = (io[0], io[1]);
        let mid = 0.5 * (in_l + in_r);
        let mut side = 0.5 * (in_l - in_r);
        if s.bass_mono_hz > 20.5 {
            side = self.side_high_pass.process(side);
        }
        if s.space > 0.0 {
            self.line.write(0, mid);
            self.line.write(1, mid);
            let to = 0.001 * self.sr as f32;
            let at = |p: f64| SWEEP_MS.mul_add((p * std::f64::consts::TAU).sin() as f32, BASE_MS);
            let dl = self.line.read(0, at(self.lfo_phase[0]) * to);
            let dr = self.line.read(1, at(self.lfo_phase[1]) * to);
            side += 0.5 * s.space * (dl - dr);
        }
        side *= s.width;
        io[0] = in_l * s.dry_coeff + (mid + side) * s.mix;
        io[1] = in_r * s.dry_coeff + (mid - side) * s.mix;
        let inc = f64::from(s.rate_hz / self.sr as f32);
        for p in &mut self.lfo_phase {
            *p += inc;
            if *p >= 1.0 {
                *p -= 1.0;
            }
        }
    }
}
