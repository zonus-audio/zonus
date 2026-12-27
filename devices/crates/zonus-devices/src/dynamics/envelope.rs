//! Envelope follower: the level detector of a compressor, a gate and a dynamic equaliser.
//!
//! Each channel is a one-pole smoother `y = t + d * (y - t)` towards its target `t` (the magnitude,
//! or the square), with one decay factor `d` while the level rises and another while it falls. A time
//! of `T` seconds is the period of the corner frequency: `d = exp(-2 pi / (T * sample rate))`, so a
//! step gets within `exp(-2 pi)`, about 0.2 %, of its target after `T`.
//!
//! Cost per sample and channel, all in `f64`: one multiplication, two additions, four comparisons
//! (channel, finite input, direction, silence), and for [`Level::Rms`] one more multiplication and a
//! square root. An exponential is computed only when a time or the sample rate changes.

#![forbid(unsafe_code)]

use std::f64::consts::TAU;

/// A falling state below this is set to zero, so that silence never reaches slow subnormal numbers.
/// It lies below the square of the smallest `f32`, so no output is changed by it.
const SILENCE: f64 = 1e-100;

/// What the smoother follows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    /// The magnitude.
    #[default]
    Peak,
    /// The square; the root is taken at the output.
    Rms,
}

/// The level of a number of independent channels. Only [`Envelope::prepare`] allocates.
#[derive(Clone, Debug)]
pub struct Envelope {
    sample_rate: f64,
    level: Level,
    attack: Slope,
    release: Slope,
    /// One per channel: the smoothed magnitude, or the smoothed square for [`Level::Rms`].
    states: Vec<f64>,
}

impl Default for Envelope {
    /// 48 kHz, two channels, peak level, both times 0.
    fn default() -> Self {
        Self {
            sample_rate: 48_000.0,
            level: Level::default(),
            attack: Slope::default(),
            release: Slope::default(),
            states: vec![0.0; 2],
        }
    }
}

impl Envelope {
    /// Sets the format and clears the levels. The times keep their length in milliseconds. At a sample
    /// rate that is not positive and finite, the level follows the input at once.
    pub fn prepare(&mut self, sample_rate: f64, channels: usize) {
        self.sample_rate = sample_rate;
        self.attack = Slope::new(self.attack.ms, sample_rate);
        self.release = Slope::new(self.release.ms, sample_rate);
        self.states.clear();
        self.states.resize(channels, 0.0);
    }

    /// Clears the levels and keeps the settings.
    pub fn reset(&mut self) {
        self.states.fill(0.0);
    }

    /// Selects what is followed. The current levels are converted, so the output does not jump.
    pub fn set_level(&mut self, level: Level) {
        if level == self.level {
            return;
        }
        self.level = level;
        for state in &mut self.states {
            *state = match level {
                Level::Peak => state.sqrt(),
                Level::Rms => *state * *state,
            };
        }
    }

    /// Sets the time of a rising level. Zero, negative and non-finite times follow at once.
    pub fn set_attack_ms(&mut self, ms: f32) {
        self.attack.set_ms(ms, self.sample_rate);
    }

    /// Sets the time of a falling level. Zero, negative and non-finite times follow at once.
    pub fn set_release_ms(&mut self, ms: f32) {
        self.release.set_ms(ms, self.sample_rate);
    }

    /// The level of `channel` after the sample `x`.
    ///
    /// A NaN or infinite sample is skipped: the level stays as it was, because neither a dip nor a
    /// peak would be right. A channel that was not prepared has no state and gives `|x|`.
    #[inline]
    pub fn process(&mut self, channel: usize, x: f32) -> f32 {
        let Some(state) = self.states.get_mut(channel) else {
            return x.abs();
        };
        if x.is_finite() {
            let x = f64::from(x);
            let target = match self.level {
                Level::Peak => x.abs(),
                Level::Rms => x * x,
            };
            if target > *state {
                *state = target + self.attack.decay * (*state - target);
            } else {
                *state = target + self.release.decay * (*state - target);
                if *state < SILENCE {
                    *state = 0.0;
                }
            }
        }
        match self.level {
            Level::Peak => *state as f32,
            Level::Rms => state.sqrt() as f32,
        }
    }
}

/// A time as it was set, and its decay factor at the current sample rate.
#[derive(Clone, Copy, Debug, Default)]
struct Slope {
    ms: f32,
    decay: f64,
}

impl Slope {
    fn new(ms: f32, sample_rate: f64) -> Self {
        let samples = f64::from(ms) / 1000.0 * sample_rate;
        let valid = ms > 0.0 && sample_rate > 0.0 && samples.is_finite();
        let decay = if valid { (-TAU / samples).exp() } else { 0.0 };
        Self { ms, decay }
    }

    /// Hosts set the times for every block, so an unchanged time costs no exponential.
    fn set_ms(&mut self, ms: f32, sample_rate: f64) {
        if ms != self.ms {
            *self = Self::new(ms, sample_rate);
        }
    }
}
