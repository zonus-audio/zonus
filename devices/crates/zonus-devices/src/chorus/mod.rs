//! The chorus and the flanger: one machine, a delay an LFO moves (`zonus-fx::modulated_delay`, the
//! C++ `ModulatedDelay`), set two ways (C++ `ChorusDevice`, `FlangerDevice`). A chorus sweeps a
//! longish delay with no feedback, so a static source gains the shimmer of detuned copies; a flanger
//! sweeps a short one with feedback, a comb whose teeth the feedback sharpens. Stereo is the two
//! channels' LFOs out of phase.
//!
//! The two share one editor (C++ `ModulationView`), [`editor`].

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_fx::modulated_delay::{ModulatedDelay, Settings};

pub mod editor;

/// The metering slots: where each channel's delay sits now, ms, for the editor's sweep.
pub const DELAY_SLOT_L: usize = 0;
pub const DELAY_SLOT_R: usize = 1;

/// A device's place in the shared machine: where its delay sits and whether it feeds back.
#[derive(Clone, Copy, Debug)]
pub struct Voicing {
    pub base_ms: f32,
    pub sweep_ms: f32,
    pub feedback: bool,
}

pub const CHORUS: Voicing = Voicing {
    base_ms: 22.0,
    sweep_ms: 8.0,
    feedback: false,
};

pub const FLANGER: Voicing = Voicing {
    base_ms: 4.0,
    sweep_ms: 3.5,
    feedback: true,
};

static CHORUS_PARAMS: [ParamSpec; 5] = [
    ParamSpec::float("rate", "Rate", 0.02, 8.0, 0.6)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("depth", "Depth", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("spread", "Width", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

static FLANGER_PARAMS: [ParamSpec; 6] = [
    ParamSpec::float("rate", "Rate", 0.02, 8.0, 0.4)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("depth", "Depth", 0.0, 1.0, 0.7).with_step(0.001),
    ParamSpec::float("feedback", "Feedback", -0.95, 0.95, 0.5).with_step(0.001),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("spread", "Width", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static CHORUS_DEF: DeviceDef = DeviceDef {
    id: "chorus",
    name: "Chorus",
    category: "Modulation",
    features: &["audio-effect", "chorus", "stereo"],
    params: &CHORUS_PARAMS,
    presets: Some(include_str!("../../../../resources/presets/chorus.json")),
    create: || Box::new(Modulation::new(CHORUS)),
    editor: Some(&editor::CHORUS_EDITOR),
    meter_slots: 2,
    ..DeviceDef::DEFAULTS
};

pub static FLANGER_DEF: DeviceDef = DeviceDef {
    id: "flanger",
    name: "Flanger",
    category: "Modulation",
    features: &["audio-effect", "flanger", "stereo"],
    params: &FLANGER_PARAMS,
    presets: Some(include_str!("../../../../resources/presets/flanger.json")),
    create: || Box::new(Modulation::new(FLANGER)),
    editor: Some(&editor::FLANGER_EDITOR),
    meter_slots: 2,
    ..DeviceDef::DEFAULTS
};

pub struct Modulation {
    voicing: Voicing,
    path: ModulatedDelay,
}

impl Modulation {
    pub fn new(voicing: Voicing) -> Self {
        Self {
            voicing,
            path: ModulatedDelay::default(),
        }
    }
}

impl Processor for Modulation {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.path
            .prepare(sample_rate, self.voicing.base_ms + self.voicing.sweep_ms);
    }

    fn process(&mut self, block: &mut Block, params: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        // The chorus has no feedback parameter: the flanger's sit one place later.
        let at = |k: usize| params[k] as f32;
        let (feedback, rest) = if self.voicing.feedback {
            (at(2), 3)
        } else {
            (0.0, 2)
        };
        let mix = at(rest);
        let dry_gain = if at(rest + 2) >= 0.5 { 0.0 } else { 1.0 };
        let s = Settings {
            base_ms: self.voicing.base_ms,
            sweep_ms: self.voicing.sweep_ms,
            depth: at(1),
            rate_hz: at(0),
            feedback,
            mix,
            dry_coeff: (1.0 - mix) * dry_gain,
            spread: at(rest + 1),
        };
        for i in 0..n {
            let left = block.channel_mut(0)[i];
            let right = if chans == 2 {
                block.channel_mut(1)[i]
            } else {
                left
            };
            let mut io = [left, right];
            self.path.process_frame(&mut io, &s);
            block.channel_mut(0)[i] = io[0];
            if chans == 2 {
                block.channel_mut(1)[i] = io[1];
            }
        }
        block.set_meter(DELAY_SLOT_L, self.path.current_delay_ms(0));
        block.set_meter(DELAY_SLOT_R, self.path.current_delay_ms(1));
    }
}
