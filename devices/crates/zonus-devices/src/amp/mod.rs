//! The valve guitar amplifier (C++ `AmpDevice`), laid out stage for stage after the Marshall
//! JCM800 2203: a 12AX7 input stage (V1B), the gain control with its bright cap, a cold-biased
//! second triode (V1A), a third gain stage (V2A) behind the 470 k mixer resistor, a cathode
//! follower (V2B) into a passive tone stack, a master volume, and an EL34 push-pull output stage
//! inside a negative feedback loop with PRESENCE and RESONANCE, driving a speaker's impedance.
//! Each partition is a filter, a static nonlinearity and a filter, solved from the circuit
//! ([`triode_stage`], [`tone_stack`], [`power_amp`], [`crate::speaker_load`]). STACK changes the
//! tone stack's components only; the whole amplifier runs oversampled 2, 4 or 8 times.
//!
//! Class B for its oversampler alone: it runs on `zonus-fx`'s polyphase IIR oversampler (`iir_oversampler::MAX_QUALITY`, written from the
//! published algorithm, its design fitted to the frozen device's output). Every other stage is
//! our own arithmetic, ported as class A with clang's fused multiply-adds.
//!
//! As in C++, the latency is reported from the first block on (a fresh device says 0 until it has
//! processed, then asks for a restart), the oversampling factor choosing it; the three
//! oversamplers keep their own state, so a switch resumes the one switched to where it stopped --
//! until the host restarts the device for a new latency (2x <-> 4x or 8x moves it between 4 and
//! 6), which a real host does, and `activate` rebuilds all three, as the C++ `prepareToPlay` does.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;
use zonus_fx::iir_oversampler::{IirOversampler, MAX_QUALITY};

use crate::db::db_to_gain;

pub mod editor;
pub mod power_amp;
pub mod tone_stack;
pub mod tone_stacks;
pub mod triode_stage;

use power_amp::{FEEDBACK, PowerAmp};
use tone_stack::{ToneStack, ToneStackDesign};
use triode_stage::{Design, TriodeStage};

pub const INPUT: usize = 0;
pub const GAIN: usize = 1;
pub const BASS: usize = 2;
pub const MID: usize = 3;
pub const TREBLE: usize = 4;
pub const PRESENCE: usize = 5;
pub const RESONANCE: usize = 6;
pub const MASTER: usize = 7;
pub const STACK: usize = 8;
pub const SPEAKER: usize = 9;
pub const OUTPUT: usize = 10;
pub const OVERSAMPLING: usize = 11;

pub const INPUTS: [&str; 2] = ["High", "Low"];
pub const OVERSAMPLE: [&str; 3] = ["2x", "4x", "8x"];

/// The metering slots: how hard the preamp and the output stage are driven, 0..1 (display only).
pub const PREAMP_SLOT: usize = 0;
pub const POWER_SLOT: usize = 1;

/// How much of full scale reaches the first grid, in the volts the bias points are written in.
const GRID_VOLTS: f32 = 1.5;
/// The 470 k mixer resistor into the next grid.
const MIXER_DIVIDER: f32 = 0.5;
/// The gain control's divider: a 470 k attenuator with a 470 pF cap across it, into a 500 k pot.
const ATTEN_R: f32 = 470.0e3;
const POT_R: f32 = 500.0e3;
const BRIGHT: f32 = 470.0e-12;
/// Brings the hottest the amplifier gets under 0 dBFS.
const OUTPUT_TRIM: f32 = 0.24;
const TWO_PI: f32 = std::f32::consts::TAU;

/// An amp knob: 0 to 10 in tenths, because that is what is written on it.
const fn knob(key: &'static str, name: &'static str, default: f64) -> ParamSpec {
    ParamSpec::float(key, name, 0.0, 10.0, default).with_step(0.1)
}

static PARAMS: [ParamSpec; 12] = [
    ParamSpec::choice("input", "Input", &INPUTS, 0),
    knob("gain", "Gain", 5.0),
    knob("bass", "Bass", 5.0),
    knob("mid", "Middle", 5.0),
    knob("treble", "Treble", 6.0),
    knob("presence", "Presence", 4.0),
    knob("resonance", "Resonance", 3.0),
    knob("master", "Master", 5.0),
    ParamSpec::choice("stack", "Stack", &tone_stacks::NAMES, 0),
    ParamSpec::float("spkfreq", "Speaker", 55.0, 145.0, 85.0).with_step(1.0),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0).with_step(0.1),
    ParamSpec::choice("os", "Oversampling", &OVERSAMPLE, 2),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "amp",
    name: "Amp",
    category: "Colour",
    features: &["audio-effect", "distortion", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/amp.json")),
    create: || Box::new(Amp::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 2,
    ..DeviceDef::DEFAULTS
};

/// The tone stack the STACK parameter wires (C++ `currentDesign`).
pub fn design_of(p: &[f64]) -> &'static ToneStackDesign {
    tone_stacks::by_index(p[STACK] as f32 as i32)
}

/// 2x, 4x or 8x as the number of doublings.
fn stages_for(p: &[f64]) -> usize {
    ((p[OVERSAMPLING] as f32 as i32) + 1).clamp(1, 3) as usize
}

/// The stage designs, from the 2203's component values: each `bias` how far the operating point
/// sits from cutoff in grid volts.
fn v1b() -> Design {
    // 2.7 k bypassed by 0.68 uF: full gain above 87 Hz, a few dB less below.
    Design {
        gain: 55.0,
        bias: 1.4,
        headroom: 1.4,
        coupling_hz: 7.2,
        shelf_hz: 87.0,
        shelf_cut_db: -7.0,
        miller_hz: 13_000.0,
        ..Design::default()
    }
}

fn v1a() -> Design {
    // The cold clipper: 10 k unbypassed, near cutoff, breaking up early and asymmetrically.
    Design {
        gain: 12.0,
        bias: 0.35,
        headroom: 1.6,
        coupling_hz: 7.2,
        shelf_hz: 0.0,
        miller_hz: 6000.0,
        ..Design::default()
    }
}

fn v2a() -> Design {
    // 820 ohm, warm and high gain; the mixer resistor into the next Miller capacitance: 3.4 kHz.
    Design {
        gain: 22.0,
        bias: 1.1,
        headroom: 1.3,
        coupling_hz: 7.2,
        shelf_hz: 200.0,
        shelf_cut_db: -4.0,
        miller_hz: 3400.0,
        ..Design::default()
    }
}

fn follower() -> Design {
    // The cathode follower: no gain, its grid on the previous plate, so its bias in tens of volts.
    Design {
        gain: 1.0,
        bias: 25.0,
        headroom: 30.0,
        coupling_hz: 4.0,
        shelf_hz: 0.0,
        miller_hz: 20_000.0,
        ..Design::default()
    }
}

#[derive(Clone, Debug, Default)]
struct Channel {
    v1b: TriodeStage,
    v1a: TriodeStage,
    v2a: TriodeStage,
    follower: TriodeStage,
    stack: ToneStack,
    power: PowerAmp,
    bright_state: f32,
}

/// The larger, or `a` where neither is.
fn larger(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

pub struct Amp {
    rate: f64,
    /// The rate the stages run at: the host's until the first block, then the oversampled one.
    sr: f64,
    channels: usize,
    chans: [Channel; 2],
    over: Vec<IirOversampler>,
    reported_stages: usize,
    latency: u32,
    bright_alpha: f32,
    bright_zero: f32,
    bright_scale: f32,
    pre_drive: f32,
    power_drive: f32,
    last_bass: f32,
    last_mid: f32,
    last_treble: f32,
    last_stack: i32,
    last_stack_rate: f64,
    applied_rate: f64,
}

impl Default for Amp {
    fn default() -> Self {
        Self {
            rate: 48_000.0,
            sr: 48_000.0,
            channels: 2,
            chans: Default::default(),
            over: Vec::new(),
            reported_stages: 0,
            latency: 0,
            bright_alpha: 0.0,
            bright_zero: 0.0,
            bright_scale: 1.0,
            pre_drive: 0.0,
            power_drive: 0.0,
            last_bass: -1.0,
            last_mid: -1.0,
            last_treble: -1.0,
            last_stack: -1,
            last_stack_rate: 0.0,
            applied_rate: 0.0,
        }
    }
}

impl Amp {
    /// How hard the preamp was driven in the last block, 0..1.
    pub fn preamp_drive(&self) -> f32 {
        self.pre_drive
    }

    /// How hard the output stage was driven in the last block, 0..1.
    pub fn power_drive(&self) -> f32 {
        self.power_drive
    }

    /// Everything that is a function of the component values and the oversampled rate (C++
    /// `applySettings`, called when that rate changes).
    fn apply_settings(&mut self) {
        let sr = self.sr;
        for c in &mut self.chans {
            for s in [&mut c.v1b, &mut c.v1a, &mut c.v2a, &mut c.follower] {
                s.prepare(sr);
            }
            c.stack.prepare(sr);
            c.power.prepare(sr);
            c.v1b.set(v1b());
            c.v1a.set(v1a());
            c.v2a.set(v2a());
            c.follower.set(follower());
        }
        // The gain pot's divider with the bright cap: a zero at 1/(Ra C), a pole at
        // (Ra + Rp)/(Ra Rp C), the pot setting scaling the whole thing.
        let os_rate = sr as f32;
        let zero_hz = 1.0 / (TWO_PI * ATTEN_R * BRIGHT);
        let pole_hz = (ATTEN_R + POT_R) / (TWO_PI * ATTEN_R * POT_R * BRIGHT);
        let limit = os_rate * 0.45;
        let w = TWO_PI * (if limit < pole_hz { limit } else { pole_hz }) / os_rate;
        self.bright_alpha = w / (1.0 + w);
        self.bright_zero = pole_hz / larger(1.0, zero_hz);
        self.bright_scale = POT_R / (ATTEN_R + POT_R);
    }

    /// The block's settings (C++ `processBlock` before its loop); `None` when there is nothing
    /// to do.
    fn begin(&mut self, channels: usize, p: &[f64]) -> Option<Settings> {
        let channels = channels.min(self.channels);
        if channels == 0 || self.over.is_empty() {
            return None;
        }
        let stages = stages_for(p);
        if stages != self.reported_stages {
            self.reported_stages = stages;
            // Each oversampler worked its latency out when it was made: nothing is designed here.
            self.latency = self.over[stages - 1].latency();
        }

        let in_trim = if p[INPUT] as f32 as i32 == 1 {
            0.5
        } else {
            1.0
        };
        let gain_pos = p[GAIN] as f32 * 0.1;
        let master_pos = p[MASTER] as f32 * 0.1;
        let presence_pos = p[PRESENCE] as f32 * 0.1;
        let out_gain = db_to_gain(p[OUTPUT] as f32);
        // A log-taper volume control.
        let pot_a = if gain_pos < 0.0 {
            0.0
        } else {
            gain_pos.min(1.0).powf(2.2)
        };
        let m = master_pos.clamp(0.0, 1.0);
        let mast = m * m;

        self.sr = self.over[stages - 1].factor() as f64 * self.rate;
        if self.sr != self.applied_rate {
            self.apply_settings();
            self.applied_rate = self.sr;
            self.last_stack_rate = 0.0;
        }

        // The tone stack is re-derived only when a tone control has moved.
        let (b, mi, t) = (
            p[BASS] as f32 * 0.1,
            p[MID] as f32 * 0.1,
            p[TREBLE] as f32 * 0.1,
        );
        let sc = p[STACK] as f32 as i32;
        if b != self.last_bass
            || mi != self.last_mid
            || t != self.last_treble
            || sc != self.last_stack
            || self.sr != self.last_stack_rate
        {
            let design = tone_stacks::by_index(sc);
            for c in &mut self.chans {
                c.stack.set(design, t, mi, b);
            }
            self.last_bass = b;
            self.last_mid = mi;
            self.last_treble = t;
            self.last_stack = sc;
            self.last_stack_rate = self.sr;
        }
        let reso = p[RESONANCE] as f32 * 0.1;
        let speaker = p[SPEAKER] as f32;
        for c in &mut self.chans {
            c.power.set(mast, presence_pos, reso, speaker, FEEDBACK);
        }
        Some(Settings {
            channels,
            stages,
            in_trim,
            pot_a,
            out_gain,
        })
    }

    /// Channel `ch` up, through the amplifier at the oversampled rate, and down, in place; the
    /// loudest the preamp and the output stage got, raised in `hot`.
    fn run_channel(&mut self, ch: usize, io: &mut [f32], s: &Settings, hot: &mut [f32; 2]) {
        let (alpha, zero, scale) = (self.bright_alpha, self.bright_zero, self.bright_scale);
        let c = &mut self.chans[ch.min(1)];
        let os = &mut self.over[s.stages - 1];
        let [mut pre_hot, mut pow_hot] = *hot;
        for v in os.up(ch, io).iter_mut() {
            let mut x = *v * GRID_VOLTS * s.in_trim;
            x = c.v1b.process(x);
            // The gain control with the bright cap: a first-order shelf, its level the pot's.
            c.bright_state = fma(alpha, x - c.bright_state, c.bright_state);
            x = s.pot_a * scale * fma(zero, x - c.bright_state, c.bright_state);
            x = c.v1a.process(x);
            pre_hot = larger(pre_hot, x.abs() / 12.0);
            x = c.v2a.process(x * MIXER_DIVIDER);
            x = c.follower.process(x);
            x = c.stack.process(x);
            x = c.power.process(x);
            pow_hot = larger(pow_hot, x.abs());
            *v = x * OUTPUT_TRIM * s.out_gain;
        }
        os.down(ch, io);
        *hot = [pre_hot, pow_hot];
    }

    fn finish(&mut self, hot: [f32; 2]) {
        self.pre_drive = hot[0].clamp(0.0, 1.0);
        self.power_drive = hot[1].clamp(0.0, 1.0);
    }

    /// One block of `channels` (each as long as the block) through the amplifier: what `process`
    /// does with a host's block, for the tests to drive without one.
    pub fn render(&mut self, channels: &mut [Vec<f32>], p: &[f64]) {
        if channels.first().is_none_or(|c| c.is_empty()) {
            return;
        }
        let Some(s) = self.begin(channels.len(), p) else {
            return;
        };
        let mut hot = [0.0f32; 2];
        for (ch, io) in channels.iter_mut().enumerate().take(s.channels) {
            self.run_channel(ch, io, &s, &mut hot);
        }
        self.finish(hot);
    }
}

/// What `begin` worked out for a block.
struct Settings {
    channels: usize,
    stages: usize,
    in_trim: f32,
    pot_a: f32,
    out_gain: f32,
}

impl Processor for Amp {
    fn configure(&mut self, main_channels: usize) {
        self.channels = main_channels.max(1);
    }

    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        let rate = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.rate = rate;
        self.sr = rate;
        let block = (max_frames as usize).max(1);
        self.over = (1..=3)
            .map(|stages| IirOversampler::new(&MAX_QUALITY[..stages], self.channels, block))
            .collect();
        self.reported_stages = 0;
        self.last_bass = -1.0;
        self.last_mid = -1.0;
        self.last_treble = -1.0;
        self.last_stack = -1;
        self.last_stack_rate = 0.0;
        self.applied_rate = 0.0;
        for c in &mut self.chans {
            for s in [&mut c.v1b, &mut c.v1a, &mut c.v2a, &mut c.follower] {
                s.reset();
            }
            c.stack.reset();
            c.power.reset();
            c.bright_state = 0.0;
        }
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        if block.frames() == 0 {
            return;
        }
        let Some(s) = self.begin(block.channels(), p) else {
            return;
        };
        let mut hot = [0.0f32; 2];
        let mut ch = 0;
        block.each_channel(|io| {
            if ch < s.channels {
                self.run_channel(ch, io, &s, &mut hot);
            }
            ch += 1;
        });
        self.finish(hot);
        block.set_meter(PREAMP_SLOT, self.pre_drive);
        block.set_meter(POWER_SLOT, self.power_drive);
    }
}
