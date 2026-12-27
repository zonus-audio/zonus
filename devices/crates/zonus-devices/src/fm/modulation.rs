//! FM Six's modulation matrix and its two modulation envelopes (FM Six 2, phase B).
//!
//! A route takes a source, optionally scaled by a second one (the "via", e.g. an LFO by the mod
//! wheel), times an amount, to a destination. The sources and destinations are the lists in
//! `params_ext.rs`, by index. Per-voice destinations (pitch, an operator's level or ratio, the filter,
//! pan, ...) are worked out inside each voice from every source; global ones (an LFO's rate, an
//! effect, the morph) once per sample from the global sources only, the per-voice ones counting as
//! zero there. A matrix with no route does nothing and costs nothing, so a patch from before it is
//! the same to the bit.

use super::params::{
    self as p, MENV_ATK, MENV_CURVE, MENV_DEC, MENV_LOOP, MENV_REL, MENV_STRIDE, MENV_SUS, MM_AMT,
    MM_DST, MM_SLOTS, MM_SRC, MM_STRIDE, MM_VIA,
};

pub const SOURCES: usize = 16;

// The sources, by their index in `MOD_SOURCES`.
pub const SRC_NONE: usize = 0;
pub const SRC_LFO1: usize = 1;
pub const SRC_LFO2: usize = 2;
pub const SRC_ENV1: usize = 3;
pub const SRC_ENV2: usize = 4;
pub const SRC_VELOCITY: usize = 5;
pub const SRC_KEY: usize = 6;
pub const SRC_WHEEL: usize = 7;
pub const SRC_PRESSURE: usize = 8;
pub const SRC_EXPRESSION: usize = 9;
pub const SRC_MACRO1: usize = 10;
pub const SRC_RANDOM: usize = 14;
pub const SRC_ACCENT: usize = 15;

// The destinations, by their index in `MOD_DESTS`.
pub const DST_PITCH: usize = 1;
pub const DST_LEVEL1: usize = 2;
pub const DST_RATIO1: usize = 8;
pub const DST_FEEDBACK: usize = 14;
pub const DST_BRIGHTNESS: usize = 15;
pub const DST_CUTOFF: usize = 16;
pub const DST_RESONANCE: usize = 17;
pub const DST_PAN: usize = 18;
pub const DST_AMP: usize = 19;
pub const DST_LFO1_RATE: usize = 20;
pub const DST_LFO2_RATE: usize = 21;
pub const DST_ENV_TIME: usize = 22;
/// The effects' destinations, in order: drive, chorus, flanger, phaser, tremolo, delay, reverb, send.
pub const DST_FX1: usize = 23;
// Each effect's place among them.
pub const FX_DRIVE: usize = 0;
pub const FX_CHORUS: usize = 1;
pub const FX_FLANGER: usize = 2;
pub const FX_PHASER: usize = 3;
pub const FX_TREMOLO: usize = 4;
pub const FX_DELAY: usize = 5;
pub const FX_REVERB: usize = 6;
pub const FX_SEND: usize = 7;
pub const FX_DESTS: usize = 8;
pub const DST_MORPH_X: usize = 31;
pub const DST_MORPH_Y: usize = 32;

/// What a full source at a full amount is worth at each kind of destination.
pub const PITCH_SEMITONES: f64 = 12.0;
pub const LEVEL_DB: f32 = 24.0;
pub const RATIO_SEMITONES: f64 = 12.0;
pub const FEEDBACK_STEPS: f32 = 7.0;
pub const BRIGHT_DB: f32 = 18.0;
pub const CUTOFF_OCTAVES: f32 = 6.0;
pub const RATE_OCTAVES: f64 = 3.0;
pub const TIME_OCTAVES: f64 = 3.0;

/// Whether a source has a value of its own in each voice.
pub const fn is_voice_source(src: usize) -> bool {
    matches!(
        src,
        SRC_ENV1 | SRC_ENV2 | SRC_VELOCITY | SRC_KEY | SRC_RANDOM | SRC_ACCENT
    )
}

/// Whether a destination is worked out in each voice (else once, for the whole instrument).
pub const fn is_voice_dest(dst: usize) -> bool {
    dst >= DST_PITCH && dst <= DST_AMP
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Route {
    pub src: u8,
    pub via: u8,
    pub dst: u8,
    pub amount: f32,
}

/// The routes that do something, gathered once per piece of a block.
#[derive(Clone, Copy, Debug, Default)]
pub struct Matrix {
    routes: [Route; MM_SLOTS],
    len: usize,
    /// Bit `s`: source `s` is read by some route (as a source or a via).
    sources: u32,
    voice: bool,
    global: bool,
    time: bool,
}

impl Matrix {
    pub fn read(values: &[f64]) -> Self {
        let mut m = Matrix::default();
        for n in 0..MM_SLOTS {
            let at = |k: usize| values[p::MM1 + n * MM_STRIDE + k];
            let src = at(MM_SRC).round().clamp(0.0, (SOURCES - 1) as f64) as usize;
            let via = at(MM_VIA).round().clamp(0.0, (SOURCES - 1) as f64) as usize;
            let dst = at(MM_DST)
                .round()
                .clamp(0.0, (p::MOD_DESTS.len() - 1) as f64) as usize;
            // A host rounds a -1..1 parameter to its step from the bottom, so a zero arrives as
            // 1e-16: anything that small is nothing.
            let amount = snap(at(MM_AMT)) as f32;
            if src == SRC_NONE || dst == 0 || amount == 0.0 {
                continue;
            }
            m.routes[m.len] = Route {
                src: src as u8,
                via: via as u8,
                dst: dst as u8,
                amount,
            };
            m.len += 1;
            m.sources |= 1 << src;
            if via != SRC_NONE {
                m.sources |= 1 << via;
            }
            if dst == DST_ENV_TIME {
                m.time = true;
            } else if is_voice_dest(dst) {
                m.voice = true;
            } else {
                m.global = true;
            }
        }
        m
    }

    pub fn routes(&self) -> &[Route] {
        &self.routes[..self.len]
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether some route reads source `src`.
    pub fn uses(&self, src: usize) -> bool {
        self.sources & (1 << src) != 0
    }

    /// Whether a voice has anything to work out per sample.
    pub fn has_voice_routes(&self) -> bool {
        self.voice
    }

    pub fn has_global_routes(&self) -> bool {
        self.global
    }

    pub fn has_time_routes(&self) -> bool {
        self.time
    }

    /// Whether some route goes to destination `dst`.
    pub fn routes_to(&self, dst: usize) -> bool {
        self.routes().iter().any(|r| r.dst as usize == dst)
    }

    fn value(route: &Route, sources: &[f32; SOURCES]) -> f32 {
        let via = if route.via as usize == SRC_NONE {
            1.0
        } else {
            sources[route.via as usize]
        };
        sources[route.src as usize] * via * route.amount
    }

    /// The per-voice destinations' offsets from `sources` (the voice's own values).
    pub fn voice_targets(&self, sources: &[f32; SOURCES]) -> VoiceTargets {
        let mut t = VoiceTargets::default();
        for r in self.routes() {
            let dst = r.dst as usize;
            if !is_voice_dest(dst) {
                continue;
            }
            let v = Self::value(r, sources);
            match dst {
                DST_PITCH => t.pitch += f64::from(v) * PITCH_SEMITONES,
                d if (DST_LEVEL1..DST_LEVEL1 + 6).contains(&d) => {
                    t.level_db[d - DST_LEVEL1] += v * LEVEL_DB
                }
                d if (DST_RATIO1..DST_RATIO1 + 6).contains(&d) => {
                    t.ratio[d - DST_RATIO1] += f64::from(v) * RATIO_SEMITONES
                }
                DST_FEEDBACK => t.feedback += v * FEEDBACK_STEPS,
                DST_BRIGHTNESS => t.bright_db += v * BRIGHT_DB,
                DST_CUTOFF => t.cutoff += v * CUTOFF_OCTAVES,
                DST_RESONANCE => t.resonance += v,
                DST_PAN => t.pan += v,
                DST_AMP => t.amp += v,
                _ => {}
            }
        }
        t
    }

    /// The global destinations' offsets from `sources` (the per-voice ones zero).
    pub fn global_targets(&self, sources: &[f32; SOURCES]) -> GlobalTargets {
        let mut t = GlobalTargets::default();
        for r in self.routes() {
            let dst = r.dst as usize;
            if is_voice_dest(dst) || dst == DST_ENV_TIME {
                continue;
            }
            let v = Self::value(r, sources);
            match dst {
                DST_LFO1_RATE => t.lfo_rate[0] += f64::from(v) * RATE_OCTAVES,
                DST_LFO2_RATE => t.lfo_rate[1] += f64::from(v) * RATE_OCTAVES,
                d if (DST_FX1..DST_FX1 + FX_DESTS).contains(&d) => t.fx[d - DST_FX1] += v,
                DST_MORPH_X => t.morph[0] += v,
                DST_MORPH_Y => t.morph[1] += v,
                _ => {}
            }
        }
        t
    }

    /// The factor on every envelope stage's time a note starts with: two to the power of the
    /// routes to "Env Time", in octaves.
    pub fn time_factor(&self, sources: &[f32; SOURCES]) -> f64 {
        let octaves: f64 = self
            .routes()
            .iter()
            .filter(|r| r.dst as usize == DST_ENV_TIME)
            .map(|r| f64::from(Self::value(r, sources)) * TIME_OCTAVES)
            .sum();
        2.0f64.powf(octaves)
    }
}

/// What the matrix does to one voice now: offsets, zero for none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VoiceTargets {
    pub pitch: f64,
    pub level_db: [f32; 6],
    pub ratio: [f64; 6],
    pub feedback: f32,
    pub bright_db: f32,
    pub cutoff: f32,
    pub resonance: f32,
    pub pan: f32,
    pub amp: f32,
}

/// What the matrix does to the instrument as a whole now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlobalTargets {
    /// Octaves on each LFO's rate.
    pub lfo_rate: [f64; 2],
    /// Added to each effect's amount (drive, chorus, flanger, phaser, tremolo, delay, reverb, send).
    pub fx: [f32; FX_DESTS],
    pub morph: [f32; 2],
}

// --- the modulation envelopes ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModEnvSettings {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    /// -1..1: below 0 a stage rises fast and settles, above it starts slow; 0 straight.
    pub curve: f32,
    /// Starts again from the attack each time the decay reaches the sustain, while the key is held.
    pub looping: bool,
}

impl Default for ModEnvSettings {
    fn default() -> Self {
        Self {
            attack: 0.01,
            decay: 0.3,
            sustain: 0.0,
            release: 0.3,
            curve: 0.0,
            looping: false,
        }
    }
}

impl ModEnvSettings {
    pub fn read(values: &[f64], n: usize) -> Self {
        let at = |k: usize| values[p::MENV1 + n * MENV_STRIDE + k];
        Self {
            attack: at(MENV_ATK) as f32,
            decay: at(MENV_DEC) as f32,
            sustain: at(MENV_SUS).clamp(0.0, 1.0) as f32,
            release: at(MENV_REL) as f32,
            curve: snap(at(MENV_CURVE)).clamp(-1.0, 1.0) as f32,
            looping: at(MENV_LOOP).round() as i32 == 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// An ADSR in seconds, 0..1, straight segments shaped by the curve on the way out.
#[derive(Clone, Copy, Debug, Default)]
pub struct ModEnvelope {
    stage: Stage,
    level: f32,
    /// Where the release began, so it takes its whole time from there.
    from: f32,
}

impl ModEnvelope {
    pub fn key_on(&mut self) {
        self.stage = Stage::Attack;
    }

    pub fn key_off(&mut self) {
        if self.stage != Stage::Idle {
            self.stage = Stage::Release;
            self.from = self.level;
        }
    }

    /// One sample's value.
    pub fn tick(&mut self, s: &ModEnvSettings, sr: f32) -> f32 {
        let step = |seconds: f32| 1.0 / (seconds * sr).max(1.0);
        match self.stage {
            Stage::Idle => self.level = 0.0,
            Stage::Attack => {
                self.level += step(s.attack);
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                self.level -= (1.0 - s.sustain) * step(s.decay);
                if self.level <= s.sustain {
                    self.level = s.sustain;
                    self.stage = if s.looping {
                        Stage::Attack
                    } else {
                        Stage::Sustain
                    };
                }
            }
            Stage::Sustain => self.level = s.sustain,
            Stage::Release => {
                self.level -= self.from * step(s.release);
                if self.level <= 0.0 {
                    self.level = 0.0;
                    self.stage = Stage::Idle;
                }
            }
        }
        shape(self.level, s.curve)
    }
}

/// A value within a millionth of zero, as zero: what a host's rounding to a step leaves of it.
pub fn snap(v: f64) -> f64 {
    if v.abs() < 1.0e-6 { 0.0 } else { v }
}

/// The curve applied to a straight 0..1 value.
pub fn shape(x: f32, curve: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if curve == 0.0 {
        x
    } else if curve > 0.0 {
        x.powf(1.0 + 3.0 * curve)
    } else {
        1.0 - (1.0 - x).powf(1.0 - 3.0 * curve)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_envelope_rises_decays_holds_and_releases_in_its_times() {
        let s = ModEnvSettings {
            attack: 0.01,
            decay: 0.02,
            sustain: 0.5,
            release: 0.04,
            curve: 0.0,
            looping: false,
        };
        let mut e = ModEnvelope::default();
        e.key_on();
        let sr = 1000.0;
        let run = |e: &mut ModEnvelope, n: usize| (0..n).map(|_| e.tick(&s, sr)).last().unwrap();
        assert!(
            (run(&mut e, 10) - 1.0).abs() < 1e-5,
            "the top after the attack"
        );
        assert!(
            (run(&mut e, 20) - 0.5).abs() < 1e-4,
            "the sustain after the decay"
        );
        assert_eq!(run(&mut e, 100), 0.5);
        e.key_off();
        assert!(
            run(&mut e, 20) > 0.2,
            "half way down after half the release"
        );
        assert_eq!(run(&mut e, 30), 0.0);
    }

    #[test]
    fn a_looping_envelope_starts_again_while_held() {
        let s = ModEnvSettings {
            attack: 0.01,
            decay: 0.01,
            sustain: 0.0,
            looping: true,
            ..ModEnvSettings::default()
        };
        let mut e = ModEnvelope::default();
        e.key_on();
        let tops = (0..200)
            .map(|_| e.tick(&s, 1000.0))
            .filter(|v| *v >= 0.999)
            .count();
        assert!(
            tops >= 9,
            "ten cycles of 20 ms in 200 ms reach the top: {tops}"
        );
    }
}
