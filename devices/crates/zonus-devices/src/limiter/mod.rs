//! The limiter (C++ `LimiterDevice`): a look-ahead brickwall. The audio is delayed by the
//! look-ahead; the gain each sample needs to stay under the ceiling is held over the window by a
//! running minimum (so the gain is down before the peak arrives), released by a one-pole, and
//! smoothed by a moving average one window long, so the gain reaches its floor exactly as the
//! peak comes out of the delay. Linked, both channels follow the louder one. The look-ahead is the
//! latency, and a change of it is announced to the host.
//!
//! Our own arithmetic in C++ (class A), ported as it is.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};

use zonus_dsp::contract::mul_add as fma;

use crate::compressor::gain_to_db;
use crate::db::db_to_gain;

pub mod editor;

pub const CEILING: usize = 0;
pub const INPUT: usize = 1;
pub const RELEASE: usize = 2;
pub const LOOK: usize = 3;
pub const LINK: usize = 4;

pub const LOOKAHEAD_MS: [f32; 4] = [0.5, 1.0, 2.0, 5.0];
pub const LOOK_LABELS: [&str; 4] = ["0.5 ms", "1 ms", "2 ms", "5 ms"];
const GR_FLOOR_DB: f32 = -30.0;

/// The history the editor draws: this many columns, one every this many blocks.
pub const HISTORY: usize = 256;
const BLOCKS_PER_COLUMN: u32 = 6;

/// The metering slots: the output peak (dB) of the last block, the latency in samples, the
/// history's next column, then the history as (input dB, output dB, gain reduction dB) columns.
pub const OUT_PEAK_SLOT: usize = 0;
pub const LATENCY_SLOT: usize = 1;
pub const HISTORY_WRITE_SLOT: usize = 2;
pub const HISTORY_SLOT: usize = 3;

static PARAMS: [ParamSpec; 5] = [
    ParamSpec::float("ceiling", "Ceiling", -24.0, 0.0, -0.3)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("input", "Input Gain", 0.0, 24.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("release", "Release", 1.0, 1000.0, 120.0)
        .with_step(0.1)
        .with_skew(0.35)
        .with_unit("ms"),
    ParamSpec::choice("look", "Look-ahead", &LOOK_LABELS, 2),
    ParamSpec::bool("link", "Stereo Link", true),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "limiter",
    name: "Limiter",
    category: "Dynamics",
    features: &["audio-effect", "limiter", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/limiter.json")),
    create: || Box::new(Limiter::default()),
    editor: Some(&editor::EDITOR),
    gain_reduction: true,
    meter_slots: HISTORY_SLOT + 3 * HISTORY,
    ..DeviceDef::DEFAULTS
};

/// The look-ahead a choice names, ms.
pub fn lookahead_ms(choice: f64) -> f32 {
    LOOKAHEAD_MS[(choice as f32 as i32).clamp(0, 3) as usize]
}

/// The look-ahead in samples at `sr` (C++ `std::lround`).
fn look_samples(ms: f32, sr: f64) -> usize {
    (f64::from(ms) * 0.001 * sr).round().max(1.0) as usize
}

/// A running minimum over the last `window` samples (a monotonic deque in a ring): O(1) a sample.
#[derive(Default)]
struct MinWindow {
    idx: Vec<i64>,
    val: Vec<f32>,
    head: usize,
    count: usize,
    window: i64,
}

impl MinWindow {
    fn reserve(&mut self, cap: usize) {
        let cap = cap.max(1);
        self.idx = vec![0; cap];
        self.val = vec![1.0; cap];
        self.window = cap as i64;
        self.reset();
    }

    fn set_window(&mut self, window: usize) {
        self.window = window.clamp(1, self.idx.len()) as i64;
        self.reset();
    }

    fn reset(&mut self) {
        self.head = 0;
        self.count = 0;
    }

    fn push(&mut self, n: i64, value: f32) -> f32 {
        let cap = self.idx.len();
        while self.count > 0 && self.idx[self.head] <= n - self.window {
            self.head = (self.head + 1) % cap;
            self.count -= 1;
        }
        while self.count > 0 {
            let back = (self.head + self.count - 1) % cap;
            if self.val[back] < value {
                break;
            }
            self.count -= 1;
        }
        let slot = (self.head + self.count) % cap;
        self.idx[slot] = n;
        self.val[slot] = value;
        self.count += 1;
        self.val[self.head]
    }
}

#[derive(Default)]
pub struct Limiter {
    sr: f64,
    look: usize,
    delay: [Vec<f32>; 2],
    delay_write: usize,
    min_linked: MinWindow,
    min_each: [MinWindow; 2],
    avg_ring: [Vec<f32>; 2],
    avg_write: usize,
    avg_sum: [f64; 2],
    released: [f32; 2],
    sample_count: i64,
    columns: u32,
    column_in: f32,
    column_out: f32,
    column_gr: f32,
    history_write: usize,
}

impl Limiter {
    fn set_lookahead(&mut self, look: usize) {
        self.look = look.clamp(1, self.delay[0].len().max(1));
        for d in &mut self.delay {
            d.fill(0.0);
        }
        self.delay_write = 0;
        self.min_linked.set_window(self.look + 1);
        for m in &mut self.min_each {
            m.set_window(self.look + 1);
        }
        for a in &mut self.avg_ring {
            a.fill(1.0);
        }
        self.avg_write = 0;
        self.avg_sum = [self.look as f64; 2];
        self.released = [1.0; 2];
        self.sample_count = 0;
    }
}

impl Processor for Limiter {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        let cap = look_samples(LOOKAHEAD_MS[3], self.sr);
        self.delay = [vec![0.0; cap], vec![0.0; cap]];
        self.avg_ring = [vec![1.0; cap], vec![1.0; cap]];
        self.min_linked.reserve(cap + 1);
        for m in &mut self.min_each {
            m.reserve(cap + 1);
        }
        // The look-ahead the default choice gives, until the first block says otherwise.
        self.set_lookahead(look_samples(LOOKAHEAD_MS[2], self.sr));
    }

    fn latency(&self) -> u32 {
        self.look as u32
    }

    fn process(&mut self, block: &mut Block, params: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let wanted = look_samples(lookahead_ms(params[LOOK]), self.sr);
        if wanted != self.look {
            self.set_lookahead(wanted);
        }
        let ceiling = db_to_gain(params[CEILING] as f32);
        let in_gain = db_to_gain(params[INPUT] as f32);
        let linked = params[LINK] as f32 > 0.5;
        let release =
            (-1.0 / (f64::from((params[RELEASE] as f32).max(0.1)) * 0.001 * self.sr)).exp() as f32;
        let (mut deepest, mut out_peak, mut in_peak) = (1.0f32, 0.0f32, 0.0f32);
        let inv_look = 1.0 / self.look as f32;
        for i in 0..n {
            let abs_index = self.sample_count + i as i64;
            let mut input = [0.0f32; 2];
            for ch in 0..chans {
                input[ch] = block.channel_mut(ch)[i] * in_gain;
                in_peak = in_peak.max(input[ch].abs());
            }
            let required = |det: f32| if det > ceiling { ceiling / det } else { 1.0 };
            let mut gate = [0.0f32; 2];
            if linked {
                let det = if chans > 1 {
                    input[0].abs().max(input[1].abs())
                } else {
                    input[0].abs()
                };
                gate = [self.min_linked.push(abs_index, required(det)); 2];
            } else {
                for ch in 0..chans {
                    gate[ch] = self.min_each[ch].push(abs_index, required(input[ch].abs()));
                }
            }
            for ch in 0..chans {
                let target = gate[ch];
                let held = &mut self.released[ch];
                *held = if target < *held {
                    target
                } else {
                    fma(-(1.0 - *held), release, 1.0)
                };
                *held = held.min(target);
                let ring = &mut self.avg_ring[ch];
                self.avg_sum[ch] += f64::from(*held - ring[self.avg_write]);
                ring[self.avg_write] = *held;
                let smooth = (self.avg_sum[ch] as f32 * inv_look).clamp(0.0, 1.0);
                let line = &mut self.delay[ch];
                let delayed = line[self.delay_write];
                line[self.delay_write] = input[ch];
                let out = delayed * smooth;
                block.channel_mut(ch)[i] = out;
                deepest = deepest.min(smooth);
                out_peak = out_peak.max(out.abs());
            }
            self.avg_write = (self.avg_write + 1) % self.look;
            self.delay_write = (self.delay_write + 1) % self.look;
        }
        self.sample_count += n as i64;
        let gr = GR_FLOOR_DB.max(gain_to_db(deepest, GR_FLOOR_DB));
        block.set_gain_reduction_db(gr);
        block.set_meter(OUT_PEAK_SLOT, gain_to_db(out_peak, -100.0));
        block.set_meter(LATENCY_SLOT, self.look as f32);
        self.column_in = self.column_in.max(in_peak);
        self.column_out = self.column_out.max(out_peak);
        self.column_gr = self.column_gr.min(gr);
        self.columns += 1;
        if self.columns >= BLOCKS_PER_COLUMN {
            let at = HISTORY_SLOT + 3 * self.history_write;
            block.set_meter(at, gain_to_db(self.column_in, -100.0));
            block.set_meter(at + 1, gain_to_db(self.column_out, -100.0));
            block.set_meter(at + 2, self.column_gr);
            self.history_write = (self.history_write + 1) % HISTORY;
            block.set_meter(HISTORY_WRITE_SLOT, self.history_write as f32);
            self.columns = 0;
            self.column_in = 0.0;
            self.column_out = 0.0;
            self.column_gr = 0.0;
        }
    }
}
