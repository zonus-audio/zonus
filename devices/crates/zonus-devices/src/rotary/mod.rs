//! The rotary speaker (C++ `RotaryDevice`): a crossover into a horn and a drum, each a short delay
//! its rotor sweeps (the Doppler) and a level it swings, the two rotors turning opposite ways at
//! their own speeds, heard by two microphones up to half a turn apart. Flipping the speed is a ramp
//! whose time constant is HORN RAMP and DRUM RAMP: the horn arrives long before the drum, which is
//! the sound. The DSP is `zonus-fx::rotary`, the C++ arithmetic.
//!
//! Class B by the rule: it splits with `zonus-dsp`'s
//! Linkwitz-Riley (the crossover's and the
//! multiband's). The rotors, the delays, the gains and the mix are the C++ arithmetic.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_fx::rotary::{DRUM_HZ, HORN_HZ, Rotary, Settings};

pub mod editor;

pub const SPEED: usize = 0;
pub const HORN_RAMP: usize = 1;
pub const DRUM_RAMP: usize = 2;
pub const XOVER: usize = 3;
pub const DOPPLER: usize = 4;
pub const BALANCE: usize = 5;
pub const WIDTH: usize = 6;
pub const MIX: usize = 7;
pub const DRY_MUTE: usize = 8;

pub const SPEEDS: [&str; 3] = ["Stop", "Slow", "Fast"];

/// The metering slots the editor reads (C++ `hornAngle`, `drumAngle`, `hornRateHz`,
/// `drumRateHz`): where each rotor points at the end of the last block, in turns, and how fast it
/// turns, Hz.
pub const HORN_ANGLE_SLOT: usize = 0;
pub const DRUM_ANGLE_SLOT: usize = 1;
pub const HORN_RATE_SLOT: usize = 2;
pub const DRUM_RATE_SLOT: usize = 3;

static PARAMS: [ParamSpec; 9] = [
    ParamSpec::choice("speed", "Speed", &SPEEDS, 1),
    ParamSpec::float("hornaccel", "Horn Ramp", 0.05, 6.0, 1.0)
        .with_step(0.01)
        .with_skew(0.5),
    ParamSpec::float("drumaccel", "Drum Ramp", 0.05, 12.0, 4.0)
        .with_step(0.01)
        .with_skew(0.5),
    ParamSpec::float("xover", "Crossover", 200.0, 2000.0, 800.0)
        .with_step(1.0)
        .with_skew(0.5),
    ParamSpec::float("depth", "Doppler", 0.0, 1.0, 0.8).with_step(0.001),
    ParamSpec::float("balance", "Balance", -1.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("width", "Mic Width", 0.0, 1.0, 0.7).with_step(0.001),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "rotary",
    name: "Rotary",
    category: "Modulation",
    features: &["audio-effect", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/rotary.json")),
    create: || Box::new(RotaryDevice::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 4,
    ..DeviceDef::DEFAULTS
};

/// The speed the switch chooses: 0 stop, 1 slow, 2 fast (C++ `jlimit (0, 2, (int) value)`).
pub fn speed(p: &[f64]) -> usize {
    (p[SPEED] as f32 as i32).clamp(0, 2) as usize
}

/// The speeds the rotors head for, Hz (C++ `targetHornHz`, `targetDrumHz`).
pub fn targets(p: &[f64]) -> (f32, f32) {
    let s = speed(p);
    (HORN_HZ[s], DRUM_HZ[s])
}

#[derive(Default)]
pub struct RotaryDevice {
    rotary: Rotary,
    sr: f64,
}

impl Processor for RotaryDevice {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.rotary.prepare(self.sr, 1);
    }

    /// The C++ `prepareToPlay` starts each rotor at the speed the switch holds then.
    fn prime(&mut self, params: &[f64]) {
        self.rotary.start_at(speed(params));
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let at = |k: usize| p[k] as f32;
        let mix = at(MIX);
        let dry_gain = if at(DRY_MUTE) >= 0.5 { 0.0 } else { 1.0 };
        let s = Settings {
            speed: speed(p),
            horn_ramp: at(HORN_RAMP),
            drum_ramp: at(DRUM_RAMP),
            crossover_hz: at(XOVER),
            doppler: at(DOPPLER),
            balance: at(BALANCE),
            width: at(WIDTH),
            mix,
            dry_coeff: (1.0 - mix) * dry_gain,
        };
        for i in 0..n {
            let left = block.channel_mut(0)[i];
            // Mono: the C++ splits the one channel and hears both microphones from it; the second
            // split fed the same samples comes out the same.
            let right = if chans == 2 {
                block.channel_mut(1)[i]
            } else {
                left
            };
            let mut io = [left, right];
            self.rotary.process_frame(&mut io, &s);
            block.channel_mut(0)[i] = io[0];
            if chans == 2 {
                block.channel_mut(1)[i] = io[1];
            }
        }
        block.set_meter(HORN_ANGLE_SLOT, self.rotary.horn_angle());
        block.set_meter(DRUM_ANGLE_SLOT, self.rotary.drum_angle());
        block.set_meter(HORN_RATE_SLOT, self.rotary.horn_rate_hz());
        block.set_meter(DRUM_RATE_SLOT, self.rotary.drum_rate_hz());
    }
}
