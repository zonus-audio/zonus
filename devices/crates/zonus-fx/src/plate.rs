//! The Dattorro plate: the reverberation topology from J. Dattorro, "Effect Design Part 1:
//! Reverberator and Other Filters", JAES 45(9):660-684, 1997 (Fig. 1, Tables 1 and 2). Ported from
//! `devices/src/dsp/PlateReverb.h`, which documents where each number comes from.
//!
//! Two extensions beyond the paper, marked as such: `size` scales every length, and `decay` is a
//! time in seconds (`decay_coeff_for_seconds`) rather than the paper's raw coefficient.

use std::f32::consts::{FRAC_PI_2, TAU};

/// The sample rate the paper's numbers are quoted at.
pub const PAPER_RATE: f64 = 29761.0;

const INPUT_DIFFUSION_1: f32 = 0.750;
const INPUT_DIFFUSION_2: f32 = 0.625;
const DECAY_DIFFUSION_1: f32 = 0.700;
const EXCURSION_AT_PAPER_RATE: f32 = 16.0;

const IN_DIFF_LEN: [i32; 4] = [142, 107, 379, 277];
// Per half: modulated allpass, delay, decay-diffusion-2 allpass, delay.
const LEFT_LEN: [i32; 4] = [672, 4453, 1800, 3720];
const RIGHT_LEN: [i32; 4] = [908, 4217, 2656, 3163];

/// The six tapped lines, in the order Table 2's nodes address them.
#[derive(Clone, Copy)]
enum TapLine {
    L4453,
    L1800,
    L3720,
    R4217,
    R2656,
    R3163,
}

use TapLine::*;

/// Table 2: seven taps per output, each at 0.6, with the paper's signs.
const TAPS_L: [(TapLine, i32, f32); 7] = [
    (R4217, 266, 1.0),
    (R4217, 2974, 1.0),
    (R2656, 1913, -1.0),
    (R3163, 1996, 1.0),
    (L4453, 1990, -1.0),
    (L1800, 187, -1.0),
    (L3720, 1066, -1.0),
];
const TAPS_R: [(TapLine, i32, f32); 7] = [
    (L4453, 353, 1.0),
    (L4453, 3627, 1.0),
    (L1800, 1228, -1.0),
    (L3720, 2673, 1.0),
    (R4217, 2111, -1.0),
    (R2656, 335, -1.0),
    (R3163, 121, -1.0),
];
const TAP_GAIN: f32 = 0.6;

pub const MIN_SIZE: f32 = 0.25;
pub const MAX_SIZE: f32 = 4.0;

#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub predelay_ms: f32,
    /// Scales every delay length (an extension; 1 = the paper).
    pub size: f32,
    /// The RT60 target.
    pub decay_seconds: f32,
    /// Scales the two input diffusion coefficients (1 = the paper).
    pub diffusion: f32,
    pub bandwidth_hz: f32,
    pub damping_hz: f32,
    /// 0..1 of the paper's excursion.
    pub mod_depth: f32,
    pub mod_rate_hz: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            predelay_ms: 0.0,
            size: 1.0,
            decay_seconds: 2.0,
            diffusion: 1.0,
            bandwidth_hz: 9000.0,
            damping_hz: 6000.0,
            mod_depth: 0.5,
            mod_rate_hz: 1.0,
        }
    }
}

/// The decay coefficient that gives `seconds` of RT60: one trip round the figure of eight costs
/// `loop_samples` and four decay multiplies, so `decay = 10^(-3 * loop_time / (4 * RT60))`.
pub fn decay_coeff_for_seconds(seconds: f32, loop_samples: f64, sample_rate: f64) -> f32 {
    let loop_time = loop_samples / sample_rate.max(1.0);
    let rt60 = f64::from(seconds).max(1.0e-3);
    10.0f64
        .powf(-3.0 * loop_time / (4.0 * rt60))
        .clamp(0.0, 0.9999) as f32
}

/// A circular buffer: `tap(k)` is the sample written k samples ago, k = 0 the one just written.
#[derive(Clone)]
struct Delay {
    buf: Vec<f32>,
    len: usize,
    nominal: usize,
    idx: usize,
}

impl Default for Delay {
    fn default() -> Self {
        Self {
            buf: Vec::new(),
            len: 2,
            nominal: 1,
            idx: 0,
        }
    }
}

impl Delay {
    fn set_length(&mut self, n: i32) {
        self.len = (n + 2).max(2) as usize; // +2 so tap(length) and one interpolation step are valid
        self.nominal = n.max(1) as usize;
        if self.len > self.buf.len() {
            self.buf = vec![0.0; self.len];
        }
        self.idx = 0;
    }

    fn clear(&mut self) {
        let len = self.len;
        self.buf[..len].fill(0.0);
        self.idx = 0;
    }

    fn write(&mut self, v: f32) {
        self.buf[self.idx] = v;
        self.idx += 1;
        if self.idx >= self.len {
            self.idx = 0;
        }
    }

    fn tap(&self, back: i32) -> f32 {
        let mut i = self.idx as i64 - 1 - i64::from(back).clamp(0, self.len as i64 - 1);
        while i < 0 {
            i += self.len as i64;
        }
        self.buf[i as usize]
    }
}

/// A Schroeder allpass over that buffer; the outputs may tap this line.
#[derive(Clone, Default)]
struct Allpass {
    d: Delay,
    nominal: i32,
}

impl Allpass {
    fn set_length(&mut self, n: i32, headroom: i32) {
        self.d.set_length(n + headroom);
        self.nominal = n.max(1);
    }

    fn process(&mut self, input: f32, g: f32) -> f32 {
        let delayed = self.d.tap(self.nominal);
        let v = input + delayed * g;
        self.d.write(v);
        delayed - v * g
    }

    fn process_modulated(&mut self, input: f32, g: f32, offset: f32) -> f32 {
        let pos = (self.nominal as f32 + offset).max(1.0);
        let i0 = pos as i32;
        let fr = pos - i0 as f32;
        let delayed = self.d.tap(i0) * (1.0 - fr) + self.d.tap(i0 + 1) * fr;
        let v = input + delayed * g;
        self.d.write(v);
        delayed - v * g
    }
}

#[derive(Clone)]
pub struct PlateReverb {
    sr: f64,
    scale: f64,
    largest: f32,
    predelay: Delay,
    plain: [Delay; 4], // 4453, 3720, 4217, 3163
    diffuser: [Allpass; 4],
    mod_ap: [Allpass; 2],
    dd2_ap: [Allpass; 2],
    bw_coeff: f32,
    damp_coeff: f32,
    bw_state: f32,
    damp_state: [f32; 2],
    decay: f32,
    dd2: f32,
    id1: f32,
    id2: f32,
    cross: [f32; 2],
    next: [f32; 2],
    excursion: f32,
    lfo: f32,
    lfo_step: f32,
    predelay_samples: i32,
}

impl Default for PlateReverb {
    fn default() -> Self {
        Self {
            sr: 44100.0,
            scale: 1.0,
            largest: 1.0,
            predelay: Delay::default(),
            plain: Default::default(),
            diffuser: Default::default(),
            mod_ap: Default::default(),
            dd2_ap: Default::default(),
            bw_coeff: 1.0,
            damp_coeff: 1.0,
            bw_state: 0.0,
            damp_state: [0.0; 2],
            decay: 0.5,
            dd2: 0.5,
            id1: INPUT_DIFFUSION_1,
            id2: INPUT_DIFFUSION_2,
            cross: [0.0; 2],
            next: [0.0; 2],
            excursion: 0.0,
            lfo: 0.0,
            lfo_step: 0.0,
            predelay_samples: 0,
        }
    }
}

impl PlateReverb {
    /// Sizes every line for `largest_size` (the most SIZE will be moved to while playing) and sets
    /// `size`. The only call that allocates.
    pub fn prepare(&mut self, sample_rate: f64, size: f32, largest_size: f32) {
        self.sr = sample_rate.max(8000.0);
        self.largest = size.max(largest_size).clamp(MIN_SIZE, MAX_SIZE);
        self.set_lengths(self.largest); // the allocation, at the longest every line will be
        self.set_lengths(size.clamp(MIN_SIZE, self.largest));
        self.predelay
            .set_length((self.sr * 0.5).ceil().max(2.0) as i32 + 2); // the full knob range
        self.reset();
    }

    /// Moves SIZE during playback: every length changes inside what `prepare` allocated, and the
    /// tank is cleared (a plate that changed size has a different tail). Allocates nothing.
    pub fn set_size(&mut self, size: f32) {
        self.set_lengths(size.clamp(MIN_SIZE, self.largest));
        self.reset();
    }

    pub fn reset(&mut self) {
        for d in &mut self.diffuser {
            d.d.clear();
        }
        for a in &mut self.mod_ap {
            a.d.clear();
        }
        for a in &mut self.dd2_ap {
            a.d.clear();
        }
        for l in &mut self.plain {
            l.clear();
        }
        self.predelay.clear();
        self.bw_state = 0.0;
        self.damp_state = [0.0; 2];
        self.cross = [0.0; 2];
        self.lfo = 0.0;
    }

    /// Total delay round one trip of the figure of eight: what the RT60 mapping is computed from.
    pub fn loop_samples(&self) -> f64 {
        (self.mod_ap[0].nominal as usize
            + self.plain[0].nominal
            + self.dd2_ap[0].nominal as usize
            + self.plain[1].nominal
            + self.mod_ap[1].nominal as usize
            + self.plain[2].nominal
            + self.dd2_ap[1].nominal as usize
            + self.plain[3].nominal) as f64
    }

    pub fn set_params(&mut self, p: &Params) {
        self.bw_coeff = self.one_pole(p.bandwidth_hz);
        self.damp_coeff = self.one_pole(p.damping_hz);
        self.decay = decay_coeff_for_seconds(p.decay_seconds, self.loop_samples(), self.sr);
        self.dd2 = (self.decay + 0.15).clamp(0.25, 0.50); // Table 1's rule
        self.id1 = INPUT_DIFFUSION_1 * p.diffusion.clamp(0.0, 1.0);
        self.id2 = INPUT_DIFFUSION_2 * p.diffusion.clamp(0.0, 1.0);
        self.excursion = EXCURSION_AT_PAPER_RATE * self.scale as f32 * p.mod_depth.clamp(0.0, 1.0);
        self.lfo_step =
            (2.0 * std::f64::consts::PI * f64::from(p.mod_rate_hz.max(0.0)) / self.sr) as f32;
        self.predelay_samples = ((p.predelay_ms * 0.001 * self.sr as f32).round() as i32)
            .clamp(0, self.predelay.nominal as i32 - 2);
    }

    /// One (mono) sample in, two out. The tank is mono-fed by design.
    pub fn process_sample(&mut self, input: f32) -> (f32, f32) {
        let mut x = input;
        self.predelay.write(x);
        if self.predelay_samples > 0 {
            x = self.predelay.tap(self.predelay_samples);
        }
        self.bw_state += self.bw_coeff * (x - self.bw_state); // input bandwidth
        x = self.bw_state;

        x = self.diffuser[0].process(x, self.id1);
        x = self.diffuser[1].process(x, self.id1);
        x = self.diffuser[2].process(x, self.id2);
        x = self.diffuser[3].process(x, self.id2);

        self.lfo += self.lfo_step;
        if self.lfo > TAU {
            self.lfo -= TAU;
        }
        // Each half: input + the other half's tail; the first allpass takes the negative of decay
        // diffusion 1, the "note sign" on the paper's figure.
        for h in 0..2 {
            let mod_offset =
                self.excursion * (self.lfo + if h == 1 { FRAC_PI_2 } else { 0.0 }).sin();
            let mut v = x + self.cross[1 - h];
            v = self.mod_ap[h].process_modulated(v, -DECAY_DIFFUSION_1, mod_offset);
            self.plain[h * 2].write(v);
            v = self.plain[h * 2].tap(self.plain[h * 2].nominal as i32);
            self.damp_state[h] += self.damp_coeff * (v - self.damp_state[h]);
            v = self.damp_state[h] * self.decay;
            v = self.dd2_ap[h].process(v, self.dd2);
            self.plain[h * 2 + 1].write(v);
            v = self.plain[h * 2 + 1].tap(self.plain[h * 2 + 1].nominal as i32);
            self.next[h] = v * self.decay;
        }
        self.cross = self.next;
        (self.tap_sum(&TAPS_L), self.tap_sum(&TAPS_R))
    }

    fn set_lengths(&mut self, size: f32) {
        self.scale = (self.sr / PAPER_RATE) * f64::from(size);
        for i in 0..4 {
            self.diffuser[i].set_length(self.scaled(IN_DIFF_LEN[i]), 0);
        }
        // The modulated allpasses read past their nominal length, so they carry headroom.
        let exc = (f64::from(EXCURSION_AT_PAPER_RATE) * self.scale).ceil() as i32 + 4;
        self.mod_ap[0].set_length(self.scaled(LEFT_LEN[0]), exc);
        self.mod_ap[1].set_length(self.scaled(RIGHT_LEN[0]), exc);
        self.dd2_ap[0].set_length(self.scaled(LEFT_LEN[2]), 0);
        self.dd2_ap[1].set_length(self.scaled(RIGHT_LEN[2]), 0);
        self.plain[0].set_length(self.scaled(LEFT_LEN[1]));
        self.plain[1].set_length(self.scaled(LEFT_LEN[3]));
        self.plain[2].set_length(self.scaled(RIGHT_LEN[1]));
        self.plain[3].set_length(self.scaled(RIGHT_LEN[3]));
    }

    fn scaled(&self, paper_samples: i32) -> i32 {
        ((f64::from(paper_samples) * self.scale).round() as i32).max(1)
    }

    fn one_pole(&self, hz: f32) -> f32 {
        let f = f64::from(hz).clamp(20.0, self.sr * 0.49);
        (1.0 - (-2.0 * std::f64::consts::PI * f / self.sr).exp()) as f32
    }

    fn tap_at(&self, line: TapLine, back: i32) -> f32 {
        match line {
            L4453 => self.plain[0].tap(back),
            L1800 => self.dd2_ap[0].d.tap(back),
            L3720 => self.plain[1].tap(back),
            R4217 => self.plain[2].tap(back),
            R2656 => self.dd2_ap[1].d.tap(back),
            R3163 => self.plain[3].tap(back),
        }
    }

    fn tap_sum(&self, taps: &[(TapLine, i32, f32)]) -> f32 {
        let mut acc = 0.0f32;
        for (line, pos, sign) in taps {
            acc += sign * TAP_GAIN * self.tap_at(*line, self.scaled(*pos));
        }
        acc
    }
}
