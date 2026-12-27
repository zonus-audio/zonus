//! The ring modulator: the signal multiplied by a carrier, which splits every partial in two (C++
//! `RingModDevice`). A 440 Hz note against a 100 Hz carrier leaves as 340 and 540 Hz, partials of
//! nothing, which is why it sounds metallic, and why the editor draws the spectrum, input against
//! output.
//!
//! Depth is the AM to RM continuum, not an amount: the signal is multiplied by `1 - d + d * c`,
//! amplitude modulation at a low depth (the original partial stays, with sidebands around it) and
//! ring modulation at 1 (the carrier has no DC, so the original is gone).
//!
//! The carrier is band-limited: square and saw are corrected by PolyBLEP at their jumps, since a
//! naive one folds its harmonics above Nyquist back into the band as inharmonic partials that cannot
//! be told from the effect's own. The triangle stays naive: its harmonics fall as 1/k².
//!
//! The arithmetic is the C++ device's, in its types (the carrier in `f32`, the phase in `f64`), so
//! the two agree to the bit. Where clang fused a multiply into the add of the same expression (its
//! default `-ffp-contract=on`, on arm64 where the reference is built), the port writes the fused
//! multiply-add out (`zonus_dsp::contract::mul_add`): written plainly, those expressions were an ulp off.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

pub mod editor;

pub const MIN_HZ: f32 = 0.5;
pub const MAX_HZ: f32 = 5000.0;

pub const SHAPES: [&str; 4] = ["Sine", "Triangle", "Square", "Saw"];

// The parameters' places, in the contract's order.
pub const FREQ: usize = 0;
pub const SHAPE: usize = 1;
pub const DEPTH: usize = 2;
pub const SPREAD: usize = 3;
pub const MIX: usize = 4;
pub const DRY_MUTE: usize = 5;

/// The metering slot the carrier's phase (0..1) is published in, for the editor's marker.
pub const PHASE_SLOT: usize = 0;

static PARAMS: [ParamSpec; 6] = [
    // Logarithmic, and the range spans two effects: under about 20 Hz a tremolo that flips the
    // phase every cycle, above it the sidebands part and it becomes what people call ring mod.
    ParamSpec::float("freq", "Frequency", MIN_HZ as f64, MAX_HZ as f64, 220.0)
        .with_skew(0.25)
        .with_unit("Hz"),
    ParamSpec::choice("shape", "Carrier", &SHAPES, 0),
    ParamSpec::float("depth", "Depth", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("spread", "Width", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    // The C++ `Device`'s MUTE DRY, which every device with a dry path appends.
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "ringmod",
    name: "Ring Modulator",
    category: "Modulation",
    features: &["audio-effect", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/ringmod.json")),
    create: || Box::new(RingMod::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 1,
    ..DeviceDef::DEFAULTS
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Sine,
    Triangle,
    Square,
    Saw,
}

impl Shape {
    /// The shape a parameter value names (C++ `getShape`: truncated, clamped to the list).
    pub fn from_value(v: f64) -> Shape {
        match (v as f32 as i32).clamp(0, 3) {
            1 => Shape::Triangle,
            2 => Shape::Square,
            3 => Shape::Saw,
            _ => Shape::Sine,
        }
    }
}

/// PolyBLEP: a two-sample polynomial subtracted around a jump, which turns a naive step into an
/// approximately band-limited one. `t` is the phase from the jump, `inc` the phase increment.
fn poly_blep(t: f32, inc: f32) -> f32 {
    if inc <= 0.0 {
        return 0.0;
    }
    if t < inc {
        let x = t / inc;
        return fma(-x, x, x + x) - 1.0;
    }
    if t > 1.0 - inc {
        let x = (t - 1.0) / inc;
        return fma(x, x, x) + x + 1.0;
    }
    0.0
}

/// The carrier at `phase` (cycles; only the fraction counts), band-limited for the phase increment
/// `inc` (cycles a sample). The editor draws the carrier with this function too, so the picture is
/// what the audio runs on.
pub fn carrier(shape: Shape, phase: f32, inc: f32) -> f32 {
    let p = phase - phase.floor();
    match shape {
        Shape::Square => {
            let mut v = if p < 0.5 { 1.0 } else { -1.0 };
            // The rising edge at 0, the falling one at 1/2.
            v += poly_blep(p, inc);
            v -= poly_blep((p + 0.5) % 1.0, inc);
            v
        }
        Shape::Saw => fma(2.0, p, -1.0) - poly_blep(p, inc),
        Shape::Triangle => {
            if p < 0.5 {
                fma(4.0, p, -1.0)
            } else {
                fma(-4.0, p, 3.0)
            }
        }
        Shape::Sine => (p * std::f32::consts::TAU).sin(),
    }
}

#[derive(Default)]
pub struct RingMod {
    rate: f64,
    phase: f64,
}

impl Processor for RingMod {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.rate = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.phase = 0.0;
    }

    fn process(&mut self, block: &mut Block, params: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let shape = Shape::from_value(params[SHAPE]);
        let hz = (params[FREQ] as f32).clamp(MIN_HZ, MAX_HZ);
        let inc = hz / self.rate as f32;
        let d = (params[DEPTH] as f32).clamp(0.0, 1.0);
        let wet = params[MIX] as f32;
        let dry_gain = if params[DRY_MUTE] as f32 >= 0.5 {
            0.0
        } else {
            1.0
        };
        let dry = (1.0 - wet) * dry_gain;
        let off = 0.5 * f64::from((params[SPREAD] as f32).clamp(0.0, 1.0));

        for i in 0..n {
            for ch in 0..chans {
                let at = self.phase + if ch == 1 { off } else { 0.0 };
                let c = carrier(shape, at as f32, inc);
                // At d = 0 the carrier is a constant 1 and nothing happens; at 1 it is the carrier
                // alone, with no DC, so the original partial cancels.
                let m = fma(d, c, 1.0 - d);
                let x = &mut block.channel_mut(ch)[i];
                let input = *x;
                *x = fma(input, dry, input * m * wet);
            }
            self.phase += f64::from(inc);
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }
        }
        block.set_meter(PHASE_SLOT, self.phase as f32);
    }
}
