//! A spectrum for an editor to draw (the C++ editors' `SpectrumAnalyser`): one windowed FFT of the
//! newest frames per update, on the editor's thread, folded into per-bin levels in dBFS that rise at
//! once and fall slowly, so the picture reads as an analyser rather than flickering at the block
//! rate. Display arithmetic only; nothing here runs on the audio thread.
//!
//! The frames come from the device's input or output ring (`EditorContext::input`, `output`), which
//! are the C++ `SpectrumTap`s: the mean of the channels, the newest 4096 frames.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use zonus_dsp::window::Window;

/// 2048 points: about 23 Hz a bin at 48 kHz.
pub const FFT_SIZE: usize = 2048;
const NUM_BINS: usize = FFT_SIZE / 2;
/// The level a bin with nothing in it reads.
pub const FLOOR_DB: f32 = -96.0;
/// How far a bin may fall in one update: 1.5 dB, at the C++ editors' 30 updates a second.
pub const DEFAULT_FALL_DB_PER_UPDATE: f32 = 1.5;

/// `g` in decibels, `floor` for silence and below it.
fn db(g: f32, floor: f32) -> f32 {
    if g > 0.0 {
        (20.0 * g.log10()).max(floor)
    } else {
        floor
    }
}

pub struct Analyser {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    method: Window,
    fall_db_per_update: f32,
    input: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    bins_db: Vec<f32>,
}

impl Default for Analyser {
    fn default() -> Self {
        Self::new()
    }
}

impl Analyser {
    pub fn new() -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(FFT_SIZE);
        let spectrum = fft.make_output_vec();
        let mut a = Self {
            fft,
            window: vec![0.0; FFT_SIZE],
            method: Window::Hann,
            fall_db_per_update: DEFAULT_FALL_DB_PER_UPDATE,
            input: vec![0.0; FFT_SIZE],
            spectrum,
            bins_db: vec![FLOOR_DB; NUM_BINS],
        };
        a.fill_window();
        a
    }

    /// The window, symmetric and normalised so its
    /// mean is 1, which with the 2 / N below puts a full-scale sine at 0 dBFS in its bin.
    fn fill_window(&mut self) {
        self.method.fill(&mut self.window, false);
        let mean = self.window.iter().map(|w| f64::from(*w)).sum::<f64>() / FFT_SIZE as f64;
        if mean > 0.0 {
            for w in &mut self.window {
                *w = (f64::from(*w) / mean) as f32;
            }
        }
    }

    /// The window the FFT is taken through (Hann by default). The curve carries on.
    pub fn set_window(&mut self, method: Window) {
        if method != self.method {
            self.method = method;
            self.fill_window();
        }
    }

    pub fn set_fall_per_update(&mut self, db_per_update: f32) {
        self.fall_db_per_update = db_per_update.max(0.0);
    }

    pub fn fall_per_update(&self) -> f32 {
        self.fall_db_per_update
    }

    /// Forgets the curve (an editor that starts watching again).
    pub fn reset(&mut self) {
        self.bins_db.fill(FLOOR_DB);
    }

    /// One FFT of the newest [`FFT_SIZE`] frames of `recent` (oldest first; fewer are taken as
    /// preceded by silence), folded into the curve.
    pub fn update(&mut self, recent: &[f32]) {
        self.update_falling(recent, self.fall_db_per_update);
    }

    /// As [`update`](Self::update), a bin falling at most `fall_db` this time: for an editor whose
    /// updates do not come at a steady 30 a second.
    pub fn update_falling(&mut self, recent: &[f32], fall_db: f32) {
        let n = recent.len().min(FFT_SIZE);
        let skip = FFT_SIZE - n;
        self.input[..skip].fill(0.0);
        self.input[skip..].copy_from_slice(&recent[recent.len() - n..]);
        for (x, w) in self.input.iter_mut().zip(&self.window) {
            *x *= w;
        }
        if self
            .fft
            .process(&mut self.input, &mut self.spectrum)
            .is_err()
        {
            return;
        }
        let norm = 2.0 / FFT_SIZE as f32;
        let fall = fall_db.max(0.0);
        for (held, c) in self.bins_db.iter_mut().zip(&self.spectrum) {
            let level = db(c.norm() * norm, FLOOR_DB);
            *held = level.max(*held - fall);
        }
    }

    /// The level at `hz`, dBFS, between the two nearest bins; the floor below the first bin and
    /// from the last one up, so a caller can draw straight across an axis.
    pub fn level_db_at(&self, hz: f32, rate: f64) -> f32 {
        if rate <= 0.0 || hz <= 0.0 {
            return FLOOR_DB;
        }
        let bin = hz * FFT_SIZE as f32 / rate as f32;
        if bin <= 0.0 || bin >= (NUM_BINS - 1) as f32 {
            return FLOOR_DB;
        }
        let i = bin as usize;
        let t = bin - i as f32;
        self.bins_db[i] * (1.0 - t) + self.bins_db[i + 1] * t
    }

    /// The energy of every bin from `lo_hz` to `hi_hz` summed, dBFS: a band of a banded display.
    pub fn band_level_db(&self, lo_hz: f32, hi_hz: f32, rate: f64) -> f32 {
        if rate <= 0.0 || hi_hz <= lo_hz || lo_hz <= 0.0 {
            return FLOOR_DB;
        }
        let per_bin = rate as f32 / FFT_SIZE as f32;
        let last_bin = (NUM_BINS - 1) as i64;
        let first = ((lo_hz / per_bin).floor() as i64).clamp(0, last_bin) as usize;
        let last = ((hi_hz / per_bin).ceil() as i64).clamp(0, last_bin) as usize;
        let power: f64 = self.bins_db[first..=last]
            .iter()
            .map(|d| {
                let g = if *d > FLOOR_DB {
                    10f64.powf(f64::from(*d) / 20.0)
                } else {
                    0.0
                };
                g * g
            })
            .sum();
        db(power.sqrt() as f32, FLOOR_DB)
    }

    /// Each bin's level, dBFS (bin `k` is `k * rate / FFT_SIZE` Hz).
    pub fn bins_db(&self) -> &[f32] {
        &self.bins_db
    }
}

/// A logarithmic frequency axis from `lo` to `hi` Hz across a span of pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogAxis {
    pub lo: f32,
    pub hi: f32,
}

impl LogAxis {
    pub const fn new(lo: f32, hi: f32) -> Self {
        Self { lo, hi }
    }

    /// Where `hz` falls, 0..=1 (clamped to the axis).
    pub fn proportion(&self, hz: f32) -> f32 {
        (hz.clamp(self.lo, self.hi).log10() - self.lo.log10()) / (self.hi.log10() - self.lo.log10())
    }

    /// The frequency at `t` (0..=1) along the axis.
    pub fn hz_at(&self, t: f32) -> f32 {
        10f32.powf(self.lo.log10() + t * (self.hi.log10() - self.lo.log10()))
    }
}
