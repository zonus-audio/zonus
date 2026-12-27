//! A voice's filter: a state-variable filter (the zero-delay-feedback form, stable under fast
//! modulation) with lowpass in one or two stages, highpass and bandpass, and the ADSR that moves
//! its cutoff. Written from the published topology (Zavalishin, "The Art of VA Filter Design").

use std::f32::consts::PI;

/// What the filter does; `Off` leaves the signal and the state alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FilterMode {
    #[default]
    Off,
    Lp12,
    Lp24,
    Hp,
    Bp,
}

impl FilterMode {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Lp12,
            2 => Self::Lp24,
            3 => Self::Hp,
            4 => Self::Bp,
            _ => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Stage {
    ic1: f32,
    ic2: f32,
}

impl Stage {
    /// (lowpass, bandpass, highpass) of `x` at coefficient `g = tan(pi fc / fs)` and damping
    /// `r = 1 / (2 Q)`.
    fn run(&mut self, x: f32, g: f32, r: f32) -> (f32, f32, f32) {
        let h = 1.0 / (1.0 + 2.0 * r * g + g * g);
        let hp = (x - (2.0 * r + g) * self.ic1 - self.ic2) * h;
        let bp = g * hp + self.ic1;
        self.ic1 = g * hp + bp;
        let lp = g * bp + self.ic2;
        self.ic2 = g * bp + lp;
        (lp, bp, hp)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Filter {
    a: Stage,
    b: Stage,
}

impl Filter {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// One sample through the filter at `cutoff_hz`, `resonance` 0..1.
    pub fn process(
        &mut self,
        x: f32,
        mode: FilterMode,
        cutoff_hz: f32,
        resonance: f32,
        sample_rate: f32,
    ) -> f32 {
        if mode == FilterMode::Off {
            return x;
        }
        let fc = cutoff_hz.clamp(20.0, (sample_rate * 0.45).min(20000.0));
        let g = (PI * fc / sample_rate).tan();
        // Q from 0.7 (flat) to about 16 at full resonance, spread so the top of the knob is the part
        // that sings.
        let q = 0.707 + resonance.clamp(0.0, 1.0).powi(2) * 15.3;
        let r = 1.0 / (2.0 * q);
        match mode {
            FilterMode::Lp12 => self.a.run(x, g, r).0,
            FilterMode::Lp24 => {
                let first = self.a.run(x, g, r).0;
                self.b.run(first, g, 0.707).0
            }
            FilterMode::Hp => self.a.run(x, g, r).2,
            FilterMode::Bp => self.a.run(x, g, r).1,
            FilterMode::Off => x,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Stage4 {
    #[default]
    Idle,
    Attack,
    Decay,
    Release,
}

/// An ADSR for the filter, 0..1: a straight attack, exponential decay to the sustain and release.
#[derive(Clone, Copy, Default)]
pub struct FilterEnvelope {
    stage: Stage4,
    level: f32,
}

impl FilterEnvelope {
    pub fn key_on(&mut self) {
        self.stage = Stage4::Attack;
    }

    pub fn key_off(&mut self) {
        if self.stage != Stage4::Idle {
            self.stage = Stage4::Release;
        }
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    /// One sample; times in seconds.
    pub fn tick(
        &mut self,
        attack: f32,
        decay: f32,
        sustain: f32,
        release: f32,
        sample_rate: f32,
    ) -> f32 {
        // Exponential approach: 4.6 time constants take it within one percent in the stated time.
        let coef = |seconds: f32| 1.0 - (-4.6 / (seconds.max(0.001) * sample_rate)).exp();
        match self.stage {
            Stage4::Idle => {}
            Stage4::Attack => {
                self.level += 1.0 / (attack.max(0.001) * sample_rate);
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage4::Decay;
                }
            }
            Stage4::Decay => self.level += (sustain - self.level) * coef(decay),
            Stage4::Release => {
                self.level -= self.level * coef(release);
                if self.level < 1.0e-4 {
                    self.level = 0.0;
                    self.stage = Stage4::Idle;
                }
            }
        }
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain_at(mode: FilterMode, cutoff: f32, hz: f32) -> f32 {
        let sr = 48000.0;
        let mut f = Filter::default();
        let mut peak = 0.0f32;
        for i in 0..48000 {
            let x = (std::f32::consts::TAU * hz * i as f32 / sr).sin();
            let y = f.process(x, mode, cutoff, 0.0, sr);
            if i > 24000 {
                peak = peak.max(y.abs());
            }
        }
        peak
    }

    #[test]
    fn a_lowpass_passes_below_the_cutoff_and_cuts_above_it() {
        let (below, at, above) = (
            gain_at(FilterMode::Lp12, 2000.0, 200.0),
            gain_at(FilterMode::Lp12, 2000.0, 2000.0),
            gain_at(FilterMode::Lp12, 2000.0, 8000.0),
        );
        println!("LP12 at 2 kHz: {below:.3} below, {at:.3} at, {above:.3} above (a decade-ish up)");
        assert!(below > 0.97 && (at - 0.707).abs() < 0.03 && above < 0.12);
        // Two stages cut twice as steeply.
        let steeper = gain_at(FilterMode::Lp24, 2000.0, 8000.0);
        assert!(steeper < above * above * 1.5, "{steeper} vs {above}");
    }

    #[test]
    fn a_highpass_is_the_other_way_and_off_is_nothing() {
        assert!(gain_at(FilterMode::Hp, 2000.0, 200.0) < 0.12);
        assert!(gain_at(FilterMode::Hp, 2000.0, 8000.0) > 0.97);
        assert_eq!(
            gain_at(FilterMode::Off, 100.0, 8000.0),
            gain_at(FilterMode::Off, 20000.0, 8000.0)
        );
    }

    #[test]
    fn the_envelope_rises_settles_and_lets_go() {
        let sr = 48000.0;
        let mut e = FilterEnvelope::default();
        e.key_on();
        let mut peak = 0.0f32;
        for _ in 0..(0.1 * sr) as usize {
            peak = peak.max(e.tick(0.05, 0.2, 0.4, 0.3, sr));
        }
        assert!(peak >= 0.999, "attack reaches the top in its time");
        for _ in 0..(2.0 * sr) as usize {
            e.tick(0.05, 0.2, 0.4, 0.3, sr);
        }
        assert!(
            (e.level() - 0.4).abs() < 0.01,
            "settles at the sustain: {}",
            e.level()
        );
        e.key_off();
        for _ in 0..(3.0 * sr) as usize {
            e.tick(0.05, 0.2, 0.4, 0.3, sr);
        }
        assert_eq!(e.level(), 0.0, "and is gone after the release");
    }
}
