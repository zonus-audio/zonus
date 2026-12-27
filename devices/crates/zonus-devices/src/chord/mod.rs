//! The chord analyser for guitar (C++ `ChordDevice`): pass-through, it does not change the audio.
//! The mean of the channels goes to `detector.rs` (the C++ `ChordDetector`); the name, the twelve
//! pitch classes it found and how much of the sound they explain are metering slots for the editor,
//! which names the chord with CAPO's frets taken back off. SENS is the gate, STEADY how long a new
//! chord must hold before it is shown.
//!
//! Class A: all of it our own arithmetic.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};

pub mod detector;
pub mod editor;

use detector::{ChordDetector, ChordResult, Quality};

pub const CAPO: usize = 0;
pub const SENS: usize = 1;
pub const STEADY: usize = 2;

/// The metering slots: the result as numbers, the level, then the chroma.
pub const ROOT_SLOT: usize = 0;
pub const QUALITY_SLOT: usize = 1;
pub const BASS_SLOT: usize = 2;
pub const CONFIDENCE_SLOT: usize = 3;
pub const EXPLAINED_SLOT: usize = 4;
pub const VOICES_SLOT: usize = 5;
pub const LEVEL_SLOT: usize = 6;
pub const CHROMA_SLOT: usize = 7;
pub const SLOTS: usize = CHROMA_SLOT + 12;

static PARAMS: [ParamSpec; 3] = [
    ParamSpec::int("capo", "Capo", 0, 12, 0),
    ParamSpec::float("sens", "Sensitivity", -70.0, -20.0, -45.0)
        .with_step(0.5)
        .with_unit("dB"),
    ParamSpec::float("steady", "Steady", 50.0, 800.0, 300.0)
        .with_step(10.0)
        .with_unit("ms"),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "chord",
    name: "Chord Analyser",
    category: "Metering",
    features: &["analyzer", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/chord.json")),
    create: || Box::new(Chord::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: SLOTS,
    ..DeviceDef::DEFAULTS
};

/// The result as the editor reads it back from the slots `meter` gives.
pub fn result_from(meter: impl Fn(usize) -> f32) -> ChordResult {
    let root_pc = meter(ROOT_SLOT).round() as i32;
    let quality = Quality::from_index(meter(QUALITY_SLOT).round() as i32);
    let num_voices = meter(VOICES_SLOT).round() as i32;
    ChordResult {
        known: root_pc >= 0 && quality != Quality::None,
        root_pc,
        quality,
        // No voices, no bass (the device writes -1 then; a slot not yet written reads 0, C).
        bass_pc: if num_voices > 0 {
            meter(BASS_SLOT).round() as i32
        } else {
            -1
        },
        confidence: meter(CONFIDENCE_SLOT),
        explained: meter(EXPLAINED_SLOT),
        chroma: std::array::from_fn(|pc| meter(CHROMA_SLOT + pc)),
        num_voices,
    }
}

#[derive(Default)]
pub struct Chord {
    detector: ChordDetector,
    mono: Vec<f32>,
    last: Option<(f32, f32)>,
}

impl Chord {
    /// One block of the mono signal through the detector with `p`'s gate and hold: what `process`
    /// does once the channels are summed, and what a test drives.
    pub fn hear(&mut self, mono: &[f32], p: &[f64]) {
        let (sens, steady) = (p[SENS] as f32, p[STEADY] as f32);
        if self.last.is_none_or(|(s, _)| s != sens) {
            self.detector.set_gate_db(sens);
        }
        if self.last.is_none_or(|(_, t)| t != steady) {
            self.detector.set_steady_ms(steady);
        }
        self.last = Some((sens, steady));
        self.detector.process(mono);
    }

    pub fn detector(&self) -> &ChordDetector {
        &self.detector
    }
}

impl Processor for Chord {
    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        self.detector.prepare(sample_rate);
        self.mono = vec![0.0; (max_frames as usize).max(1)];
        self.last = None;
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let n = block.frames();
        let chans = block.channels();
        if chans == 0 || n == 0 || self.mono.len() < n {
            return;
        }
        for i in 0..n {
            let mut s = 0.0f32;
            for c in 0..chans {
                s += block.channel_mut(c)[i];
            }
            self.mono[i] = s / chans as f32;
        }
        let mono = std::mem::take(&mut self.mono);
        self.hear(&mono[..n], p);
        self.mono = mono;
        let r = self.detector.result();
        block.set_meter(ROOT_SLOT, r.root_pc as f32);
        block.set_meter(QUALITY_SLOT, r.quality.index() as f32);
        block.set_meter(BASS_SLOT, r.bass_pc as f32);
        block.set_meter(CONFIDENCE_SLOT, r.confidence);
        block.set_meter(EXPLAINED_SLOT, r.explained);
        block.set_meter(VOICES_SLOT, r.num_voices as f32);
        block.set_meter(LEVEL_SLOT, self.detector.level());
        for (pc, &c) in r.chroma.iter().enumerate() {
            block.set_meter(CHROMA_SLOT + pc, c);
        }
    }
}
