//! The plate (C++ `PlateDevice`): Dattorro's plate reverberator (`zonus-fx::plate`, the C++
//! `dsp/PlateReverb.h` held to it by `tests/fx.rs`) fed the mono sum, its width a mid/side scale on
//! the wet alone. The plate's size is set where it was prepared and moved without reallocating.
//!
//! Class A: our own DSP.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;
use zonus_fx::plate::{Params, PlateReverb};

use crate::knob_panel::{KnobPanel, KnobSpec};

pub const MAX_SIZE: f32 = 2.5;

pub const PREDELAY: usize = 0;
pub const SIZE: usize = 1;
pub const DECAY: usize = 2;
pub const DIFFUSION: usize = 3;
pub const BANDWIDTH: usize = 4;
pub const DAMPING: usize = 5;
pub const MOD_DEPTH: usize = 6;
pub const MOD_RATE: usize = 7;
pub const WIDTH: usize = 8;
pub const MIX: usize = 9;
pub const DRY_MUTE: usize = 10;

static PARAMS: [ParamSpec; 11] = [
    ParamSpec::float("predelay", "Pre-delay", 0.0, 250.0, 0.0)
        .with_step(0.1)
        .with_unit("ms"),
    ParamSpec::float("size", "Size", 0.25, MAX_SIZE as f64, 1.0).with_step(0.01),
    ParamSpec::float("decay", "Decay", 0.2, 20.0, 2.0)
        .with_step(0.01)
        .with_skew(0.35)
        .with_unit("s"),
    ParamSpec::float("diffusion", "Diffusion", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("bandwidth", "Bandwidth", 500.0, 20_000.0, 9000.0)
        .with_step(1.0)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("damping", "Damping", 500.0, 20_000.0, 6000.0)
        .with_step(1.0)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("moddepth", "Mod Depth", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("modrate", "Mod Rate", 0.05, 5.0, 1.0)
        .with_step(0.01)
        .with_skew(0.5)
        .with_unit("Hz"),
    ParamSpec::float("width", "Width", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 0.35).with_step(0.001),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

fn ms(v: f64) -> String {
    crate::delay::editor::ms_label(v)
}
fn sec(v: f64) -> String {
    if v < 10.0 {
        format!("{v:.2} s")
    } else {
        format!("{v:.1} s")
    }
}
fn hz(v: f64) -> String {
    crate::delay::editor::hz_label(v)
}
fn pct(v: f64) -> String {
    crate::editor_kit::percent_of(v)
}
fn times(v: f64) -> String {
    format!("{v:.2}\u{d7}")
}
fn rate(v: f64) -> String {
    format!("{v:.2} Hz")
}

const fn spec(key: &'static str, caption: &'static str, format: fn(f64) -> String) -> KnobSpec {
    KnobSpec {
        key,
        caption,
        format: Some(format),
        parse: None,
        bipolar: false,
        choice: false,
        enabled_when: None,
    }
}

static EDITOR: KnobPanel = KnobPanel {
    knobs: &[
        spec("predelay", "PRE-DELAY", ms),
        spec("size", "SIZE", times),
        spec("decay", "DECAY", sec),
        spec("diffusion", "DIFFUSION", pct),
        spec("bandwidth", "BANDWIDTH", hz),
        spec("damping", "DAMPING", hz),
        spec("moddepth", "MOD DEPTH", pct),
        spec("modrate", "MOD RATE", rate),
        spec("width", "WIDTH", pct),
        spec("mix", "MIX", pct),
    ],
};

pub fn editor() -> &'static KnobPanel {
    &EDITOR
}

pub static DEF: DeviceDef = DeviceDef {
    id: "plate",
    name: "Plate",
    category: "Time",
    features: &["audio-effect", "reverb", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/plate.json")),
    create: || Box::new(Plate::default()),
    editor: Some(&EDITOR),
    ..DeviceDef::DEFAULTS
};

#[derive(Default)]
pub struct Plate {
    rate: f64,
    size: f32,
    plate: PlateReverb,
}

impl Processor for Plate {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.rate = sample_rate.max(8000.0);
    }

    fn prime(&mut self, p: &[f64]) {
        // Where the C++ prepares it: at the size the parameter holds then.
        self.size = p[SIZE] as f32;
        self.plate = PlateReverb::default();
        self.plate.prepare(self.rate, self.size, MAX_SIZE);
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let at = |k: usize| p[k] as f32;
        let want = at(SIZE);
        if (want - self.size).abs() > 1.0e-4 {
            self.plate.set_size(want);
            self.size = want;
        }
        self.plate.set_params(&Params {
            predelay_ms: at(PREDELAY),
            size: want,
            decay_seconds: at(DECAY),
            diffusion: at(DIFFUSION),
            bandwidth_hz: at(BANDWIDTH),
            damping_hz: at(DAMPING),
            mod_depth: at(MOD_DEPTH),
            mod_rate_hz: at(MOD_RATE),
        });
        let chans = block.channels();
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let m = at(MIX).clamp(0.0, 1.0);
        let dry = (1.0 - m) * if at(DRY_MUTE) >= 0.5 { 0.0 } else { 1.0 };
        let w = at(WIDTH).clamp(0.0, 1.0);
        for i in 0..n {
            let in_l = block.channel_mut(0)[i];
            let in_r = if chans > 1 {
                block.channel_mut(1)[i]
            } else {
                in_l
            };
            let mono = if chans > 1 { 0.5 * (in_l + in_r) } else { in_l };
            let (wl, wr) = self.plate.process_sample(mono);
            let mid = 0.5 * (wl + wr);
            let side = 0.5 * (wl - wr) * w;
            block.channel_mut(0)[i] = fma(in_l, dry, (mid + side) * m);
            if chans > 1 {
                block.channel_mut(1)[i] = fma(in_r, dry, (mid - side) * m);
            }
        }
    }
}
