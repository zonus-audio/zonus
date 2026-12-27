//! One 12AX7 gain stage (C++ `TriodeStage.h`): a conditioning filter, a static nonlinearity and an
//! equalisation filter, every filter first order and taken from the circuit.
//!
//! - the coupling capacitor into the next grid leak, a gentle high pass (about 7 Hz);
//! - the cathode bypass capacitor, a low shelf (full gain above its corner, degenerated below);
//! - the triode itself: a three-halves power of the grid drive that stops dead below cutoff (the
//!   hard edge on one side, a smooth bend on the other, which is where the even harmonics come
//!   from), the grid side bent softly towards its conduction limit, and the stage inverting;
//! - grid conduction charging the coupling capacitor: a fast-attack, slow-release bias offset (the
//!   amplifier choking and coming back when hit hard);
//! - the plate load into the next stage's Miller capacitance, a low pass.
//!
//! Class A: the C++ arithmetic in `f32`, the multiply-adds clang fused (read off the reference's
//! disassembly of `TriodeStage::process`) written as `mul_add`.

use zonus_dsp::contract::mul_add as fma;

use crate::db::db_to_gain;

const TWO_PI: f32 = std::f32::consts::TAU;
/// How much of an overshoot past the headroom charges the bias offset per sample.
const BLOCK_CHARGE: f32 = 0.02;
/// How much of the headroom the grid-conduction bend occupies.
const GRID_KNEE: f32 = 0.30;

/// A stage's design: the small-signal gain, the operating point and the filters' corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Design {
    /// Small-signal gain of the stage.
    pub gain: f32,
    /// Distance from the operating point to cutoff: small is cold.
    pub bias: f32,
    /// How far the grid can swing the other way before it conducts.
    pub headroom: f32,
    /// Coupling capacitor into the next grid leak, Hz.
    pub coupling_hz: f32,
    /// Cathode bypass corner, Hz; 0 is unbypassed.
    pub shelf_hz: f32,
    /// How much gain is lost below that corner, dB.
    pub shelf_cut_db: f32,
    /// Plate load into the next stage's Miller capacitance, Hz.
    pub miller_hz: f32,
    /// Grid-leak recovery from a grid-conduction bias shift, ms.
    pub block_ms: f32,
}

impl Default for Design {
    fn default() -> Self {
        Self {
            gain: 30.0,
            bias: 1.0,
            headroom: 1.0,
            coupling_hz: 7.2,
            shelf_hz: 0.0,
            shelf_cut_db: -8.0,
            miller_hz: 12_000.0,
            block_ms: 30.0,
        }
    }
}

/// `s += k (x - s)`: a one-pole low pass's step, fused as clang fuses it.
#[inline(always)]
pub(crate) fn low_state(s: &mut f32, x: f32, k: f32) {
    *s = fma(k, x - *s, *s);
}

/// A one-pole low pass's coefficient at `hz` (C++ `onePole`), the corner held to 0.1 Hz..0.45 fs.
pub(crate) fn one_pole(sr: f64, hz: f32) -> f32 {
    let w = TWO_PI * clamp_corner(sr, hz) / sr as f32;
    w / (1.0 + w)
}

/// A one-pole high pass's coefficient at `hz` (C++ `highPassAlpha`).
pub(crate) fn high_pass_alpha(sr: f64, hz: f32) -> f32 {
    let w = TWO_PI * clamp_corner(sr, hz) / sr as f32;
    1.0 / (1.0 + w)
}

/// `jlimit (0.1f, (float) sr * 0.45f, hz)`.
fn clamp_corner(sr: f64, hz: f32) -> f32 {
    let hi = sr as f32 * 0.45;
    if hz < 0.1 {
        0.1
    } else if hi < hz {
        hi
    } else {
        hz
    }
}

#[derive(Clone, Debug)]
pub struct TriodeStage {
    sr: f64,
    design: Design,
    hp_coeff: f32,
    hp_state: f32,
    hp_prev: f32,
    shelf_coeff: f32,
    shelf_state: f32,
    shelf_gain: f32,
    lp_coeff: f32,
    lp_state: f32,
    block_release: f32,
    block_offset: f32,
    normalise: f32,
    quiescent: f32,
}

impl Default for TriodeStage {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            design: Design::default(),
            hp_coeff: 0.999,
            hp_state: 0.0,
            hp_prev: 0.0,
            shelf_coeff: 0.0,
            shelf_state: 0.0,
            shelf_gain: 1.0,
            lp_coeff: 0.5,
            lp_state: 0.0,
            block_release: 0.999,
            block_offset: 0.0,
            normalise: 1.5,
            quiescent: 1.0,
        }
    }
}

impl TriodeStage {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = sample_rate.max(1000.0);
        self.reset();
        self.set(self.design);
    }

    pub fn reset(&mut self) {
        self.hp_state = 0.0;
        self.hp_prev = 0.0;
        self.shelf_state = 0.0;
        self.lp_state = 0.0;
        self.block_offset = 0.0;
    }

    pub fn set(&mut self, d: Design) {
        self.design = d;
        self.hp_coeff = high_pass_alpha(self.sr, d.coupling_hz);
        self.shelf_coeff = if d.shelf_hz > 0.0 {
            one_pole(self.sr, d.shelf_hz)
        } else {
            0.0
        };
        self.shelf_gain = db_to_gain(d.shelf_cut_db);
        self.lp_coeff = one_pole(self.sr, d.miller_hz);
        // The offset builds over a few cycles; recovery is the grid-leak RC.
        self.block_release = (-1.0 / (0.001 * d.block_ms * self.sr as f32).max(1.0)).exp();
        self.normalise = 1.5 * d.bias.max(1.0e-4).sqrt();
        self.quiescent = d.bias * d.bias.max(0.0).sqrt();
    }

    pub fn designed(&self) -> &Design {
        &self.design
    }

    pub fn process(&mut self, x: f32) -> f32 {
        // The coupling capacitor: a high pass, and a gentle one on purpose.
        let hp = self.hp_coeff * (self.hp_state + x - self.hp_prev);
        self.hp_prev = x;
        self.hp_state = hp;

        // The cathode bypass: full gain above the corner, degenerated below it.
        let mut v = hp;
        if self.shelf_coeff > 0.0 {
            low_state(&mut self.shelf_state, hp, self.shelf_coeff);
            v = fma(self.shelf_state, self.shelf_gain, hp - self.shelf_state);
        }

        // Grid conduction shifts the bias.
        let grid = v - self.block_offset;
        let over = grid - self.design.headroom;
        if over > 0.0 {
            self.block_offset = fma(over, BLOCK_CHARGE, self.block_offset);
        }
        self.block_offset *= self.block_release;

        // The tube, then the plate load into the next Miller capacitance.
        let y = self.curve(grid) * self.design.gain;
        low_state(&mut self.lp_state, y, self.lp_coeff);
        self.lp_state
    }

    /// The static transfer curve, normalised to unity small-signal gain and already inverted.
    pub fn curve(&self, x: f32) -> f32 {
        let v = self.grid_limit(x + self.design.bias);
        let i = if v > 0.0 { v * v.sqrt() } else { 0.0 };
        -(i - self.quiescent) / self.normalise
    }

    /// Grid conduction as a soft approach to the limit: below the knee the value itself, above it
    /// an exponential towards the limit, continuous in value and slope.
    pub fn grid_limit(&self, u: f32) -> f32 {
        let lim = self.design.bias + self.design.headroom;
        let knee = (GRID_KNEE * self.design.headroom).max(1.0e-4);
        let t = lim - knee;
        if u <= t {
            return u;
        }
        // `lim - knee * exp (...)`, fused.
        fma(-knee, (-(u - t) / knee).exp(), lim)
    }
}
