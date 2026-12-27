//! Tremolo / Pan (C++ `TremoloDevice`): the level dipped by an LFO, the right channel up to half a
//! cycle behind the left (half a cycle is an auto-pan), the rate free or a note value of the host's
//! tempo. A square's edges are ramped over 1.5 ms so the chop does not click. The DSP is
//! `zonus-fx::tremolo`, the C++ arithmetic.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_fx::tremolo::{Settings, Shape, Tremolo};

use crate::db::db_to_gain;

pub mod editor;

pub const SYNC: usize = 0;
pub const RATE: usize = 1;
pub const DIV: usize = 2;
pub const DMOD: usize = 3;
pub const DEPTH: usize = 4;
pub const SHAPE: usize = 5;
pub const STEREO: usize = 6;
pub const OUTPUT: usize = 7;

pub const DIVISIONS: [&str; 6] = ["1/1", "1/2", "1/4", "1/8", "1/16", "1/32"];
pub const MODIFIERS: [&str; 3] = ["Straight", "Dotted", "Triplet"];
pub const SHAPES: [&str; 5] = ["Sine", "Triangle", "Square", "Saw Down", "Saw Up"];

/// The metering slots: each channel's gain now, the LFO's phase, the rate it runs at (Hz, resolved
/// from the note value when synced) and whether the host's tempo is known (1) or assumed (0).
pub const GAIN_SLOT_L: usize = 0;
pub const GAIN_SLOT_R: usize = 1;
pub const PHASE_SLOT: usize = 2;
pub const HZ_SLOT: usize = 3;
pub const TEMPO_KNOWN_SLOT: usize = 4;

static PARAMS: [ParamSpec; 8] = [
    // A tremolo is nearly always rhythmic.
    ParamSpec::bool("sync", "Tempo Sync", true),
    ParamSpec::float("rate", "Rate", 0.05, 20.0, 5.0)
        .with_skew(0.4)
        .with_unit("Hz"),
    ParamSpec::choice("div", "Division", &DIVISIONS, 3),
    ParamSpec::choice("dmod", "Division Mod", &MODIFIERS, 0),
    ParamSpec::float("depth", "Depth", 0.0, 1.0, 0.6).with_step(0.001),
    ParamSpec::choice("shape", "Shape", &SHAPES, 0),
    ParamSpec::float("stereo", "Stereo Phase", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("output", "Output", -12.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "tremolo",
    name: "Tremolo / Pan",
    category: "Modulation",
    features: &["audio-effect", "tremolo", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/tremolo.json")),
    create: || Box::new(TremoloDevice::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 5,
    ..DeviceDef::DEFAULTS
};

/// A note value in quarter notes (C++ `DelayDevice::divisionInBeats`): the division, dotted or
/// triplet.
pub fn division_in_beats(division: i32, modifier: i32) -> f64 {
    const BEATS: [f64; 6] = [4.0, 2.0, 1.0, 0.5, 0.25, 0.125];
    let base = BEATS[division.clamp(0, 5) as usize];
    match modifier.clamp(0, 2) {
        1 => base * 1.5,
        2 => base * 2.0 / 3.0,
        _ => base,
    }
}

/// The rate the LFO runs at: the free rate, or the note value at `bpm`.
pub fn resolved_hz(params: &[f64], bpm: f64) -> f32 {
    if params[SYNC] as f32 > 0.5 {
        let beats =
            division_in_beats(params[DIV] as f32 as i32, params[DMOD] as f32 as i32).max(1.0e-6);
        (bpm / 60.0 / beats) as f32
    } else {
        params[RATE] as f32
    }
}

/// The shape a parameter value names.
pub fn shape_of(value: f64) -> Shape {
    Shape::from_index((value as f32 as i32).clamp(0, 4))
}

#[derive(Default)]
pub struct TremoloDevice {
    tremolo: Tremolo,
}

impl Processor for TremoloDevice {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.tremolo.prepare(sample_rate);
    }

    fn process(&mut self, block: &mut Block, params: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let synced = params[SYNC] as f32 > 0.5;
        let tempo = block.tempo();
        let known = !synced || tempo.is_some();
        let hz = resolved_hz(params, tempo.unwrap_or(120.0));
        let s = Settings {
            rate_hz: hz,
            depth: params[DEPTH] as f32,
            shape: shape_of(params[SHAPE]),
            stereo: params[STEREO] as f32,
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
            self.tremolo.process_frame(&mut io, &s);
            block.channel_mut(0)[i] = io[0];
            if chans == 2 {
                block.channel_mut(1)[i] = io[1];
            }
        }
        block.set_meter(GAIN_SLOT_L, self.tremolo.gain_now(0));
        block.set_meter(GAIN_SLOT_R, self.tremolo.gain_now(1));
        block.set_meter(PHASE_SLOT, self.tremolo.phase() as f32);
        block.set_meter(HZ_SLOT, hz);
        block.set_meter(TEMPO_KNOWN_SLOT, if known { 1.0 } else { 0.0 });
    }
}
