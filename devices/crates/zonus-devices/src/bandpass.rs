//! A topology-preserving state-variable filter used for its band pass alone, normalised to unity
//! at its centre (C++ `BandpassSvf`), and the transfer function it realises, so a device that draws
//! its own response draws the filter. The formant's bank, the vocoder's analysis and carrier bands
//! and the tone match's analysis bank are made of it.
//!
//! The raw band pass of a state-variable filter has a gain of Q at its frequency; scaled by `1/Q`
//! its peak is 0 dB whatever the width, so a resonance control never doubles as a level control.
//! The centre is clamped to 5 Hz .. 0.45 of the rate, where `tan` stays tame. Our own C++
//! arithmetic, in its `f64` (class A), its multiply-adds fused where clang fuses them.

use zonus_dsp::contract::mul_add_f64 as fma;

#[derive(Clone, Copy, Debug)]
pub struct BandpassSvf {
    k: f64,
    a1: f64,
    a2: f64,
    a3: f64,
    ic1: f64,
    ic2: f64,
}

impl Default for BandpassSvf {
    fn default() -> Self {
        Self {
            k: 1.0,
            a1: 0.0,
            a2: 0.0,
            a3: 0.0,
            ic1: 0.0,
            ic2: 0.0,
        }
    }
}

impl BandpassSvf {
    pub fn set(&mut self, fc: f64, q: f64, sample_rate: f64) {
        let fc = fc.clamp(5.0, sample_rate * 0.45);
        let g = (std::f64::consts::PI * fc / sample_rate).tan();
        self.k = 1.0 / q.max(0.05);
        self.a1 = 1.0 / fma(g, g + self.k, 1.0);
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let v3 = f64::from(x) - self.ic2;
        let v1 = fma(self.a1, self.ic1, self.a2 * v3);
        let v2 = fma(self.a3, v3, fma(self.a2, self.ic1, self.ic2));
        self.ic1 = fma(2.0, v1, -self.ic1);
        self.ic2 = fma(2.0, v2, -self.ic2);
        (v1 * self.k) as f32
    }

    pub fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }
}

/// The same filter's transfer function at `hz`, (re, im): the bilinear transform of the analog
/// prototype, which the structure above realises sample by sample (C++ `bandpassResponse`).
pub fn bandpass_response(fc: f64, q: f64, hz: f64, sample_rate: f64) -> (f64, f64) {
    let fc = fc.clamp(5.0, sample_rate * 0.45);
    let g = (std::f64::consts::PI * fc / sample_rate).tan();
    let k = 1.0 / q.max(0.05);
    let w = std::f64::consts::TAU * hz / sample_rate;
    // z^-1 and z^-2.
    let (z1r, z1i) = (w.cos(), -w.sin());
    let (z2r, z2i) = (z1r * z1r - z1i * z1i, 2.0 * z1r * z1i);
    let (nr, ni) = (k * g * (1.0 - z2r), k * g * -z2i);
    let (c0, c1, c2) = (1.0 + k * g + g * g, 2.0 * g * g - 2.0, 1.0 - k * g + g * g);
    let (dr, di) = (c0 + c1 * z1r + c2 * z2r, c1 * z1i + c2 * z2i);
    let d2 = dr * dr + di * di;
    if d2 == 0.0 {
        return (0.0, 0.0);
    }
    ((nr * dr + ni * di) / d2, (ni * dr - nr * di) / d2)
}
