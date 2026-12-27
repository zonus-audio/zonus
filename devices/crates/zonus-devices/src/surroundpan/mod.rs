//! The Surround Pan (C++ `SurroundPanDevice`): up to eight sources
//! placed in a room of loudspeakers. It runs on every channel of its track, in place: the first
//! `inputs` channels are the sources, and all of them are rewritten with the loudspeaker feeds of
//! the chosen layout; channels past the layout are left silent. The gains are [`panner`]'s; this
//! applies them, ramped across each piece so a moving puck does not step (§4.5), and adds the LFE
//! send (§4.3).
//!
//! The main bus takes any width (5.1 when made). Channels are numbers: speaker `i` of the layout
//! feeds channel `i` (`panner::channel_map`), as the C++ device maps a bus that is not named after
//! exactly its layout, which neither its CLAP bundle nor the DAW ever names.
//!
//! Class A; the arithmetic
//! is written out as it runs: a ramp adds `gain * source` fused and steps the gain after each sample;
//! a fixed gain is a product added.

use zonus_device_sdk::{Block, DeviceDef, MainBus, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

pub mod editor;
pub mod moves;
pub mod panner;

use panner::{DistanceLaw, Gains, Layout, MAX_SPEAKERS, Settings, Source};

pub const MAX_INPUTS: usize = 8;

pub const LAYOUT: usize = 0;
pub const INPUTS: usize = 1;
/// Input `i`'s X (from 0); its Y and height follow it.
pub const fn in_x(i: usize) -> usize {
    2 + 3 * i
}
pub const fn in_y(i: usize) -> usize {
    3 + 3 * i
}
pub const fn in_h(i: usize) -> usize {
    4 + 3 * i
}
pub const SPREAD: usize = 26;
pub const CENTER: usize = 27;
pub const LFE: usize = 28;
pub const LFE_CUT: usize = 29;
pub const LINK: usize = 30;
pub const DISTANCE: usize = 31;

/// The metering slots: the loudest sample each loudspeaker of the layout was sent since the
/// editor last read ([`READ_SIGNAL`]), then the bus's width.
pub const PEAK_SLOTS: usize = 0;
pub const WIDTH_SLOT: usize = MAX_SPEAKERS;
/// The editor has read the peaks: they start again from silence (C++ `readSpeakerPeak`'s
/// exchange with zero).
pub const READ_SIGNAL: u32 = 0;

/// The bottom of the LFE send's travel is "off".
pub const LFE_OFF_DB: f32 = -60.0;

pub const LFE_CUT_LABELS: [&str; 3] = ["Off", "80 Hz", "120 Hz"];
pub const LINK_LABELS: [&str; 3] = ["Off", "Link", "Mirror"];
pub const DISTANCE_LABELS: [&str; 2] = ["Even", "Focused"];

/// Where each input starts: the first two a front pair, the rest round the room. What a new
/// instance and a reset take, and what the parameter contract freezes.
pub const HOME: [(f64, f64); MAX_INPUTS] = [
    (-0.35, 0.8),
    (0.35, 0.8),
    (0.0, 0.9),
    (0.0, -0.9),
    (-0.8, -0.5),
    (0.8, -0.5),
    (-0.9, 0.0),
    (0.9, 0.0),
];

const fn axis(key: &'static str, name: &'static str, min: f64, default: f64) -> ParamSpec {
    ParamSpec::float(key, name, min, 1.0, default).with_step(0.001)
}

macro_rules! input {
    ($n:literal, $i:literal) => {
        [
            axis(
                concat!("in", $n, "x"),
                concat!("Input ", $n, " X"),
                -1.0,
                HOME[$i].0,
            ),
            axis(
                concat!("in", $n, "y"),
                concat!("Input ", $n, " Y"),
                -1.0,
                HOME[$i].1,
            ),
            axis(
                concat!("in", $n, "h"),
                concat!("Input ", $n, " Height"),
                0.0,
                0.0,
            ),
        ]
    };
}

const fn params() -> [ParamSpec; 32] {
    let inputs = [
        input!("1", 0),
        input!("2", 1),
        input!("3", 2),
        input!("4", 3),
        input!("5", 4),
        input!("6", 5),
        input!("7", 6),
        input!("8", 7),
    ];
    let mut out = [ParamSpec::int("", "", 0, 1, 0); 32];
    out[LAYOUT] = ParamSpec::choice("layout", "Layout", &panner::LAYOUT_NAMES, 2);
    out[INPUTS] = ParamSpec::int("inputs", "Inputs", 1, MAX_INPUTS as i32, 2);
    let mut i = 0;
    while i < MAX_INPUTS {
        out[in_x(i)] = inputs[i][0];
        out[in_y(i)] = inputs[i][1];
        out[in_h(i)] = inputs[i][2];
        i += 1;
    }
    out[SPREAD] = ParamSpec::float("spread", "Spread", 0.0, 180.0, 0.0).with_step(0.1);
    out[CENTER] = ParamSpec::float("center", "Center", 0.0, 1.0, 1.0).with_step(0.001);
    out[LFE] = ParamSpec::float("lfe", "LFE Send", LFE_OFF_DB as f64, 0.0, LFE_OFF_DB as f64)
        .with_step(0.1)
        .with_unit("dB");
    out[LFE_CUT] = ParamSpec::choice("lfeCut", "LFE Cut", &LFE_CUT_LABELS, 2);
    // The editor's, not the sound's: Link and Mirror move pucks as they are dragged, and each
    // parameter is automated as itself. Saved with a preset, never automated.
    out[LINK] = ParamSpec::choice("link", "Link", &LINK_LABELS, 0).not_automatable();
    // How the distance from the wall spreads a puck. Appended, and Even by default: the law the
    // device had before there was a choice, so a session saved then sounds as it did.
    out[DISTANCE] = ParamSpec::choice("distance", "Distance", &DISTANCE_LABELS, 0);
    out
}

static PARAMS: [ParamSpec; 32] = params();

pub static DEF: DeviceDef = DeviceDef {
    id: "surroundpan",
    name: "Surround Pan",
    category: "Surround",
    features: &["audio-effect", "surround"],
    params: &PARAMS,
    presets: Some(include_str!(
        "../../../../resources/presets/surroundpan.json"
    )),
    create: || Box::new(SurroundPan::default()),
    editor: Some(&editor::EDITOR),
    main_bus: MainBus {
        default_width: 6,
        any_width: true,
    },
    meter_slots: MAX_SPEAKERS + 1,
    ..DeviceDef::DEFAULTS
};

/// The layout chosen.
pub fn layout_of(p: &[f64]) -> Layout {
    Layout::at(p[LAYOUT] as f32 as i32)
}

/// How many inputs are in use.
pub fn inputs_of(p: &[f64]) -> usize {
    (p[INPUTS] as f32 as i32).clamp(1, MAX_INPUTS as i32) as usize
}

/// Input `i`'s place.
pub fn source_of(p: &[f64], i: usize) -> Source {
    Source {
        x: p[in_x(i)] as f32,
        y: p[in_y(i)] as f32,
        height: p[in_h(i)] as f32,
    }
}

/// The room-wide settings of the panning law.
pub fn settings_of(p: &[f64]) -> Settings {
    Settings {
        spread_degrees: p[SPREAD] as f32,
        center: p[CENTER] as f32,
        distance: if (p[DISTANCE] as f32).round().clamp(0.0, 1.0) >= 1.0 {
            DistanceLaw::Focused
        } else {
            DistanceLaw::Even
        },
    }
}

/// A 24 dB/oct Butterworth low-pass for the LFE send: two RBJ biquads (Robert Bristow-Johnson,
/// "Audio EQ Cookbook") in series with the pole Qs of a 4th-order Butterworth, 0.5412 and 1.3066.
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

#[derive(Clone, Copy, Debug)]
struct LowPass {
    stage: [Biquad; 2],
}

impl Default for LowPass {
    fn default() -> Self {
        let unity = Biquad {
            b0: 1.0,
            ..Biquad::default()
        };
        Self { stage: [unity; 2] }
    }
}

impl LowPass {
    fn set(&mut self, sample_rate: f64, hz: f64) {
        let qs = [0.541_196_10, 1.306_562_96];
        let w = std::f64::consts::TAU * hz.clamp(10.0, sample_rate * 0.45) / sample_rate;
        for (s, q) in self.stage.iter_mut().zip(qs) {
            let alpha = w.sin() / (2.0 * q);
            let cw = w.cos();
            let a0 = 1.0 + alpha;
            s.b0 = ((1.0 - cw) * 0.5 / a0) as f32;
            s.b1 = ((1.0 - cw) / a0) as f32;
            s.b2 = s.b0;
            s.a1 = (-2.0 * cw / a0) as f32;
            s.a2 = ((1.0 - alpha) / a0) as f32;
        }
    }

    fn reset(&mut self) {
        for s in &mut self.stage {
            s.z1 = 0.0;
            s.z2 = 0.0;
        }
    }

    /// Transposed direct form II.
    fn process(&mut self, mut x: f32) -> f32 {
        for s in &mut self.stage {
            let y = fma(s.b0, x, s.z1);
            s.z1 = fma(s.b1, x, -(s.a1 * y)) + s.z2;
            s.z2 = fma(s.b2, x, -(s.a2 * y));
            x = y;
        }
        x
    }
}

/// `dest += source * gain`, a sample at a time.
fn add_scaled(dest: &mut [f32], source: &[f32], gain: f32) {
    for (d, s) in dest.iter_mut().zip(source) {
        *d += *s * gain;
    }
}

/// `dest += source * g` with `g` stepping from `start` towards `end` across the samples.
fn add_ramped(dest: &mut [f32], source: &[f32], start: f32, end: f32) {
    if dest.is_empty() {
        return;
    }
    let increment = (end - start) / dest.len() as f32;
    let mut g = start;
    for (d, s) in dest.iter_mut().zip(source) {
        *d = fma(g, *s, *d);
        g += increment;
    }
}

pub struct SurroundPan {
    rate: f64,
    /// The most samples one pass handles: the scratch's length.
    chunk: usize,
    sources: Vec<Vec<f32>>,
    lfe_sum: Vec<f32>,
    /// What the last piece ended on, per source and speaker, so the next one ramps from there.
    current: [Gains; MAX_INPUTS],
    current_lfe: f32,
    /// False: the next piece starts AT its gains.
    primed: bool,
    /// The lfeCut the filter was set for.
    filter_cut: Option<i32>,
    lfe_filter: LowPass,
    /// The loudest sample sent to each loudspeaker since the editor last read.
    peaks: [f32; MAX_SPEAKERS],
}

impl Default for SurroundPan {
    fn default() -> Self {
        Self {
            rate: 48_000.0,
            chunk: 512,
            sources: Vec::new(),
            lfe_sum: Vec::new(),
            current: [[0.0; MAX_SPEAKERS]; MAX_INPUTS],
            current_lfe: 0.0,
            primed: false,
            filter_cut: None,
            lfe_filter: LowPass::default(),
            peaks: [0.0; MAX_SPEAKERS],
        }
    }
}

impl Processor for SurroundPan {
    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        self.rate = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.chunk = (max_frames as usize).max(1);
        self.sources = vec![vec![0.0; self.chunk]; MAX_INPUTS];
        self.lfe_sum = vec![0.0; self.chunk];
        self.filter_cut = None;
        self.lfe_filter.reset();
        self.primed = false;
    }

    fn signal(&mut self, n: u32) {
        if n == READ_SIGNAL {
            self.peaks = [0.0; MAX_SPEAKERS];
        }
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        // In passes no longer than the scratch was sized for: a host handing more than it said is
        // served without allocating on the audio thread. Each pass ramps to the same target, so
        // the first one does the moving and the rest hold.
        let frames = block.frames();
        let mut start = 0;
        while start < frames {
            let n = self.chunk.min(frames - start);
            self.process_chunk(block, p, start, n);
            start += n;
        }
        block.set_meter(WIDTH_SLOT, block.channels() as f32);
        for (s, peak) in self.peaks.iter().enumerate() {
            block.set_meter(PEAK_SLOTS + s, *peak);
        }
    }
}

impl SurroundPan {
    fn process_chunk(&mut self, block: &mut Block, p: &[f64], start: usize, n: usize) {
        let chans = block.channels();
        let l = layout_of(p);
        let count = inputs_of(p);
        let info = l.info();
        let map = panner::channel_map(l, chans);

        // The sources, out of the way of the feeds that will overwrite them. An input past the
        // channels the device was handed is silence.
        for i in 0..count {
            let dst = &mut self.sources[i][..n];
            if i < chans {
                dst.copy_from_slice(&block.channel_mut(i)[start..start + n]);
            } else {
                dst.fill(0.0);
            }
        }

        let settings = settings_of(p);
        // Every channel: the ones past the layout stay silent.
        for c in 0..chans {
            block.channel_mut(c)[start..start + n].fill(0.0);
        }

        for i in 0..MAX_INPUTS {
            if i >= count {
                // An input switched off stops; there is nothing of it left to fade.
                self.current[i] = [0.0; MAX_SPEAKERS];
                continue;
            }
            let to = panner::gains_for(l, source_of(p, i), settings);
            if !self.primed {
                self.current[i] = to;
            }
            let from = self.current[i];
            let source = &self.sources[i][..n];
            for s in 0..info.num_speakers() {
                let Some(ch) = map[s] else { continue };
                let (a, b) = (from[s], to[s]);
                if a <= 0.0 && b <= 0.0 {
                    continue; // gains are never negative
                }
                let dest = &mut block.channel_mut(ch)[start..start + n];
                if (a - b).abs() <= 0.0 {
                    add_scaled(dest, source, a); // unchanged since the last piece: no ramp to run
                } else {
                    add_ramped(dest, source, a, b);
                }
            }
            self.current[i] = to;
        }

        // The LFE: a send of the sum of the inputs, low-passed (§4.3).
        let lfe_ch = info.lfe().and_then(|s| map[s]);
        let db = p[LFE] as f32;
        let target = if lfe_ch.is_some() && db > LFE_OFF_DB {
            10f32.powf(db * 0.05)
        } else {
            0.0
        };
        if !self.primed {
            self.current_lfe = target;
        }
        if let Some(ch) = lfe_ch
            && (self.current_lfe > 0.0 || target > 0.0)
        {
            let cut = (p[LFE_CUT] as f32 as i32).clamp(0, 2);
            if Some(cut) != self.filter_cut {
                if cut > 0 {
                    self.lfe_filter
                        .set(self.rate, if cut == 1 { 80.0 } else { 120.0 });
                }
                self.lfe_filter.reset();
                self.filter_cut = Some(cut);
            } else if self.current_lfe <= 0.0 {
                self.lfe_filter.reset(); // back from off: not with what it held when it stopped
            }
            let sum = &mut self.lfe_sum[..n];
            sum.fill(0.0);
            for source in &self.sources[..count] {
                add_scaled(sum, &source[..n], 1.0);
            }
            if cut > 0 {
                for x in sum.iter_mut() {
                    *x = self.lfe_filter.process(*x);
                }
            }
            let dest = &mut block.channel_mut(ch)[start..start + n];
            add_ramped(dest, sum, self.current_lfe, target);
        }
        self.current_lfe = target;
        self.primed = true;

        // The meters: what each loudspeaker was sent, raised only; the editor reads and clears.
        for s in 0..info.num_speakers() {
            if let Some(ch) = map[s] {
                let peak = block.channel_mut(ch)[start..start + n]
                    .iter()
                    .fold(0.0f32, |m, x| m.max(x.abs()));
                self.peaks[s] = self.peaks[s].max(peak);
            }
        }
    }
}
