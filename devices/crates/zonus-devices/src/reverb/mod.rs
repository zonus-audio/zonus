//! The reverb (C++ `ReverbDevice`): Jezar's Freeverb (public domain, 2000), eight damped combs in
//! parallel then four allpasses in series per channel, the right side's lines 23 samples longer,
//! every length scaled from 44.1 kHz. Freeverb's own controls: room size, damping, width, and a
//! wet and a dry level (scaled by 3 and 2, as the algorithm has them). The damping, the feedback and
//! the three gains glide to a new value over 10 ms. A mono insert runs the left combs alone.
//!
//! Class B: written from the published
//! algorithm, its multiply-adds fused where clang fuses the C++.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::delay::Ramp;
use crate::knob_panel::{KnobPanel, KnobSpec};

pub const ROOM_SIZE: usize = 0;
pub const DAMPING: usize = 1;
pub const WIDTH: usize = 2;
pub const WET: usize = 3;
pub const DRY: usize = 4;
pub const DRY_MUTE: usize = 5;

const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
const SPREAD: usize = 23;
const GLIDE_SECONDS: f64 = 0.01;

static PARAMS: [ParamSpec; 6] = [
    ParamSpec::float("roomSize", "Room Size", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("damping", "Damping", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("width", "Width", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("wet", "Wet", 0.0, 1.0, 0.33).with_step(0.001),
    ParamSpec::float("dry", "Dry", 0.0, 1.0, 0.4).with_step(0.001),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

fn percent(v: f64) -> String {
    crate::editor_kit::percent_of(v)
}

static EDITOR: KnobPanel = KnobPanel {
    knobs: &[
        KnobSpec {
            key: "roomSize",
            caption: "SIZE",
            format: Some(percent),
            parse: None,
            bipolar: false,
            choice: false,
            enabled_when: None,
        },
        KnobSpec {
            key: "damping",
            caption: "DAMPING",
            format: Some(percent),
            parse: None,
            bipolar: false,
            choice: false,
            enabled_when: None,
        },
        KnobSpec {
            key: "width",
            caption: "WIDTH",
            format: Some(percent),
            parse: None,
            bipolar: false,
            choice: false,
            enabled_when: None,
        },
        KnobSpec {
            key: "wet",
            caption: "WET",
            format: Some(percent),
            parse: None,
            bipolar: false,
            choice: false,
            enabled_when: None,
        },
        KnobSpec {
            key: "dry",
            caption: "DRY",
            format: Some(percent),
            parse: None,
            bipolar: false,
            choice: false,
            enabled_when: None,
        },
    ],
};

pub fn editor() -> &'static KnobPanel {
    &EDITOR
}

pub static DEF: DeviceDef = DeviceDef {
    id: "reverb",
    name: "Reverb",
    category: "Time",
    features: &["audio-effect", "reverb", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/reverb.json")),
    create: || Box::new(Reverb::default()),
    editor: Some(&EDITOR),
    ..DeviceDef::DEFAULTS
};

#[derive(Clone, Debug, Default)]
struct Comb {
    buf: Vec<f32>,
    at: usize,
    last: f32,
}

impl Comb {
    fn process(&mut self, x: f32, damp: f32, feedback: f32) -> f32 {
        let out = self.buf[self.at];
        self.last = fma(out, 1.0 - damp, self.last * damp);
        self.buf[self.at] = fma(self.last, feedback, x);
        self.at = (self.at + 1) % self.buf.len();
        out
    }
}

#[derive(Clone, Debug, Default)]
struct Allpass {
    buf: Vec<f32>,
    at: usize,
}

impl Allpass {
    fn process(&mut self, x: f32) -> f32 {
        let held = self.buf[self.at];
        self.buf[self.at] = fma(held, 0.5, x);
        self.at = (self.at + 1) % self.buf.len();
        held - x
    }
}

/// The five values the gains and the combs glide to.
#[derive(Clone, Copy, Debug)]
struct Targets {
    damping: f32,
    feedback: f32,
    dry: f32,
    wet1: f32,
    wet2: f32,
}

impl Targets {
    /// Freeverb's mapping of its controls.
    fn of(room: f32, damping: f32, width: f32, wet: f32, dry: f32) -> Self {
        let wet = wet * 3.0;
        Targets {
            damping: damping * 0.4,
            feedback: room * 0.28 + 0.7,
            dry: dry * 2.0,
            wet1: 0.5 * wet * (1.0 + width),
            wet2: 0.5 * wet * (1.0 - width),
        }
    }
}

/// Freeverb with its gliding controls: what the reverb device runs, and the room inside the
/// shimmer's loop.
pub struct Room {
    combs: [[Comb; 8]; 2],
    allpasses: [[Allpass; 4]; 2],
    /// damping, feedback, dry, wet1, wet2.
    ramps: [Ramp; 5],
    /// What was set last; a restart starts the glides there, as the C++ does.
    last: Targets,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            combs: Default::default(),
            allpasses: Default::default(),
            ramps: Default::default(),
            // The algorithm's own defaults, what the C++ starts from before any block.
            last: Targets::of(0.5, 0.5, 1.0, 0.33, 0.4),
        }
    }
}

impl Room {
    /// Sizes the lines for `sample_rate` and starts the glides where the last values left them.
    pub fn prepare(&mut self, sample_rate: f64) {
        let rate = sample_rate as usize;
        for ch in 0..2 {
            let extra = if ch == 1 { SPREAD } else { 0 };
            for (c, len) in self.combs[ch].iter_mut().zip(COMBS) {
                *c = Comb {
                    buf: vec![0.0; (rate * (len + extra) / 44_100).max(1)],
                    ..Comb::default()
                };
            }
            for (a, len) in self.allpasses[ch].iter_mut().zip(ALLPASSES) {
                *a = Allpass {
                    buf: vec![0.0; (rate * (len + extra) / 44_100).max(1)],
                    at: 0,
                };
            }
        }
        let t = self.last;
        for (r, v) in self
            .ramps
            .iter_mut()
            .zip([t.damping, t.feedback, t.dry, t.wet1, t.wet2])
        {
            r.set_now(v);
            r.reset(sample_rate, GLIDE_SECONDS);
        }
    }

    /// Room size, damping and width 0..1, the wet and dry levels as the knobs give them.
    pub fn set(&mut self, room: f32, damping: f32, width: f32, wet: f32, dry: f32) {
        let t = Targets::of(room, damping, width, wet, dry);
        for (r, v) in self
            .ramps
            .iter_mut()
            .zip([t.damping, t.feedback, t.dry, t.wet1, t.wet2])
        {
            r.set_target(v);
        }
        self.last = t;
    }

    /// One channel in place: the left combs alone.
    pub fn process_mono(&mut self, x: &mut [f32]) {
        for v in x {
            let input = *v * 0.015;
            let damp = self.ramps[0].next_value();
            let fb = self.ramps[1].next_value();
            let mut out = 0.0f32;
            for c in &mut self.combs[0] {
                out += c.process(input, damp, fb);
            }
            for a in &mut self.allpasses[0] {
                out = a.process(out);
            }
            let dry = self.ramps[2].next_value();
            let wet1 = self.ramps[3].next_value();
            *v = fma(out, wet1, *v * dry);
        }
    }

    /// Two channels in place.
    pub fn process_stereo(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let input = (*l + *r) * 0.015;
            let damp = self.ramps[0].next_value();
            let fb = self.ramps[1].next_value();
            let (mut out_l, mut out_r) = (0.0f32, 0.0f32);
            for j in 0..8 {
                out_l += self.combs[0][j].process(input, damp, fb);
                out_r += self.combs[1][j].process(input, damp, fb);
            }
            for j in 0..4 {
                out_l = self.allpasses[0][j].process(out_l);
                out_r = self.allpasses[1][j].process(out_r);
            }
            let dry = self.ramps[2].next_value();
            let wet1 = self.ramps[3].next_value();
            let wet2 = self.ramps[4].next_value();
            let (in_l, in_r) = (*l, *r);
            *l = fma(in_l, dry, fma(out_l, wet1, out_r * wet2));
            *r = fma(in_r, dry, fma(out_r, wet1, out_l * wet2));
        }
    }
}

#[derive(Default)]
pub struct Reverb {
    room: Room,
}

impl Processor for Reverb {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.room.prepare(sample_rate);
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let at = |k: usize| p[k] as f32;
        let dry_gain = if at(DRY_MUTE) >= 0.5 { 0.0 } else { 1.0 };
        self.room.set(
            at(ROOM_SIZE),
            at(DAMPING),
            at(WIDTH),
            at(WET),
            at(DRY) * dry_gain,
        );
        match block.channels() {
            1 => self.room.process_mono(block.channel_mut(0)),
            c if c >= 2 => {
                let n = block.frames();
                let mut l = [0.0f32; 64];
                let mut r = [0.0f32; 64];
                let mut start = 0;
                while start < n {
                    let len = 64.min(n - start);
                    l[..len].copy_from_slice(&block.channel_mut(0)[start..start + len]);
                    r[..len].copy_from_slice(&block.channel_mut(1)[start..start + len]);
                    self.room.process_stereo(&mut l[..len], &mut r[..len]);
                    block.channel_mut(0)[start..start + len].copy_from_slice(&l[..len]);
                    block.channel_mut(1)[start..start + len].copy_from_slice(&r[..len]);
                    start += len;
                }
            }
            _ => {}
        }
    }
}
