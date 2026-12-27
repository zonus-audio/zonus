//! The bit crusher (C++ `BitCrusherDevice`): the word length cut to `bits` (a staircase of
//! 2^(bits-1) steps a side) and the sample rate cut by holding each captured sample for
//! `host rate / rate` samples. The DSP is `zonus-fx::saturation`'s crusher, the C++ arithmetic.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_fx::saturation::{CrushSettings, Crusher};

use crate::db::db_to_gain;

pub mod editor;

pub const BITS: usize = 0;
pub const RATE: usize = 1;
pub const MIX: usize = 2;
pub const OUTPUT: usize = 3;
pub const DRY_MUTE: usize = 4;

static PARAMS: [ParamSpec; 5] = [
    ParamSpec::float("bits", "Bit Depth", 1.0, 16.0, 8.0).with_step(0.01),
    ParamSpec::float("rate", "Sample Rate", 200.0, 200_000.0, 200_000.0)
        .with_step(1.0)
        .with_skew_centre(4000.0)
        .with_unit("Hz"),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "bitcrusher",
    name: "Bit Crusher",
    category: "Colour",
    features: &["audio-effect", "distortion", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!(
        "../../../../resources/presets/bitcrusher.json"
    )),
    create: || Box::new(BitCrusher::default()),
    editor: Some(&editor::EDITOR),
    ..DeviceDef::DEFAULTS
};

#[derive(Default)]
pub struct BitCrusher {
    crusher: Crusher,
    prepared: bool,
}

impl Processor for BitCrusher {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.crusher.prepare(sample_rate);
        self.prepared = sample_rate > 0.0;
    }

    fn process(&mut self, block: &mut Block, params: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if !self.prepared || chans == 0 || n == 0 {
            return;
        }
        let mix = params[MIX] as f32;
        let dry_gain = if params[DRY_MUTE] as f32 >= 0.5 {
            0.0
        } else {
            1.0
        };
        let s = CrushSettings {
            bits: params[BITS] as f32,
            rate_hz: params[RATE] as f32,
            mix,
            dry_coeff: (1.0 - mix) * dry_gain,
            output: db_to_gain(params[OUTPUT] as f32),
        };
        for i in 0..n {
            let left = block.channel_mut(0)[i];
            let right = if chans == 2 {
                block.channel_mut(1)[i]
            } else {
                left
            };
            let mut io = [left, right];
            self.crusher.process_frame(&mut io, &s);
            block.channel_mut(0)[i] = io[0];
            if chans == 2 {
                block.channel_mut(1)[i] = io[1];
            }
        }
    }
}
