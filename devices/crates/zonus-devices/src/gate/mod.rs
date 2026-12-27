//! The gate, the ducker and the expander (C++ `GateEngine` and its three devices): one detector,
//! one envelope, the same attack / hold / release on the gain, and a gain law each. The gate pulls
//! the signal down by RANGE below the threshold, the ducker above it, the expander by `ratio - 1`
//! dB for every dB below, floored at RANGE. One gain for every channel (a gate opening per channel
//! would tear the image); HYST closes it lower than it opens; HOLD keeps it open after the signal
//! drops.
//!
//! Class B: the detector's envelope (0.1 ms / 15 ms) and
//! high pass are the textbook ones (`dynamics`); the rest is the C++ arithmetic.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::compressor::gain_to_db;
use crate::dynamics::detector::{self, Detector};
use crate::dynamics::envelope::Envelope;

pub mod editor;
pub mod mini;

pub const THRESHOLD: usize = 0;
pub const RANGE: usize = 1;
pub const ATTACK: usize = 2;
pub const HOLD: usize = 3;
pub const RELEASE: usize = 4;
pub const HYST: usize = 5;
pub const SC_FREQ: usize = 6;
pub const SC_LISTEN: usize = 7;
pub const SC_EXT: usize = 8;
/// The expander's only parameter of its own.
pub const RATIO: usize = 9;

/// The metering slot: the loudest the detector's envelope got in the last block, dB.
pub const DETECTOR_SLOT: usize = 0;

const DETECT_ATTACK_MS: f32 = 0.1;
const DETECT_RELEASE_MS: f32 = 15.0;

/// What the three devices disagree about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Law {
    Gate,
    Ducker,
    Expander,
}

/// Whether the detector is over the threshold: cross it to open, fall HYST further to close.
pub fn triggered(
    detector_db: f32,
    threshold_db: f32,
    hysteresis_db: f32,
    already_open: bool,
) -> bool {
    let hyst = hysteresis_db.max(0.0);
    if already_open {
        detector_db > threshold_db - hyst
    } else {
        detector_db > threshold_db
    }
}

/// The gate's (or, `ducking`, the ducker's) target gain in dB: 0 or RANGE.
pub fn gate_target_db(
    detector_db: f32,
    threshold_db: f32,
    range_db: f32,
    hysteresis_db: f32,
    ducking: bool,
    already_open: bool,
) -> f32 {
    let t = triggered(detector_db, threshold_db, hysteresis_db, already_open);
    if ducking != t { 0.0 } else { range_db }
}

/// The expander's target gain in dB: `ratio - 1` dB down for every dB below the threshold.
pub fn expander_target_db(detector_db: f32, threshold_db: f32, range_db: f32, ratio: f32) -> f32 {
    let below = (detector_db - threshold_db).min(0.0);
    range_db.max(below * (ratio.max(1.0) - 1.0))
}

impl Law {
    pub fn ducking(self) -> bool {
        self == Law::Ducker
    }

    /// The target gain for a detector level, from the parameter values (plain, definition order).
    pub fn target_db(self, params: &[f64], detector_db: f32, already_open: bool) -> f32 {
        let at = |k: usize| params[k] as f32;
        match self {
            Law::Gate | Law::Ducker => gate_target_db(
                detector_db,
                at(THRESHOLD),
                at(RANGE),
                at(HYST),
                self.ducking(),
                already_open,
            ),
            Law::Expander => expander_target_db(detector_db, at(THRESHOLD), at(RANGE), at(RATIO)),
        }
    }
}

const SIDECHAIN: [ParamSpec; 3] = detector::params();

/// The six shared parameters and the detector's, with the device's own default hold.
const fn shared(hold_ms: f64) -> [ParamSpec; 9] {
    [
        ParamSpec::float("threshold", "Threshold", -80.0, 0.0, -40.0)
            .with_step(0.1)
            .with_unit("dB"),
        ParamSpec::float("range", "Range", -80.0, 0.0, -60.0)
            .with_step(0.1)
            .with_unit("dB"),
        ParamSpec::float("attack", "Attack", 0.1, 200.0, 1.0)
            .with_step(0.01)
            .with_skew(0.4)
            .with_unit("ms"),
        ParamSpec::float("hold", "Hold", 0.0, 500.0, hold_ms)
            .with_step(1.0)
            .with_skew(0.5)
            .with_unit("ms"),
        ParamSpec::float("release", "Release", 5.0, 2000.0, 200.0)
            .with_step(1.0)
            .with_skew(0.4)
            .with_unit("ms"),
        ParamSpec::float("hyst", "Hysteresis", 0.0, 24.0, 3.0)
            .with_step(0.1)
            .with_unit("dB"),
        SIDECHAIN[0],
        SIDECHAIN[1],
        SIDECHAIN[2],
    ]
}

static GATE_PARAMS: [ParamSpec; 9] = shared(50.0);
static DUCKER_PARAMS: [ParamSpec; 9] = shared(30.0);
static EXPANDER_PARAMS: [ParamSpec; 10] = {
    let s = shared(0.0);
    [
        s[0],
        s[1],
        s[2],
        s[3],
        s[4],
        s[5],
        s[6],
        s[7],
        s[8],
        ParamSpec::float("ratio", "Ratio", 1.0, 20.0, 2.0)
            .with_step(0.01)
            .with_skew(0.4),
    ]
};

fn in_use(p: &[f64], input: usize) -> bool {
    input == 0 && p[SC_EXT] as f32 > 0.5
}

pub static GATE_DEF: DeviceDef = DeviceDef {
    id: "gate",
    name: "Gate",
    category: "Dynamics",
    features: &["audio-effect", "gate", "stereo"],
    params: &GATE_PARAMS,
    presets: Some(include_str!("../../../../resources/presets/gate.json")),
    create: || Box::new(GateEngine::new(Law::Gate)),
    editor: Some(&editor::GATE_EDITOR),
    sidechains: &["Sidechain"],
    sidechain_in_use: Some(in_use),
    gain_reduction: true,
    meter_slots: 1,
    mini_view: Some(mini::make_gate),
    ..DeviceDef::DEFAULTS
};

pub static DUCKER_DEF: DeviceDef = DeviceDef {
    id: "ducker",
    name: "Ducker",
    category: "Dynamics",
    features: &["audio-effect", "expander", "stereo"],
    params: &DUCKER_PARAMS,
    presets: Some(include_str!("../../../../resources/presets/ducker.json")),
    create: || Box::new(GateEngine::new(Law::Ducker)),
    editor: Some(&editor::DUCKER_EDITOR),
    sidechains: &["Sidechain"],
    sidechain_in_use: Some(in_use),
    gain_reduction: true,
    meter_slots: 1,
    mini_view: Some(mini::make_ducker),
    ..DeviceDef::DEFAULTS
};

pub static EXPANDER_DEF: DeviceDef = DeviceDef {
    id: "expander",
    name: "Expander",
    category: "Dynamics",
    features: &["audio-effect", "expander", "stereo"],
    params: &EXPANDER_PARAMS,
    presets: Some(include_str!("../../../../resources/presets/expander.json")),
    create: || Box::new(GateEngine::new(Law::Expander)),
    editor: Some(&editor::EXPANDER_EDITOR),
    sidechains: &["Sidechain"],
    sidechain_in_use: Some(in_use),
    gain_reduction: true,
    meter_slots: 1,
    mini_view: Some(mini::make_expander),
    ..DeviceDef::DEFAULTS
};

/// Every parameter's value now, in definition order.
pub fn values_of(device: &zonus_device_sdk::EditorContext) -> Vec<f64> {
    (0..device.params().len())
        .map(|i| device.value(i))
        .collect()
}

/// The law of the device with registry id `id`.
pub fn law_of(id: &str) -> Law {
    match id {
        "ducker" => Law::Ducker,
        "expander" => Law::Expander,
        _ => Law::Gate,
    }
}

/// Decibels as a gain, silence at -200 dB and below.
fn db_to_gain_200(db: f32) -> f32 {
    if db > -200.0 {
        10.0f32.powf(db * 0.05)
    } else {
        0.0
    }
}

/// The gain smoother's coefficient for `ms` (C++ `onePoleCoefficient`).
fn one_pole(ms: f32, sr: f64) -> f32 {
    let t = f64::from(ms).max(0.01) * 0.001;
    (-1.0 / (t * sr).max(1.0)).exp() as f32
}

pub struct GateEngine {
    law: Law,
    sr: f64,
    detector: Detector,
    envelope: Envelope,
    gain: f32,
    hold_counter: i32,
    open: bool,
}

impl GateEngine {
    pub fn new(law: Law) -> Self {
        Self {
            law,
            sr: 0.0,
            detector: Detector::default(),
            envelope: Envelope::default(),
            gain: 1.0,
            hold_counter: 0,
            open: false,
        }
    }
}

impl Processor for GateEngine {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = sample_rate;
        self.envelope.prepare(sample_rate, 1);
        self.envelope.set_attack_ms(DETECT_ATTACK_MS);
        self.envelope.set_release_ms(DETECT_RELEASE_MS);
        self.detector.prepare(sample_rate, 2);
        self.gain = 1.0;
        self.hold_counter = 0;
        self.open = false;
    }

    fn process(&mut self, block: &mut Block, params: &[f64]) {
        let sr = self.sr;
        if sr <= 0.0 {
            return;
        }
        let at = |k: usize| params[k] as f32;
        self.detector
            .begin_block(at(SC_FREQ), at(SC_LISTEN), at(SC_EXT));
        let monitor = self.detector.listening;
        let ducking = self.law.ducking();
        let thr_db = at(THRESHOLD);
        let hyst_db = at(HYST).max(0.0);
        let attack = one_pole(at(ATTACK), sr);
        let release = one_pole(at(RELEASE), sr);
        let hold = (at(HOLD).max(0.0) * 0.001 * sr as f32).round_ties_even() as i32;
        let chans = block.channels().min(2);
        let n = block.frames();
        let (mut min_gain, mut max_env) = (1.0f32, 0.0f32);
        let mut det = [0.0f32; 2];
        for i in 0..n {
            let mut peak = 0.0f32;
            for ch in 0..chans {
                let side = Detector::side(block, ch, i);
                let x = block.channel_mut(ch)[i];
                det[ch] = self.detector.feed(ch, x, side);
                peak = peak.max(det[ch].abs());
            }
            let env = self.envelope.process(0, peak);
            let env_db = gain_to_db(env, -200.0);
            max_env = max_env.max(env);
            self.open = triggered(env_db, thr_db, hyst_db, self.open);
            let want_open = ducking != self.open;
            if want_open {
                self.hold_counter = hold;
            } else if self.hold_counter > 0 {
                self.hold_counter -= 1;
            }
            let target_db = self.law.target_db(params, env_db, self.open);
            let target = if want_open || self.hold_counter > 0 {
                db_to_gain_200(target_db).max(1.0)
            } else {
                db_to_gain_200(target_db)
            };
            let coef = if target > self.gain { attack } else { release };
            self.gain = fma(self.gain - target, coef, target);
            for ch in 0..chans {
                let s = &mut block.channel_mut(ch)[i];
                *s = if monitor { det[ch] } else { *s * self.gain };
            }
            min_gain = min_gain.min(self.gain);
        }
        block.set_gain_reduction_db(gain_to_db(min_gain, -100.0));
        block.set_meter(DETECTOR_SLOT, gain_to_db(max_env, -100.0));
    }
}
