//! The saturator (C++ `SaturationDevice`): seven memoryless shapes, gentle to harsh (`zonus-fx`'s
//! `saturation`), driven up to 36 dB, tilted by a bias for even harmonics, level-matched at a
//! reference amplitude when AUTO GAIN is on, a DC blocker on the wet only, and a mix against the
//! dry as it came in.
//!
//! OVERSAMPLING runs the shape at two or four times the rate on `zonus-fx`'s polyphase IIR
//! half-bands (`iir_oversampler::MAX_QUALITY`, the C++'s design found from its output), and the
//! device reports the latency that costs (4 or 6 samples), republished only when the choice moves
//! and from the first block on, as the C++ does. Each factor keeps its own oversampler, as the
//! C++ keeps one per factor; a factor chosen again resumes where it was left only until the host
//! restarts the device for the new latency, which a real host does, and `activate` resets both. The dry is not
//! delayed to meet the wet: the C++ does not either.
//!
//! Class B by the rule: for its oversampling (`iir_oversampler`).
//! Without oversampling it is the C++ arithmetic, class A.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;
use zonus_fx::iir_oversampler::{IirOversampler, MAX_QUALITY};
use zonus_fx::saturation::{Character, compensation, saturate};

use crate::db::db_to_gain;

pub mod editor;

pub const CHARACTER: usize = 0;
pub const DRIVE: usize = 1;
pub const BIAS: usize = 2;
pub const MIX: usize = 3;
pub const OUTPUT: usize = 4;
pub const AUTO_GAIN: usize = 5;
pub const OS: usize = 6;
pub const DRY_MUTE: usize = 7;

pub const CHARACTERS: [&str; 7] = [
    "Tape",
    "Tube",
    "Overdrive",
    "Diode",
    "Distortion",
    "Fuzz",
    "Fold",
];
pub const FACTORS: [&str; 3] = ["Off", "2x", "4x"];

/// Metering for the editor: the loudest input of the last block (linear) and the latency reported
/// (samples; 0 until the first block, as the C++ reports it).
pub const PEAK_SLOT: usize = 0;
pub const LATENCY_SLOT: usize = 1;

static PARAMS: [ParamSpec; 8] = [
    ParamSpec::choice("character", "Character", &CHARACTERS, 0),
    ParamSpec::float("drive", "Drive", 0.0, 36.0, 6.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("bias", "Bias", -0.9, 0.9, 0.0).with_step(0.001),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::bool("autogain", "Auto Gain", true),
    ParamSpec::choice("os", "Oversampling", &FACTORS, 1),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "saturation",
    name: "Saturation",
    category: "Colour",
    features: &["audio-effect", "distortion", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!(
        "../../../../resources/presets/saturation.json"
    )),
    create: || Box::new(Saturation::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 2,
    ..DeviceDef::DEFAULTS
};

/// The character the parameters choose (C++ `jlimit (0, 6, (int) value)`).
pub fn character(p: &[f64]) -> Character {
    Character::from_index((p[CHARACTER] as f32 as i32).clamp(0, 6))
}

/// The doublings OVERSAMPLING chooses: 0 off, 1 for 2x, 2 for 4x (C++ `stagesForChoice`).
pub fn stages(p: &[f64]) -> usize {
    (p[OS] as f32 as i32).clamp(0, 2) as usize
}

/// The drive as a linear gain (C++ `driveGain`).
pub fn drive_gain(p: &[f64]) -> f32 {
    db_to_gain(p[DRIVE] as f32)
}

/// The level correction AUTO GAIN applies (1 when off; C++ `compensationFor`).
pub fn auto_gain(p: &[f64]) -> f32 {
    if p[AUTO_GAIN] as f32 > 0.5 {
        compensation(character(p), drive_gain(p), p[BIAS] as f32)
    } else {
        1.0
    }
}

/// The curve the signal travels at `input`: the shape, the drive and the auto gain, as the audio
/// applies them (the editor draws this).
pub fn curve_at(p: &[f64], input: f32) -> f32 {
    saturate(character(p), input * drive_gain(p), p[BIAS] as f32) * auto_gain(p)
}

/// The DC blocker on the wet (C++ `DcBlocker`, a pole at about 5 Hz), its sum fused as clang
/// fuses the C++ expression.
#[derive(Clone, Copy, Debug, Default)]
struct DcBlocker {
    prev_in: f32,
    prev_out: f32,
}

impl DcBlocker {
    #[inline]
    fn tick(&mut self, x: f32, pole: f32) -> f32 {
        let y = fma(pole, self.prev_out, x - self.prev_in);
        self.prev_in = x;
        self.prev_out = y;
        y
    }
}

#[derive(Default)]
pub struct Saturation {
    /// [0] at 2x, [1] at 4x; made in `activate`.
    oversamplers: Vec<IirOversampler>,
    dry: [Vec<f32>; 2],
    dc: [DcBlocker; 2],
    dc_pole: f32,
    prepared: bool,
    /// The stages the latency was last published for; `None` until the first block.
    reported_stages: Option<usize>,
    latency: u32,
}

impl Processor for Saturation {
    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        let frames = (max_frames as usize).max(1);
        self.oversamplers = (1..=2)
            .map(|s| IirOversampler::new(&MAX_QUALITY[..s], 2, frames))
            .collect();
        self.dry = [vec![0.0; frames], vec![0.0; frames]];
        self.dc = [DcBlocker::default(); 2];
        self.dc_pole = 1.0 - (std::f64::consts::TAU * 5.0 / sample_rate.max(1.0)) as f32;
        self.prepared = sample_rate > 0.0;
        // The C++ republishes on the first block; what it reported before stays until then.
        self.reported_stages = None;
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames().min(self.dry[0].len());
        if !self.prepared || chans == 0 || n == 0 {
            return;
        }
        let c = character(p);
        let drive = drive_gain(p);
        let bias = p[BIAS] as f32;
        let wet = p[MIX] as f32;
        let dry_gain = if p[DRY_MUTE] as f32 >= 0.5 { 0.0 } else { 1.0 };
        let dry_coeff = (1.0 - wet) * dry_gain;
        let out = db_to_gain(p[OUTPUT] as f32);
        let comp = auto_gain(p);

        let stages = stages(p);
        if self.reported_stages != Some(stages) {
            self.reported_stages = Some(stages);
            // Each oversampler worked its latency out when it was made: nothing is designed here.
            self.latency = match stages {
                0 => 0,
                s => self.oversamplers[s - 1].latency(),
            };
        }
        block.set_meter(LATENCY_SLOT, self.latency as f32);

        let mut peak = 0.0f32;
        for ch in 0..chans {
            let input = &block.channel_mut(ch)[..n];
            self.dry[ch][..n].copy_from_slice(input);
            peak = input.iter().fold(peak, |m, v| m.max(v.abs()));
        }
        block.set_meter(PEAK_SLOT, peak);

        let shape = |x: &mut f32| *x = saturate(c, *x * drive, bias) * comp;
        for ch in 0..chans {
            let io = &mut block.channel_mut(ch)[..n];
            if stages > 0 {
                let os = &mut self.oversamplers[stages - 1];
                os.up(ch, io).iter_mut().for_each(shape);
                os.down(ch, io);
            } else {
                io.iter_mut().for_each(shape);
            }
            let dc = &mut self.dc[ch];
            for (o, d) in io.iter_mut().zip(&self.dry[ch][..n]) {
                let blocked = dc.tick(*o, self.dc_pole);
                *o = fma(blocked, wet, *d * dry_coeff) * out;
            }
        }
    }
}
