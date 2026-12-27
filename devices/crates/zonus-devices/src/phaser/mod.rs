//! The phaser (C++ `PhaserDevice`): a cascade of one-pole allpasses whose corner an LFO sweeps,
//! summed with the dry, with feedback from the end of the cascade. The notches exist only in the
//! sum, so the mix is their depth, deepest at a half. The DSP is `zonus-fx::phaser`, the C++
//! arithmetic.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_fx::phaser::{MAX_HZ, MIN_HZ, Phaser, STAGE_CHOICES, Settings};

pub mod editor;

pub const RATE: usize = 0;
pub const DEPTH: usize = 1;
pub const CENTRE: usize = 2;
pub const FEEDBACK: usize = 3;
pub const MIX: usize = 4;
pub const SPREAD: usize = 5;
pub const STAGES: usize = 6;
pub const DRY_MUTE: usize = 7;

/// The metering slots: where each channel's corner sits now, Hz.
pub const SWEEP_SLOT_L: usize = 0;
pub const SWEEP_SLOT_R: usize = 1;

static PARAMS: [ParamSpec; 8] = [
    ParamSpec::float("rate", "Rate", 0.02, 8.0, 0.35)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("depth", "Depth", 0.0, 1.0, 0.8).with_step(0.001),
    ParamSpec::float("centre", "Centre", MIN_HZ as f64, MAX_HZ as f64, 800.0)
        .with_skew(0.3)
        .with_unit("Hz"),
    ParamSpec::float("feedback", "Feedback", -0.9, 0.9, 0.4).with_step(0.001),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("spread", "Width", 0.0, 1.0, 0.4).with_step(0.001),
    ParamSpec::choice("stages", "Stages", &["4", "6", "8", "12"], 0),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "phaser",
    name: "Phaser",
    category: "Modulation",
    features: &["audio-effect", "phaser", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/phaser.json")),
    create: || Box::new(PhaserDevice::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 2,
    ..DeviceDef::DEFAULTS
};

/// The stage count a choice names (C++ `stagesForChoice`).
pub fn stages_for(value: f64) -> usize {
    STAGE_CHOICES[(value as f32 as i32).clamp(0, STAGE_CHOICES.len() as i32 - 1) as usize]
}

#[derive(Default)]
pub struct PhaserDevice {
    phaser: Phaser,
}

impl Processor for PhaserDevice {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.phaser.prepare(sample_rate);
    }

    fn process(&mut self, block: &mut Block, params: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let at = |k: usize| params[k] as f32;
        let mix = at(MIX);
        let dry_gain = if at(DRY_MUTE) >= 0.5 { 0.0 } else { 1.0 };
        let s = Settings {
            rate_hz: at(RATE),
            depth: at(DEPTH),
            centre_hz: at(CENTRE),
            feedback: at(FEEDBACK),
            mix,
            dry_coeff: (1.0 - mix) * dry_gain,
            spread: at(SPREAD),
            stages: stages_for(params[STAGES]),
        };
        for i in 0..n {
            let left = block.channel_mut(0)[i];
            let right = if chans == 2 {
                block.channel_mut(1)[i]
            } else {
                left
            };
            let mut io = [left, right];
            self.phaser.process_frame(&mut io, &s);
            block.channel_mut(0)[i] = io[0];
            if chans == 2 {
                block.channel_mut(1)[i] = io[1];
            }
        }
        block.set_meter(SWEEP_SLOT_L, self.phaser.sweep_now_hz(0));
        block.set_meter(SWEEP_SLOT_R, self.phaser.sweep_now_hz(1));
    }
}
