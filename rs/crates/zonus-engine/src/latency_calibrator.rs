//! Round-trip latency measured by matched filtering (the C++ `engine/LatencyCalibrator`).
//!
//! A short Hann-windowed linear chirp is played out of a device and captured back through a
//! loopback (a cable from an output to an input). The capture is cross-correlated with the chirp;
//! the lag of the normalised correlation's peak is the round trip in samples (the output path, the
//! cable, the input path, any buffering). No device here: the live capture is the engine's
//! (`EngineHandle::start_latency_calibration`).

use std::f64::consts::PI;

#[derive(Clone, Debug)]
pub struct LatencyCalibrator {
    sample_rate: f64,
    reference: Vec<f32>,
    /// The sum of the reference's squares: the correlation's denominator term.
    energy: f64,
}

/// What a measurement found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalibrationResult {
    /// The round trip in samples; -1 when no match was confident enough.
    pub latency_samples: i64,
    /// The normalised correlation's peak, 0..1.
    pub confidence: f32,
}

impl CalibrationResult {
    pub fn ok(&self) -> bool {
        self.latency_samples >= 0
    }
}

impl LatencyCalibrator {
    /// The reference for `sample_rate`: `length` samples (at least 64; longer is more robust and
    /// needs a longer capture), 500 Hz up to 8 kHz (or 0.45 of the rate), at half scale.
    pub fn new(sample_rate: f64, length: usize) -> Self {
        let n = length.max(64);
        let f0 = 500.0;
        let f1 = (0.45 * sample_rate).min(8000.0);
        let t_total = n as f64 / sample_rate;
        let k = (f1 - f0) / t_total.max(1.0e-9);
        let amp = 0.5;
        let reference: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f64 / sample_rate;
                let phase = 2.0 * PI * (f0 * t + 0.5 * k * t * t);
                let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / (n - 1) as f64).cos();
                (amp * w * phase.sin()) as f32
            })
            .collect();
        let energy = reference
            .iter()
            .map(|v| f64::from(*v) * f64::from(*v))
            .sum();
        Self {
            sample_rate,
            reference,
            energy,
        }
    }

    pub fn reference(&self) -> &[f32] {
        &self.reference
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// Cross-correlate `captured` with the reference over lags `0..=max_lag`: the best lag and its
    /// confidence; below `min_confidence` no match (C++'s default is 0.30).
    pub fn estimate(&self, x: &[f32], max_lag: usize, min_confidence: f32) -> CalibrationResult {
        let mut best = CalibrationResult {
            latency_samples: -1,
            confidence: 0.0,
        };
        let m = self.reference.len();
        if x.len() < m || self.energy <= 0.0 {
            return best;
        }
        let max_lag = max_lag.min(x.len() - m);
        // The capture's sliding energy: each lag is O(M) for the dot product, O(1) for the energy.
        let mut e_win: f64 = x[..m].iter().map(|v| f64::from(*v) * f64::from(*v)).sum();
        for lag in 0..=max_lag {
            let c: f64 = x[lag..lag + m]
                .iter()
                .zip(&self.reference)
                .map(|(a, b)| f64::from(*a) * f64::from(*b))
                .sum();
            let denom = (self.energy * e_win.max(1.0e-12)).sqrt();
            let ncc = if denom > 0.0 { c / denom } else { 0.0 };
            if ncc > f64::from(best.confidence) {
                best.confidence = ncc as f32;
                best.latency_samples = lag as i64;
            }
            e_win -= f64::from(x[lag]) * f64::from(x[lag]);
            if lag + m < x.len() {
                e_win += f64::from(x[lag + m]) * f64::from(x[lag + m]);
            }
        }
        if best.confidence < min_confidence {
            best.latency_samples = -1;
        }
        best
    }
}
