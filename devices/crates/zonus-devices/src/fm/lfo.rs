//! A low-frequency oscillator: five waves, with a sample-and-hold that draws a new value each cycle.

/// A xorshift generator: deterministic, so a patch renders the same twice.
#[derive(Clone, Copy)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(if seed == 0 { 0x9E37_79B9 } else { seed })
    }

    /// The next value in -1..1.
    pub fn next_bipolar(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LfoWave {
    #[default]
    Sine,
    Triangle,
    Saw,
    Square,
    SampleHold,
}

impl LfoWave {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Triangle,
            2 => Self::Saw,
            3 => Self::Square,
            4 => Self::SampleHold,
            _ => Self::Sine,
        }
    }
}

/// What an LFO is set to and what it drives, read once per piece of a block.
#[derive(Clone, Copy, Debug, Default)]
pub struct LfoSettings {
    pub wave: LfoWave,
    pub rate_hz: f64,
    /// Seconds from a note's start to the full depth; 0 for none.
    pub fade_s: f64,
    /// Each voice has its own LFO, restarted at its note; otherwise one runs freely for all.
    pub key: bool,
    /// Depth into pitch, semitones.
    pub pitch: f64,
    /// Depth into level, 0..1.
    pub amp: f32,
    /// Depth into the filter cutoff, octaves.
    pub cut: f32,
    /// Depth into the modulators' level, 0..99.
    pub bright: i32,
}

impl LfoSettings {
    /// Whether it drives anything at all.
    pub fn is_used(&self) -> bool {
        self.pitch != 0.0 || self.amp != 0.0 || self.cut != 0.0 || self.bright != 0
    }
}

/// The value of `wave` at `phase` (0..1), -1..1; `held` is the sample-and-hold's current value.
pub fn wave_value(wave: LfoWave, phase: f64, held: f32) -> f32 {
    match wave {
        LfoWave::Sine => (phase * std::f64::consts::TAU).sin() as f32,
        LfoWave::Triangle => (1.0 - 4.0 * (phase - 0.5).abs()) as f32,
        LfoWave::Saw => (2.0 * phase - 1.0) as f32,
        LfoWave::Square => {
            if phase < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        LfoWave::SampleHold => held,
    }
}

#[derive(Clone, Copy)]
pub struct Lfo {
    phase: f64,
    held: f32,
    rng: Rng,
}

impl Default for Lfo {
    fn default() -> Self {
        Self {
            phase: 0.0,
            held: 0.0,
            rng: Rng::new(1),
        }
    }
}

impl Lfo {
    /// Back to the start of the cycle with its own random sequence.
    pub fn restart(&mut self, seed: u32) {
        self.phase = 0.0;
        self.rng = Rng::new(seed);
        self.held = self.rng.next_bipolar();
    }

    /// The value now, then one sample on.
    pub fn tick(&mut self, wave: LfoWave, rate_hz: f64, sample_rate: f64) -> f32 {
        let v = wave_value(wave, self.phase, self.held);
        self.phase += rate_hz / sample_rate;
        if self.phase >= 1.0 {
            self.phase -= self.phase.floor();
            self.held = self.rng.next_bipolar();
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_waves_hit_their_corners() {
        assert!((wave_value(LfoWave::Sine, 0.25, 0.0) - 1.0).abs() < 1e-6);
        assert!(
            (wave_value(LfoWave::Triangle, 0.5, 0.0) - 1.0).abs() < 1e-6
                && (wave_value(LfoWave::Triangle, 0.0, 0.0) + 1.0).abs() < 1e-6
        );
        assert_eq!(
            (
                wave_value(LfoWave::Saw, 0.0, 0.0),
                wave_value(LfoWave::Saw, 1.0, 0.0)
            ),
            (-1.0, 1.0)
        );
        assert_eq!(
            (
                wave_value(LfoWave::Square, 0.25, 0.0),
                wave_value(LfoWave::Square, 0.75, 0.0)
            ),
            (1.0, -1.0)
        );
    }

    #[test]
    fn sample_and_hold_holds_for_a_cycle_and_then_draws_again() {
        let mut l = Lfo::default();
        l.restart(7);
        let sr = 1000.0;
        let first: Vec<f32> = (0..9)
            .map(|_| l.tick(LfoWave::SampleHold, 100.0, sr))
            .collect();
        assert!(
            first.windows(2).all(|w| w[0] == w[1]),
            "held for a whole cycle"
        );
        // A rounding error in the phase may put the wrap one sample late; a new value comes within
        // the next cycle.
        let later: Vec<f32> = (0..12)
            .map(|_| l.tick(LfoWave::SampleHold, 100.0, sr))
            .collect();
        assert!(
            later.iter().any(|v| *v != first[0]),
            "a new value in the next cycle"
        );
    }
}
