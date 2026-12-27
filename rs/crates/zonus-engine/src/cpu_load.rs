//! The audio callback's CPU load, as the status bar shows it: each block's time taken over the time it lasts, smoothed by
//! a filter of 0.2 per block, read as 0..1. Written by the audio thread, read by any.

use std::sync::atomic::{AtomicU64, Ordering};

/// How much of the way to the newest block's load the reading goes.
const FILTER: f64 = 0.2;

#[derive(Debug, Default)]
pub struct CpuLoad(AtomicU64);

impl CpuLoad {
    /// A block of `frames` at `rate` that took `seconds`. Nothing without a rate or frames.
    pub fn register(&self, seconds: f64, frames: usize, rate: f64) {
        if rate <= 0.0 || frames == 0 {
            return;
        }
        let used = seconds / (frames as f64 / rate);
        let old = f64::from_bits(self.0.load(Ordering::Relaxed));
        self.0
            .store((old + FILTER * (used - old)).to_bits(), Ordering::Relaxed);
    }

    /// The smoothed share, 0..1.
    pub fn load(&self) -> f32 {
        f64::from_bits(self.0.load(Ordering::Relaxed)).clamp(0.0, 1.0) as f32
    }

    /// Back to 0, as a new stream starts.
    pub fn reset(&self) {
        self.0.store(0f64.to_bits(), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_taking_half_its_time_converges_on_half_and_the_read_is_clamped() {
        let c = CpuLoad::default();
        c.register(0.005, 480, 48000.0); // 5 ms of a 10 ms block
        assert!(
            (c.load() - 0.1).abs() < 1e-6,
            "one block: 0.2 of the way: {}",
            c.load()
        );
        for _ in 0..100 {
            c.register(0.005, 480, 48000.0);
        }
        assert!(
            (c.load() - 0.5).abs() < 1e-4,
            "settled on half: {}",
            c.load()
        );
        for _ in 0..100 {
            c.register(0.03, 480, 48000.0);
        }
        assert_eq!(c.load(), 1.0, "over budget reads as all of it");
        c.register(1.0, 0, 48000.0);
        c.reset();
        assert_eq!(c.load(), 0.0);
    }
}
