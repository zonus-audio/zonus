//! Gain: one linear gain, from silence to +24 dB.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};

use crate::db::{gain_db_label, parse_db_to_gain};
use crate::knob_panel::{KnobPanel, KnobSpec};

/// +24 dB as a linear gain.
const MAX_GAIN: f64 = 15.8489;

// LINEAR, and it stays linear: a saved project stores this value, so 1.0 has to go on meaning
// unity. SKEWED so unity sits at the middle of the travel, which is what makes the editor's
// bipolar arc honest.
static PARAMS: [ParamSpec; 1] = [ParamSpec::float("gain", "Gain", 0.0, MAX_GAIN, 1.0)
    .with_step(0.0001)
    .with_skew_centre(1.0)];

pub static DEF: DeviceDef = DeviceDef {
    id: "gain",
    name: "Gain",
    category: "Utility",
    features: &["audio-effect", "utility", "stereo"],
    params: &PARAMS,
    create: || Box::new(Gain),
    editor: Some(&EDITOR),
    ..DeviceDef::DEFAULTS
};

/// Gain's panel as its own type, for a test that builds it without a window.
pub fn editor() -> &'static KnobPanel {
    &EDITOR
}

/// One bipolar knob: unity is at the middle of its travel, so the arc out from the centre is the
/// honest picture of cut against boost. The read-out is decibels (the parameter stays linear).
static EDITOR: KnobPanel = KnobPanel {
    knobs: &[KnobSpec {
        key: "gain",
        caption: "GAIN",
        format: Some(|v| format!("{} dB", gain_db_label(v))),
        parse: Some(parse_db_to_gain),
        bipolar: true,
        choice: false,
        enabled_when: None,
    }],
};

pub struct Gain;

impl Processor for Gain {
    fn process(&mut self, block: &mut Block, params: &[f64]) {
        let gain = params[0] as f32;
        block.each_channel(|channel| {
            for s in channel {
                *s *= gain;
            }
        });
    }
}
