//! A lock-free peak and block-RMS meter shared by the audio and message threads (the C++
//! `engine/LevelMeter.h` and `CorrelationMeter.h`). The audio thread folds each block in; the GUI
//! reads what accumulated since its last read and resets it, so no transient is missed between
//! frames. Ballistics live in the GUI.

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::atomic::AtomicF32;
use crate::types::MAX_TRACK_CHANNELS;

/// As wide as a track can be.
pub const METER_CHANNELS: usize = MAX_TRACK_CHANNELS as usize;

#[derive(Debug)]
pub struct LevelMeter {
    peaks: [AtomicF32; METER_CHANNELS],
    rms: [AtomicF32; METER_CHANNELS],
    active_channels: AtomicUsize,
}

impl Default for LevelMeter {
    fn default() -> Self {
        Self {
            peaks: std::array::from_fn(|_| AtomicF32::new(0.0)),
            rms: std::array::from_fn(|_| AtomicF32::new(0.0)),
            active_channels: AtomicUsize::new(2),
        }
    }
}

impl LevelMeter {
    /// Audio thread: fold one block's peak and block RMS into the running maxima.
    pub fn measure<C: AsRef<[f32]>>(&self, channels: &[C], num_samples: usize) {
        let n = channels.len().min(METER_CHANNELS);
        for (ch, data) in channels.iter().take(n).enumerate() {
            let data = &data.as_ref()[..num_samples];
            let (lo, hi) = data
                .iter()
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            let peak = if data.is_empty() {
                0.0
            } else {
                lo.abs().max(hi.abs())
            };
            self.peaks[ch].fold_max(peak);
            if num_samples > 0 {
                let mut sum_sq = 0.0f32;
                for v in data {
                    sum_sq += v * v;
                }
                self.rms[ch].fold_max((sum_sq / num_samples as f32).sqrt());
            }
        }
        self.active_channels.store(n, Ordering::Relaxed);
    }

    /// GUI thread: the peak since the last read, then reset.
    pub fn read_peak(&self, channel: usize) -> f32 {
        self.peaks.get(channel).map_or(0.0, |p| p.swap(0.0))
    }

    /// GUI thread: the loudest block RMS since the last read, then reset.
    pub fn read_rms(&self, channel: usize) -> f32 {
        self.rms.get(channel).map_or(0.0, |p| p.swap(0.0))
    }

    pub fn num_channels(&self) -> usize {
        self.active_channels.load(Ordering::Relaxed)
    }
}

/// Stereo phase correlation for the master: +1 identical, 0 uncorrelated, -1 inverted, smoothed
/// by a light IIR per block. Silence holds the last value.
#[derive(Debug)]
pub struct CorrelationMeter {
    corr: AtomicF32,
}

impl Default for CorrelationMeter {
    fn default() -> Self {
        Self {
            corr: AtomicF32::new(1.0),
        }
    }
}

impl CorrelationMeter {
    pub fn measure(&self, l: &[f32], r: &[f32]) {
        let (mut lr, mut ll, mut rr) = (0.0f64, 0.0f64, 0.0f64);
        for (a, b) in l.iter().zip(r) {
            let (a, b) = (*a as f64, *b as f64);
            lr += a * b;
            ll += a * a;
            rr += b * b;
        }
        let denom = (ll * rr).sqrt();
        if l.is_empty() || denom < 1.0e-9 {
            return;
        }
        let block = (lr / denom).clamp(-1.0, 1.0) as f32;
        self.corr.store(self.corr.load() * 0.9 + block * 0.1);
    }

    pub fn read(&self) -> f32 {
        self.corr.load()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_accumulate_until_read() {
        let m = LevelMeter::default();
        m.measure(&[vec![0.1, -0.5], vec![0.25, 0.25]], 2);
        m.measure(&[vec![0.2, 0.2], vec![0.0, 0.0]], 2);
        assert_eq!(m.read_peak(0), 0.5);
        assert_eq!(m.read_peak(0), 0.0, "reset by the read");
        assert_eq!(m.read_rms(1), 0.25);
        assert_eq!(m.num_channels(), 2);
        assert_eq!(m.read_peak(99), 0.0);

        let c = CorrelationMeter::default();
        c.measure(&[1.0, -1.0], &[-1.0, 1.0]);
        assert!((c.read() - 0.8).abs() < 1e-6, "{}", c.read());
        c.measure(&[0.0; 4], &[0.0; 4]);
        assert!((c.read() - 0.8).abs() < 1e-6, "silence holds");
    }
}
