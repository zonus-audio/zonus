//! The multiband compressor (C++ `MultibandDevice`): up to five bands split by fourth-order
//! Linkwitz-Riley crossovers, the lower bands passed through all-passes at each later split so
//! every band arrives in phase and the sum is flat, each band compressed by the compressor's gain
//! computer with its own threshold, ratio, attack, release and gain. Bands are slots that are on or
//! off; the ones on are sorted by frequency, and a band's frequency is where it begins. One
//! detector for the device: the sidechain, its high pass, LISTEN; with an external or filtered
//! detector, the detector is split where the audio is.
//!
//! Class B: the crossovers and the envelopes are
//! `zonus-dsp`'s Linkwitz-Riley and the textbook follower; the rest is the C++ arithmetic.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::crossover::LinkwitzRiley4;

use crate::compressor::{gain_to_db, transfer_db};
use crate::db::db_to_gain;
use crate::dynamics::detector::{self, Detector};
use crate::dynamics::envelope::Envelope;

pub mod editor;

pub const MAX_BANDS: usize = 5;
/// A band's parameters, in each band's block of `PER_BAND`.
pub const ON: usize = 0;
pub const FREQ: usize = 1;
pub const THR: usize = 2;
pub const RAT: usize = 3;
pub const ATT: usize = 4;
pub const REL: usize = 5;
pub const GAIN: usize = 6;
pub const PER_BAND: usize = 7;
pub const SC_FREQ: usize = MAX_BANDS * PER_BAND;
pub const SC_LISTEN: usize = SC_FREQ + 1;
pub const SC_EXT: usize = SC_FREQ + 2;

/// Band `slot`'s parameter `what`.
pub const fn param(slot: usize, what: usize) -> usize {
    slot * PER_BAND + what
}

/// The metering slots: each band slot's gain reduction in the last block, dB (0 when off).
pub const GR_SLOT: usize = 0;

macro_rules! band {
    ($n:literal, $on:expr, $freq:expr) => {
        [
            ParamSpec::bool(concat!("b", $n, "on"), concat!("Band ", $n, " On"), $on),
            ParamSpec::float(
                concat!("b", $n, "freq"),
                concat!("Band ", $n, " Freq"),
                20.0,
                20_000.0,
                $freq,
            )
            .with_skew(0.28)
            .with_unit("Hz"),
            ParamSpec::float(
                concat!("b", $n, "thr"),
                concat!("Band ", $n, " Threshold"),
                -60.0,
                0.0,
                -18.0,
            )
            .with_step(0.1)
            .with_unit("dB"),
            ParamSpec::float(
                concat!("b", $n, "rat"),
                concat!("Band ", $n, " Ratio"),
                1.0,
                20.0,
                3.0,
            )
            .with_step(0.01)
            .with_skew(0.4),
            ParamSpec::float(
                concat!("b", $n, "att"),
                concat!("Band ", $n, " Attack"),
                0.1,
                200.0,
                15.0,
            )
            .with_step(0.01)
            .with_skew(0.4)
            .with_unit("ms"),
            ParamSpec::float(
                concat!("b", $n, "rel"),
                concat!("Band ", $n, " Release"),
                5.0,
                1000.0,
                150.0,
            )
            .with_step(0.1)
            .with_skew(0.4)
            .with_unit("ms"),
            ParamSpec::float(
                concat!("b", $n, "gain"),
                concat!("Band ", $n, " Gain"),
                -12.0,
                24.0,
                0.0,
            )
            .with_step(0.1)
            .with_unit("dB"),
        ]
    };
}

const fn all() -> [ParamSpec; MAX_BANDS * PER_BAND + 3] {
    let bands = [
        band!("1", true, 20.0),
        band!("2", false, 150.0),
        band!("3", false, 600.0),
        band!("4", false, 2500.0),
        band!("5", false, 8000.0),
    ];
    let sc = detector::params();
    let mut out = [sc[0]; MAX_BANDS * PER_BAND + 3];
    let mut b = 0;
    while b < MAX_BANDS {
        let mut k = 0;
        while k < PER_BAND {
            out[b * PER_BAND + k] = bands[b][k];
            k += 1;
        }
        b += 1;
    }
    out[SC_FREQ] = sc[0];
    out[SC_LISTEN] = sc[1];
    out[SC_EXT] = sc[2];
    out
}

static PARAMS: [ParamSpec; MAX_BANDS * PER_BAND + 3] = all();

pub static DEF: DeviceDef = DeviceDef {
    id: "multiband",
    name: "Multiband",
    category: "Dynamics",
    features: &["audio-effect", "compressor", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/multiband.json")),
    create: || Box::new(Multiband::default()),
    editor: Some(&editor::EDITOR),
    sidechains: &["Sidechain"],
    sidechain_in_use: Some(|p, input| input == 0 && p[SC_EXT] as f32 > 0.5),
    gain_reduction: true,
    meter_slots: MAX_BANDS,
    ..DeviceDef::DEFAULTS
};

/// The slots that are on, sorted by frequency (C++ `activeOrder`), and how many there are: a
/// fixed array, so `process` allocates nothing.
pub fn active_order(p: &[f64]) -> ([usize; MAX_BANDS], usize) {
    let mut order = [0usize; MAX_BANDS];
    let mut m = 0;
    for b in 0..MAX_BANDS {
        if p[param(b, ON)] as f32 > 0.5 {
            order[m] = b;
            m += 1;
        }
    }
    order[..m].sort_by(|a, b| {
        (p[param(*a, FREQ)] as f32)
            .partial_cmp(&(p[param(*b, FREQ)] as f32))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    (order, m)
}

#[derive(Default)]
pub struct Multiband {
    sr: f64,
    split: [[LinkwitzRiley4; 2]; MAX_BANDS - 1],
    sc_split: [[LinkwitzRiley4; 2]; MAX_BANDS - 1],
    ap: [[[LinkwitzRiley4; 2]; MAX_BANDS - 1]; MAX_BANDS - 1],
    env: [Envelope; MAX_BANDS],
    detector: Detector,
}

impl Processor for Multiband {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        *self = Self::default();
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.detector.prepare(self.sr, 2);
        for e in &mut self.env {
            e.prepare(self.sr, 2);
        }
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let n = block.frames();
        let chans = block.channels().min(2);
        if chans == 0 {
            return;
        }
        let (order, m) = active_order(p);
        let order = &order[..m];
        if m == 0 {
            for b in 0..MAX_BANDS {
                block.set_meter(GR_SLOT + b, 0.0);
            }
            block.set_gain_reduction_db(0.0);
            return;
        }
        let at = |k: usize| p[k] as f32;
        for j in 0..m - 1 {
            let f = at(param(order[j + 1], FREQ)).clamp(25.0, (self.sr * 0.45) as f32);
            let f = f64::from(f);
            for ch in 0..2 {
                self.split[j][ch].set(self.sr, f);
                self.sc_split[j][ch].set(self.sr, f);
                for b in 0..=j {
                    self.ap[j][b][ch].set(self.sr, f);
                }
            }
        }
        self.detector
            .begin_block(at(SC_FREQ), at(SC_LISTEN), at(SC_EXT));
        let listening = self.detector.listening;
        let detect_tree = self.detector.external || at(SC_FREQ) > detector::OFF_HZ;
        for (k, slot) in order.iter().enumerate() {
            self.env[k].set_attack_ms(at(param(*slot, ATT)));
            self.env[k].set_release_ms(at(param(*slot, REL)));
        }
        let mut min_gain = [1.0f32; MAX_BANDS];
        let mut makeup = [1.0f32; MAX_BANDS];
        for (k, slot) in order.iter().enumerate() {
            makeup[k] = db_to_gain(at(param(*slot, GAIN)));
        }
        for i in 0..n {
            for ch in 0..chans {
                let input = block.channel_mut(ch)[i];
                let side = Detector::side(block, ch, i);
                let det = self.detector.feed(ch, input, side);
                let mut det_band = [0.0f32; MAX_BANDS];
                if detect_tree {
                    let mut rem = det;
                    for j in 0..m - 1 {
                        let (low, high) = self.sc_split[j][ch].process(rem);
                        det_band[j] = low;
                        rem = high;
                    }
                    det_band[m - 1] = rem;
                }
                let mut rem = input;
                let mut band = [0.0f32; MAX_BANDS];
                for j in 0..m - 1 {
                    let (low, high) = self.split[j][ch].process(rem);
                    for b in 0..j {
                        band[b] = self.ap[j][b][ch].all_pass(band[b]);
                    }
                    band[j] = low;
                    rem = high;
                }
                band[m - 1] = rem;
                let mut out = 0.0f32;
                for (k, slot) in order.iter().enumerate() {
                    let thr_db = at(param(*slot, THR));
                    let r = at(param(*slot, RAT)).max(1.0);
                    let trigger = if detect_tree { det_band[k] } else { band[k] };
                    let env = self.env[k].process(ch, trigger);
                    let env_db = gain_to_db(env, -200.0);
                    let g = db_to_gain(transfer_db(env_db, thr_db, r, 0.0, 0.0) - env_db);
                    if ch == 0 {
                        min_gain[k] = min_gain[k].min(g);
                    }
                    out += band[k] * g * makeup[k];
                }
                block.channel_mut(ch)[i] = if listening { det } else { out };
            }
        }
        let mut deepest = 0.0f32;
        let mut per_slot = [0.0f32; MAX_BANDS];
        for (k, slot) in order.iter().enumerate() {
            per_slot[*slot] = gain_to_db(min_gain[k], -60.0);
            deepest = deepest.min(per_slot[*slot]);
        }
        for (b, gr) in per_slot.iter().enumerate() {
            block.set_meter(GR_SLOT + b, *gr);
        }
        block.set_gain_reduction_db(deepest);
    }
}
