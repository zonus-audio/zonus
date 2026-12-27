//! The compressor (C++ `Compressor`): feed-forward, threshold / ratio / knee / attack / release /
//! makeup, with a detector that can listen to the sidechain and high-pass what it hears. The
//! detector's envelope (peak, attack and release) drives a gain computer, [`transfer_db`], which
//! the editor's plot and the mini view draw too, so no picture drifts from the sound.
//!
//! Class B: the envelope and the detector's high pass are
//! textbook ones (`dynamics`); the rest is the C++ arithmetic.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};

use crate::db::db_to_gain;
use crate::dynamics::detector::{self, Detector};
use crate::dynamics::envelope::Envelope;

pub mod editor;
pub mod mini;

pub const THRESHOLD: usize = 0;
pub const RATIO: usize = 1;
pub const KNEE: usize = 2;
pub const ATTACK: usize = 3;
pub const RELEASE: usize = 4;
pub const MAKEUP: usize = 5;
pub const SC_FREQ: usize = 6;
pub const SC_LISTEN: usize = 7;
pub const SC_EXT: usize = 8;

/// The metering slot: the loudest the detector's envelope got in the last block, dB (-100 silent).
pub const DETECTOR_SLOT: usize = 0;

const SIDECHAIN: [ParamSpec; 3] = detector::params();

static PARAMS: [ParamSpec; 9] = [
    ParamSpec::float("threshold", "Threshold", -60.0, 0.0, -18.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("ratio", "Ratio", 1.0, 20.0, 4.0)
        .with_step(0.01)
        .with_skew(0.4),
    ParamSpec::float("knee", "Knee", 0.0, 24.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("attack", "Attack", 0.1, 200.0, 10.0)
        .with_step(0.01)
        .with_skew(0.4)
        .with_unit("ms"),
    ParamSpec::float("release", "Release", 5.0, 1000.0, 100.0)
        .with_step(0.1)
        .with_skew(0.4)
        .with_unit("ms"),
    ParamSpec::float("makeup", "Makeup", -12.0, 24.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    SIDECHAIN[0],
    SIDECHAIN[1],
    SIDECHAIN[2],
];

pub static DEF: DeviceDef = DeviceDef {
    id: "compressor",
    name: "Compressor",
    category: "Dynamics",
    features: &["audio-effect", "compressor", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!(
        "../../../../resources/presets/compressor.json"
    )),
    create: || Box::new(Compressor::default()),
    editor: Some(&editor::EDITOR),
    sidechains: &["Sidechain"],
    sidechain_in_use: Some(|p, input| input == 0 && p[SC_EXT] as f32 > 0.5),
    gain_reduction: true,
    meter_slots: 1,
    mini_view: Some(mini::make),
    ..DeviceDef::DEFAULTS
};

/// The output level (dB) for an input level (dB) through the gain computer: through below the
/// knee, the excess divided by the ratio above it, a quadratic join across a knee of `knee_db`
/// (continuous in value and slope; 0 is a hard knee). Ratios below 1:1 are 1:1.
pub fn transfer_db(
    input_db: f32,
    threshold_db: f32,
    ratio: f32,
    makeup_db: f32,
    knee_db: f32,
) -> f32 {
    let r = ratio.max(1.0);
    let w = knee_db.max(0.0);
    let over = input_db - threshold_db;
    let out = if w <= 0.0 {
        if over <= 0.0 {
            input_db
        } else {
            threshold_db + over / r
        }
    } else if over <= -w * 0.5 {
        input_db
    } else if over >= w * 0.5 {
        threshold_db + over / r
    } else {
        let t = over + w * 0.5;
        input_db + (1.0 / r - 1.0) * t * t / (2.0 * w)
    };
    out + makeup_db
}

/// Decibels as a gain, silence at `floor` dB and below.
fn db_to_gain_floor(db: f32, floor: f32) -> f32 {
    if db > floor {
        10.0f32.powf(db * 0.05)
    } else {
        0.0
    }
}

/// A gain in decibels, never below `floor`.
pub fn gain_to_db(g: f32, floor: f32) -> f32 {
    if g > 0.0 {
        floor.max(g.log10() * 20.0)
    } else {
        floor
    }
}

#[derive(Default)]
pub struct Compressor {
    envelope: Envelope,
    detector: Detector,
    channels: usize,
    prepared: bool,
}

impl Processor for Compressor {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.channels = 2;
        self.envelope.prepare(sample_rate, self.channels);
        self.detector.prepare(sample_rate, self.channels);
        self.prepared = true;
    }

    fn process(&mut self, block: &mut Block, params: &[f64]) {
        let at = |k: usize| params[k] as f32;
        let thr_db = at(THRESHOLD);
        let r = at(RATIO).max(1.0);
        let knee_db = at(KNEE).max(0.0);
        self.envelope.set_attack_ms(at(ATTACK));
        self.envelope.set_release_ms(at(RELEASE));
        let thr_lin = db_to_gain_floor(thr_db, -200.0);
        let thr_inv = 1.0 / thr_lin;
        let r_inv = 1.0 / r;
        let chans = block.channels().min(self.channels);
        let n = block.frames();
        let (mut min_gain, mut max_env) = (1.0f32, 0.0f32);
        self.detector
            .begin_block(at(SC_FREQ), at(SC_LISTEN), at(SC_EXT));
        let monitor = self.detector.listening;
        for ch in 0..chans {
            for i in 0..n {
                let side = Detector::side(block, ch, i);
                let x = block.channel_mut(ch)[i];
                let det = self.detector.feed(ch, x, side);
                let env = self.envelope.process(ch, det);
                let gain = if knee_db <= 0.0 {
                    if env < thr_lin {
                        1.0
                    } else {
                        (env * thr_inv).powf(r_inv - 1.0)
                    }
                } else {
                    let env_db = gain_to_db(env, -200.0);
                    db_to_gain(transfer_db(env_db, thr_db, r, 0.0, knee_db) - env_db)
                };
                block.channel_mut(ch)[i] = if monitor { det } else { x * gain };
                min_gain = min_gain.min(gain);
                max_env = max_env.max(env);
            }
        }
        block.set_gain_reduction_db(gain_to_db(min_gain, -60.0));
        block.set_meter(DETECTOR_SLOT, gain_to_db(max_env, -100.0));
        if !monitor {
            let g = db_to_gain(at(MAKEUP));
            if g != 1.0 {
                block.each_channel(|c| c.iter_mut().for_each(|s| *s *= g));
            }
        }
    }
}
