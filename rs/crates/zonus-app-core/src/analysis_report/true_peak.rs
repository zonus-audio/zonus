//! Four-times interpolation following the oversampling approach in BS.1770 Annex 2.
//! The three fractional phases use a unity-gain Blackman-windowed sinc. The integer phase
//! is covered by the original sample peak.

use std::f64::consts::PI;

const TAPS: usize = 48;
const DELAY: usize = TAPS / 2;

pub(super) struct TruePeak {
    coefficients: [[f64; TAPS]; 3],
    channels: Vec<[f64; TAPS]>,
    cursor: usize,
    frames: u64,
    peak: f64,
}

impl TruePeak {
    pub fn new(channels: usize) -> Self {
        let coefficients = std::array::from_fn(|phase| {
            let at = (TAPS - 1 - DELAY) as f64 + (phase + 1) as f64 / 4.0;
            let mut taps = std::array::from_fn(|tap| {
                let x = PI * (tap as f64 - at);
                let angle = x / DELAY as f64;
                let window = 0.42 + 0.5 * angle.cos() + 0.08 * (2.0 * angle).cos();
                x.sin() / x * window
            });
            let gain: f64 = taps.iter().sum();
            taps.iter_mut().for_each(|tap| *tap /= gain);
            taps
        });
        Self {
            coefficients,
            channels: vec![[0.0; TAPS]; channels],
            cursor: 0,
            frames: 0,
            peak: 0.0,
        }
    }

    pub fn push(&mut self, frame: impl Iterator<Item = f64>) {
        self.frames += 1;
        let next = (self.cursor + 1) % TAPS;
        for (history, sample) in self.channels.iter_mut().zip(frame) {
            history[self.cursor] = sample;
            if self.frames <= DELAY as u64 {
                continue;
            }
            // Read the circular history in chronological order with no copies.
            let (older_wrap, recent) = history.split_at(next);
            for coefficients in &self.coefficients {
                let value: f64 = recent
                    .iter()
                    .chain(older_wrap)
                    .zip(coefficients)
                    .map(|(sample, weight)| sample * weight)
                    .sum();
                self.peak = self.peak.max(value.abs());
            }
        }
        self.cursor = next;
    }

    pub fn finish(mut self) -> f64 {
        // Zero extension of the selected audio allows the delayed phases of the final samples
        // to be evaluated without drawing in audio from outside the measured range.
        for _ in 0..DELAY {
            self.push(std::iter::repeat(0.0));
        }
        self.peak
    }
}
