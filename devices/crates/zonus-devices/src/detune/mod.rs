//! The detune (C++ `DetuneDevice`): two shifted copies of the mono sum, one sharp and one flat by the
//! same few cents, panned apart by WIDTH and mixed under the dry. The dry is delayed by exactly the
//! shift's latency to meet them (a mix against an undelayed dry combs instead of thickening), and
//! that latency is what the host is told; QUALITY chooses it, switching between voices built for
//! every setting in `activate`.
//!
//! Class B: the engine is our translation of
//! signalsmith-stretch (`zonus-stretch`), whose FFT is not the C++'s. The mix around it is the C++'s
//! to the operation.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::db::db_to_gain;
use crate::knob_panel::{KnobPanel, KnobSpec};
use crate::shifters::{Voices, dry_coeff, quality_for, quality_param};

pub const CENTS: usize = 0;
pub const MIX: usize = 1;
pub const WIDTH: usize = 2;
pub const QUALITY: usize = 3;
pub const OUTPUT: usize = 4;
pub const DRYMUTE: usize = 5;

static PARAMS: [ParamSpec; 6] = [
    // In cents, the unit the effect is described in; up to a quarter tone either way.
    ParamSpec::float("cents", "Detune", 0.0, 50.0, 12.0)
        .with_step(0.1)
        .with_unit("ct"),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("width", "Width", 0.0, 1.0, 1.0).with_step(0.001),
    // A latency control, despite the name; Medium is the default.
    quality_param(1),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

fn percent(v: f64) -> String {
    format!("{}%", (v * 100.0).round() as i64)
}

fn cents(v: f64) -> String {
    format!("{v:.1} ct")
}

/// QUALITY as what it costs.
pub fn latency_label(v: f64) -> String {
    match v.round() as i64 {
        0 => "30 ms",
        1 => "60 ms",
        _ => "120 ms",
    }
    .to_string()
}

fn db(v: f64) -> String {
    format!("{v:.1} dB")
}

const fn knob(
    key: &'static str,
    caption: &'static str,
    format: fn(f64) -> String,
    bipolar: bool,
) -> KnobSpec {
    KnobSpec {
        key,
        caption,
        format: Some(format),
        parse: None,
        bipolar,
        choice: false,
        enabled_when: None,
    }
}

/// The C++ `KnobPanelView` the device makes, QUALITY a list.
static EDITOR: KnobPanel = KnobPanel {
    knobs: &[
        knob("cents", "Detune", cents, false),
        knob("width", "Width", percent, false),
        knob("mix", "Mix", percent, false),
        // The parameter's "Medium (60 ms)" overruns the cell: the list says what the choice costs.
        KnobSpec::choice("quality", "Quality", Some(latency_label)),
        knob("output", "Output", db, true),
    ],
};

/// The panel as its own type, for a test that builds it without a window.
pub fn editor() -> &'static KnobPanel {
    &EDITOR
}

pub static DEF: DeviceDef = DeviceDef {
    id: "detune",
    name: "Detune",
    category: "Pitch",
    features: &["audio-effect", "pitch-shifter", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/detune.json")),
    create: || Box::new(Detune::default()),
    editor: Some(&EDITOR),
    ..DeviceDef::DEFAULTS
};

/// The detune in cents the C++ reads: `jlimit (0, 50, value)`.
pub fn detune_cents(p: &[f64]) -> f32 {
    (p[CENTS] as f32).clamp(0.0, 50.0)
}

/// The gains of the near and the far voice on a side at `width`: constant power, so both voices in
/// the middle are as loud as both apart.
pub fn pan_gains(width: f32) -> (f32, f32) {
    let far = (0.5 * (1.0 + width)).sqrt();
    let near = (0.5 * (1.0 - width)).sqrt();
    (far, near)
}

#[derive(Default)]
pub struct Detune {
    /// Voice 0 sharp, voice 1 flat.
    voices: Voices,
}

impl Processor for Detune {
    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        let sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.voices
            .activate(sr, max_frames, 2, quality_for(PARAMS[QUALITY].default));
    }

    /// The C++ `prepareToPlay` builds the bank at the quality the parameter holds then.
    fn prime(&mut self, p: &[f64]) {
        self.voices.bank.select(quality_for(p[QUALITY]));
    }

    fn latency(&self) -> u32 {
        self.voices.latency()
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 || !self.voices.fits(n) {
            return;
        }
        // QUALITY moved: a switch to voices built for it; the SDK announces the new latency.
        // Nothing to re-apply: both voices are given the detune every block anyway.
        self.voices.bank.select(quality_for(p[QUALITY]));

        let c = detune_cents(p);
        self.voices.bank.voice(0).set_semitones(c / 100.0);
        self.voices.bank.voice(1).set_semitones(-c / 100.0);

        self.voices.take_input(block, chans, n);
        self.voices.shift(0, n);
        self.voices.shift(1, n);
        self.voices.delay_dry(chans, n);

        let (far, near) = pan_gains((p[WIDTH] as f32).clamp(0.0, 1.0));
        let m = (p[MIX] as f32).clamp(0.0, 1.0);
        let dry = dry_coeff(m, p[DRYMUTE]);
        let out = db_to_gain(p[OUTPUT] as f32);
        // Two voices summing into one output.
        let voice_g = m * 0.5;

        let v = &self.voices;
        let (up, down) = (&v.wet[0][..n], &v.wet[1][..n]);
        if chans == 1 {
            let o = block.channel_mut(0);
            for i in 0..n {
                o[i] = fma(v.dry[0][i], dry, (up[i] + down[i]) * voice_g) * out;
            }
            return;
        }
        let left = block.channel_mut(0);
        for i in 0..n {
            let wet = fma(up[i], far, down[i] * near);
            left[i] = fma(v.dry[0][i], dry, wet * voice_g) * out;
        }
        let right = block.channel_mut(1);
        for i in 0..n {
            let wet = fma(down[i], far, up[i] * near);
            right[i] = fma(v.dry[1][i], dry, wet * voice_g) * out;
        }
    }
}
