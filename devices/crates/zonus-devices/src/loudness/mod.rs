//! The loudness meter (C++ `LoudnessMeterDevice`): BS.1770 / EBU R128 loudness of what passes
//! through, which it does not touch. Momentary, short-term and integrated LUFS, the loudness range,
//! the momentary and short-term maxima (`zonus_dsp::loudness`, the C++ `LoudnessMeter` held to the
//! bit), and a true peak: in stereo the peak of the signal oversampled four times, otherwise the
//! sample peak, as in C++. Its one parameter, the target, is for the editor only.
//!
//! Class B for the true peak alone: it oversamples
//! through `zonus_dsp`'s half-band FIR interpolator, held to the criteria named in the plan.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::loudness::LoudnessMeter;
use zonus_dsp::oversample::Interpolator;

pub mod editor;

pub const TARGET: usize = 0;

/// The metering slots the editor reads.
pub const MOMENTARY_SLOT: usize = 0;
pub const SHORT_TERM_SLOT: usize = 1;
pub const INTEGRATED_SLOT: usize = 2;
pub const MAX_MOMENTARY_SLOT: usize = 3;
pub const MAX_SHORT_TERM_SLOT: usize = 4;
pub const RANGE_SLOT: usize = 5;
pub const TRUE_PEAK_SLOT: usize = 6;
pub const SLOTS: usize = 7;

/// The editor's Reset: the gated measurement, the maxima and the true peak start again.
pub const RESET: u32 = 0;

static PARAMS: [ParamSpec; 1] = [ParamSpec::float("target", "Target", -31.0, -9.0, -14.0)
    .with_step(0.5)
    .with_unit("LUFS")];

pub static DEF: DeviceDef = DeviceDef {
    id: "loudness",
    name: "Loudness Meter",
    category: "Metering",
    features: &["analyzer", "stereo"],
    params: &PARAMS,
    create: || Box::new(Loudness::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: SLOTS,
    ..DeviceDef::DEFAULTS
};

/// A held linear true peak as the read-out's dBTP: -100 for nothing heard.
pub fn true_peak_db(linear: f32) -> f32 {
    if linear <= 1.0e-6 {
        -100.0
    } else {
        20.0 * linear.log10()
    }
}

/// The true peak of a block: in stereo the largest magnitude of the signal oversampled four times
/// (only the way up, as the C++ `processSamplesUp`), otherwise the sample peak.
#[derive(Clone, Debug, Default)]
pub struct TruePeak {
    up: Interpolator,
}

impl TruePeak {
    pub fn reset(&mut self) {
        self.up.reset();
    }

    /// The peak of `channels` (each `frames` long), linear.
    pub fn measure(&mut self, channels: &[&[f32]]) -> f32 {
        let mut tp = 0.0f32;
        if let [l, r] = channels {
            let mut out = [[0.0f32; 2]; 4];
            for (&a, &b) in l.iter().zip(r.iter()) {
                self.up.process([a, b], &mut out);
                for f in &out {
                    tp = tp.max(f[0].abs()).max(f[1].abs());
                }
            }
        } else {
            for c in channels {
                for &x in c.iter() {
                    tp = tp.max(x.abs());
                }
            }
        }
        tp
    }
}

#[derive(Default)]
pub struct Loudness {
    meter: LoudnessMeter,
    peak: TruePeak,
    /// The held peak, linear (inter-sample in stereo).
    true_peak: f32,
    /// The first two channels, copied: the meter reads them together.
    scratch: [Vec<f32>; 2],
}

impl Loudness {
    /// The held true peak, linear: what a test reads without an editor.
    pub fn true_peak(&self) -> f32 {
        self.true_peak
    }

    pub fn meter(&self) -> &LoudnessMeter {
        &self.meter
    }
}

impl Processor for Loudness {
    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        self.meter.prepare(sample_rate);
        self.peak.reset();
        self.true_peak = 0.0;
        let n = (max_frames as usize).max(1);
        self.scratch = [vec![0.0; n], vec![0.0; n]];
    }

    fn signal(&mut self, n: u32) {
        if n == RESET {
            self.meter.reset_integrated();
            self.true_peak = 0.0;
        }
    }

    fn process(&mut self, block: &mut Block, _: &[f64]) {
        let chans = block.channels();
        let n = block.frames();
        if chans == 0 || n == 0 || self.scratch[0].len() < n {
            return;
        }
        let used = chans.min(2);
        for c in 0..used {
            self.scratch[c][..n].copy_from_slice(block.channel_mut(c));
        }
        {
            let [a, b] = &self.scratch;
            let views: [&[f32]; 2] = [&a[..n], &b[..n]];
            self.meter.process(&views[..used], n);
        }

        // The true peak: four times oversampled in stereo, the sample peak otherwise.
        let tp = if chans == 2 {
            let [a, b] = &self.scratch;
            self.peak.measure(&[&a[..n], &b[..n]])
        } else {
            let mut tp = 0.0f32;
            for c in 0..chans {
                for &x in block.channel_mut(c).iter() {
                    tp = tp.max(x.abs());
                }
            }
            tp
        };
        self.true_peak = self.true_peak.max(tp);

        let m = &self.meter;
        block.set_meter(MOMENTARY_SLOT, m.momentary_lufs());
        block.set_meter(SHORT_TERM_SLOT, m.short_term_lufs());
        block.set_meter(INTEGRATED_SLOT, m.integrated_lufs());
        block.set_meter(MAX_MOMENTARY_SLOT, m.max_momentary());
        block.set_meter(MAX_SHORT_TERM_SLOT, m.max_short_term());
        block.set_meter(RANGE_SLOT, m.loudness_range());
        block.set_meter(TRUE_PEAK_SLOT, true_peak_db(self.true_peak));
    }
}
