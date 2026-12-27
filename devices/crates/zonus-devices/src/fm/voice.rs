//! One voice (six operators, six envelopes and a pitch envelope playing a note), the pitch envelope,
//! and the policy for which voice to take when all are busy. Ported from `devices/src/dsp/FmVoice.h`.

use super::core::{self, LOG_MAX, NUM_OPERATORS, Operator, algorithm, ratio_for};
use super::envelope::{
    Envelope, EnvelopeParams, ScalingCurve, full_sweep_seconds, level_scaling_offset,
    rate_scaling_factor, velocity_attenuation,
};
use super::filter::{Filter, FilterEnvelope, FilterMode};
use super::lfo::{Lfo, LfoSettings};
use super::modulation::{
    Matrix, ModEnvSettings, ModEnvelope, SOURCES, SRC_ACCENT, SRC_ENV1, SRC_ENV2, SRC_EXPRESSION,
    SRC_KEY, SRC_LFO1, SRC_LFO2, SRC_MACRO1, SRC_PRESSURE, SRC_RANDOM, SRC_VELOCITY, SRC_WHEEL,
    VoiceTargets,
};

const DB_PER_OCTAVE: f64 = 6.020599913279624;

/// The pitch envelope: four rates and levels like the operators', but its output is semitones and
/// its centre is level 50, linear in pitch rather than in decibels.
#[derive(Clone, Copy, Debug)]
pub struct PitchEnvelopeParams {
    pub rate: [i32; 4],
    pub level: [i32; 4],
}

impl Default for PitchEnvelopeParams {
    fn default() -> Self {
        Self {
            rate: [99; 4],
            level: [50; 4],
        }
    }
}

#[derive(Clone, Default)]
pub struct PitchEnvelope {
    params: PitchEnvelopeParams,
    sr: f64,
    semitones: f64,
    target: f64,
    step: f64,
    stage: i32,
    running: bool,
}

impl PitchEnvelope {
    /// Level 0..99 as semitones either side of the note; 50 is exactly zero.
    pub fn semitones_for_level(level: i32) -> f64 {
        (f64::from(level.clamp(0, 99)) - 50.0) / 49.0 * 48.0
    }

    pub fn configure(&mut self, p: &PitchEnvelopeParams, sample_rate: f64) {
        self.params = *p;
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            44100.0
        };
        if self.step == 0.0 {
            self.step = 1.0;
        }
    }

    pub fn key_on(&mut self) {
        self.stage = 0;
        self.running = true;
        self.enter_stage();
    }

    pub fn key_off(&mut self) {
        if self.running {
            self.stage = 3;
            self.enter_stage();
        }
    }

    pub fn tick(&mut self) -> f64 {
        if !self.running {
            return 0.0;
        }
        if self.semitones < self.target {
            self.semitones = self.target.min(self.semitones + self.step);
        } else {
            self.semitones = self.target.max(self.semitones - self.step);
        }
        if (self.semitones - self.target).abs() <= self.step {
            self.semitones = self.target;
            if self.stage < 2 {
                self.stage += 1;
                self.enter_stage();
            }
        }
        self.semitones
    }

    pub fn current(&self) -> f64 {
        self.semitones
    }

    fn enter_stage(&mut self) {
        let s = self.stage.clamp(0, 3) as usize;
        self.target = Self::semitones_for_level(self.params.level[s]);
        let seconds = full_sweep_seconds(self.params.rate[s]).max(1.0e-4);
        self.step = 96.0 / (seconds * self.sr).max(1.0);
    }
}

/// Everything an operator needs, gathered once per piece of a block.
#[derive(Clone, Copy, Debug)]
pub struct OperatorConfig {
    pub level: i32,
    pub coarse: i32,
    pub fine: i32,
    pub detune: i32,
    pub eg: EnvelopeParams,
    pub rate_scaling: i32,
    pub velocity_sens: i32,
    pub break_point: i32,
    pub left_depth: i32,
    pub right_depth: i32,
    pub left_curve: ScalingCurve,
    pub right_curve: ScalingCurve,
    /// 0 the sine, 1 its half, 2 its absolute value, 3 the sine at double the phase.
    pub wave: u8,
    /// A fixed frequency instead of a ratio of the note.
    pub fixed: bool,
    pub fixed_hz: f64,
    /// How far the first LFO moves this operator's level, 0..99.
    pub ams: i32,
    /// Silenced at the output; its envelope still runs.
    pub muted: bool,
    /// Where a carrier sits in the stereo field, -1..1.
    pub pan: f32,
    /// Its own feedback, 0..7, beside the algorithm's.
    pub feedback: i32,
}

impl Default for OperatorConfig {
    fn default() -> Self {
        Self {
            level: 0,
            coarse: 1,
            fine: 0,
            detune: 7,
            eg: EnvelopeParams::default(),
            rate_scaling: 0,
            velocity_sens: 0,
            break_point: 60,
            left_depth: 0,
            right_depth: 0,
            left_curve: ScalingCurve::NegLinear,
            right_curve: ScalingCurve::NegLinear,
            wave: 0,
            fixed: false,
            fixed_hz: 440.0,
            ams: 0,
            muted: false,
            pan: 0.0,
            feedback: 0,
        }
    }
}

/// An algorithm of the player's own: how much each operator modulates each other one (its own
/// feedback on the diagonal, as 0..7 steps) and how much of each reaches the output.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CustomAlgorithm {
    /// `amount[to][from]`, 1.0 the strength of a fixed algorithm's connection.
    pub amount: [[f32; NUM_OPERATORS]; NUM_OPERATORS],
    pub out: [f32; NUM_OPERATORS],
    pub feedback: [i32; NUM_OPERATORS],
}

impl CustomAlgorithm {
    pub fn carriers(&self) -> u8 {
        (0..NUM_OPERATORS).fold(0, |m, n| if self.out[n] > 0.0 { m | (1 << n) } else { m })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct VoiceConfig {
    pub algorithm: i32,
    pub feedback: i32,
    pub op: [OperatorConfig; NUM_OPERATORS],
    pub pitch_eg: PitchEnvelopeParams,
    /// Semitones added to every note.
    pub transpose: i32,
    /// Whether any carrier is panned: the voice then renders two channels.
    pub stereo: bool,
    /// The player's own algorithm, in place of `algorithm`.
    pub custom: Option<CustomAlgorithm>,
}

impl VoiceConfig {
    /// Which operators reach the output.
    pub fn carriers(&self) -> u8 {
        match &self.custom {
            Some(c) => c.carriers(),
            None => algorithm(self.algorithm).carriers,
        }
    }
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            algorithm: 1,
            feedback: 0,
            op: [OperatorConfig::default(); NUM_OPERATORS],
            pitch_eg: PitchEnvelopeParams::default(),
            transpose: 0,
            stereo: false,
            custom: None,
        }
    }
}

/// A MIDI note's frequency, A = 440 Hz.
pub fn note_in_hertz(note: i32) -> f64 {
    440.0 * 2.0f64.powf(f64::from(note - 69) / 12.0)
}

/// What the player's hands are doing to a voice right now.
#[derive(Clone, Copy, Debug)]
pub struct Controls {
    /// The pitch bend as a frequency ratio (1.0 for none).
    pub bend_factor: f64,
    /// Added to every modulator's attenuation, Q8 log units (negative: louder); 0 for none.
    pub brightness: i32,
    /// The mod wheel, 0..1.
    pub wheel: f32,
    /// Channel pressure, 0..1.
    pub channel_pressure: f32,
    /// The free-running LFOs' values now, -1..1.
    pub global_lfo: [f32; 2],
    /// The macros, 0..1.
    pub macros: [f32; 4],
    /// The expression pedal, 0..1.
    pub expression: f32,
    /// What the matrix makes of each LFO's rate, a factor (1.0 for none).
    pub lfo_rate: [f64; 2],
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            bend_factor: 1.0,
            brightness: 0,
            wheel: 0.0,
            channel_pressure: 0.0,
            global_lfo: [0.0; 2],
            macros: [0.0; 4],
            expression: 1.0,
            lfo_rate: [1.0; 2],
        }
    }
}

/// A voice's filter, read once per piece of a block.
#[derive(Clone, Copy, Debug)]
pub struct FilterSettings {
    pub mode: FilterMode,
    pub cutoff_hz: f32,
    pub resonance: f32,
    /// How much of the key's distance from middle C moves the cutoff, 0..1 of an octave per octave.
    pub key_tracking: f32,
    /// How far the filter's envelope moves the cutoff, octaves.
    pub env_octaves: f32,
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    /// Octaves a full-velocity key adds over a light one.
    pub velocity_octaves: f32,
    /// Octaves the wheel adds at the top.
    pub wheel_octaves: f32,
}

impl Default for FilterSettings {
    fn default() -> Self {
        Self {
            mode: FilterMode::Off,
            cutoff_hz: 8000.0,
            resonance: 0.1,
            key_tracking: 0.0,
            env_octaves: 0.0,
            attack: 0.01,
            decay: 0.3,
            sustain: 1.0,
            release: 0.2,
            velocity_octaves: 0.0,
            wheel_octaves: 0.0,
        }
    }
}

/// What modulates a voice and the filter it plays through, per piece of a block.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mods {
    pub lfo: [LfoSettings; 2],
    /// Vibrato (LFO 1's pitch depth, added) at the top of the wheel and of the pressure, semitones.
    pub wheel_vibrato: f64,
    pub after_vibrato: f64,
    pub filter: FilterSettings,
    /// Whether any operator takes its level from the first LFO.
    pub ams_used: bool,
    pub matrix: Matrix,
    pub menv: [ModEnvSettings; 2],
}

impl Mods {
    fn lfos_used(&self) -> bool {
        self.lfo.iter().any(LfoSettings::is_used)
            || self.wheel_vibrato != 0.0
            || self.after_vibrato != 0.0
            || self.ams_used
            || self.matrix.uses(SRC_LFO1)
            || self.matrix.uses(SRC_LFO2)
    }
}

#[derive(Clone)]
pub struct Voice {
    sr: f64,
    operators: [Operator; NUM_OPERATORS],
    envelopes: [Envelope; NUM_OPERATORS],
    last_out: [f32; NUM_OPERATORS],
    pitch_env: PitchEnvelope,
    note: i32,
    velocity: i32,
    held: bool,
    age: i64,
    current_hz: f64,
    target_hz: f64,
    /// Which note-on started it: voices of one unison stack share it.
    group: u32,
    /// Where it sits in the stereo field, -1 (left) to 1 (right).
    pan: f32,
    /// Its own detune as a frequency ratio (1.0 for none).
    detune_factor: f64,
    /// Polyphonic key pressure, 0 to 1.
    pressure: f32,
    /// Its own LFOs (the ones set to restart at the note), and how long it has sounded.
    lfo: [Lfo; 2],
    since_start: u64,
    filter: Filter,
    /// The right channel's filter, for a voice whose carriers are panned.
    filter_r: Filter,
    filter_env: FilterEnvelope,
    /// The matrix's: two envelopes, a random value drawn at the note, the accent the arpeggiator
    /// gave the note, the factor on the envelopes' times the note starts with, and the pan the
    /// matrix adds now.
    menv: [ModEnvelope; 2],
    random: f32,
    accent: f32,
    time_factor: f64,
    pan_mod: f32,
    /// MPE: the channel the note came on, its own bend (a frequency ratio) and timbre (CC74, 0..1);
    /// and the tuning's ratio to equal temperament for it. The next note's, until it starts.
    channel: u8,
    next_channel: u8,
    mpe_bend: f64,
    timbre: f32,
    tuning: f64,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            sr: 44100.0,
            operators: Default::default(),
            envelopes: Default::default(),
            last_out: [0.0; NUM_OPERATORS],
            pitch_env: PitchEnvelope::default(),
            note: -1,
            velocity: 100,
            held: false,
            age: 0,
            current_hz: 0.0,
            target_hz: 0.0,
            group: 0,
            pan: 0.0,
            detune_factor: 1.0,
            pressure: 0.0,
            lfo: [Lfo::default(); 2],
            since_start: 0,
            filter: Filter::default(),
            filter_r: Filter::default(),
            filter_env: FilterEnvelope::default(),
            menv: [ModEnvelope::default(); 2],
            random: 0.0,
            accent: 0.0,
            time_factor: 1.0,
            pan_mod: 0.0,
            channel: 0,
            next_channel: 0,
            mpe_bend: 1.0,
            timbre: 0.0,
            tuning: 1.0,
        }
    }
}

impl Voice {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            44100.0
        };
        for o in &mut self.operators {
            o.reset();
        }
        self.last_out = [0.0; NUM_OPERATORS];
        self.note = -1;
        self.held = false;
        self.age = 0;
    }

    /// The rate the voice runs at, for the quality's oversampling: notes started from now take it;
    /// one sounding keeps the rates it began with until it ends.
    pub fn set_rate(&mut self, sample_rate: f64) {
        self.sr = sample_rate;
    }

    /// The ceiling an operator works down from: its LEVEL dial, then what the keyboard does to it,
    /// then what the touch does, in level units until the last step.
    pub fn ceiling_for(c: &OperatorConfig, midi_note: i32, velocity: i32) -> i32 {
        let scaled = f64::from(c.level)
            + level_scaling_offset(
                midi_note,
                c.break_point,
                c.left_depth,
                c.right_depth,
                c.left_curve,
                c.right_curve,
            );
        let clamped = scaled.clamp(0.0, 99.0);
        let floor_db = 14.0 * DB_PER_OCTAVE;
        let db = (1.0 - clamped / 99.0).powf(1.6) * (floor_db - 1.0);
        let from_dial = if clamped <= 0.0 {
            LOG_MAX
        } else {
            (db / DB_PER_OCTAVE * f64::from(core::LOG_ONE)).round() as i32
        };
        (from_dial + velocity_attenuation(velocity, c.velocity_sens)).clamp(0, LOG_MAX)
    }

    pub fn start(&mut self, midi_note: i32, vel: i32, cfg: &VoiceConfig, glide_from_hz: f64) {
        self.note = midi_note;
        self.velocity = vel;
        self.held = true;
        self.age += 1;
        self.target_hz = note_in_hertz(midi_note + cfg.transpose);
        if self.tuning != 1.0 {
            self.target_hz *= self.tuning;
        }
        self.channel = self.next_channel;
        self.mpe_bend = 1.0;
        self.timbre = 0.0;
        self.current_hz = if glide_from_hz > 0.0 {
            glide_from_hz
        } else {
            self.target_hz
        };
        for i in 0..NUM_OPERATORS {
            let c = &cfg.op[i];
            // The matrix's "Env Time": every stage longer or shorter (exactly as set without it).
            let mut eg = c.eg;
            if self.time_factor != 1.0 {
                for t in &mut eg.time {
                    *t *= self.time_factor;
                }
            }
            self.envelopes[i].configure(
                &eg,
                Self::ceiling_for(c, midi_note, vel),
                rate_scaling_factor(midi_note, c.rate_scaling),
                self.sr,
            );
            self.envelopes[i].key_on();
        }
        self.pitch_env.configure(&cfg.pitch_eg, self.sr);
        self.pitch_env.key_on();
        // The voice's own LFOs begin at its note, with a sequence of their own; its filter starts clean.
        for (k, lfo) in self.lfo.iter_mut().enumerate() {
            lfo.restart(
                (self.age as u32).wrapping_mul(2_654_435_761) ^ (k as u32 + 1) ^ midi_note as u32,
            );
        }
        // Each operator's noise its own sequence, as the LFOs above.
        for (k, op) in self.operators.iter_mut().enumerate() {
            op.seed_noise(
                (self.age as u32).wrapping_mul(2_246_822_519)
                    ^ (k as u32 + 1).wrapping_mul(3_266_489_917)
                    ^ (midi_note as u32).wrapping_mul(668_265_263),
            );
        }
        self.since_start = 0;
        self.filter.reset();
        self.filter_r.reset();
        self.filter_env = FilterEnvelope::default();
        self.filter_env.key_on();
        self.menv = [ModEnvelope::default(); 2];
        for e in &mut self.menv {
            e.key_on();
        }
        let r = (self.age as u32)
            .wrapping_mul(2_246_822_519)
            .wrapping_add(midi_note as u32)
            .wrapping_mul(3_266_489_917);
        self.random = (r >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
        self.pan_mod = 0.0;
    }

    /// What the next `start` takes from the matrix and the arpeggiator: the factor on its envelopes'
    /// times and the accent of the note (0..1); from MPE the channel it came on, and from the tuning
    /// its ratio to equal temperament (1 for none).
    pub fn prepare_note(&mut self, time_factor: f64, accent: f32, channel: u8, tuning: f64) {
        self.time_factor = time_factor;
        self.accent = accent;
        self.next_channel = channel;
        self.tuning = tuning;
    }

    pub fn channel(&self) -> u8 {
        self.channel
    }

    /// MPE: this note's own bend, as a frequency ratio.
    pub fn set_mpe_bend(&mut self, ratio: f64) {
        self.mpe_bend = ratio;
    }

    /// MPE: this note's timbre (CC74), 0..1; it opens the modulators as the wheel does.
    pub fn set_timbre(&mut self, timbre: f32) {
        self.timbre = timbre;
    }

    /// The pan the matrix adds to the voice's own now.
    pub fn pan_mod(&self) -> f32 {
        self.pan_mod
    }

    /// Re-pitches without restarting the envelopes: a legato slur, and what a portamento glides to.
    pub fn slide_to(&mut self, midi_note: i32, transpose: i32, tuning: f64) {
        self.note = midi_note;
        self.target_hz = note_in_hertz(midi_note + transpose);
        if tuning != 1.0 {
            self.target_hz *= tuning;
        }
    }

    pub fn release(&mut self) {
        self.held = false;
        for e in &mut self.envelopes {
            e.key_off();
        }
        self.pitch_env.key_off();
        self.filter_env.key_off();
        for e in &mut self.menv {
            e.key_off();
        }
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    pub fn note(&self) -> i32 {
        self.note
    }

    pub fn age(&self) -> i64 {
        self.age
    }

    pub fn group(&self) -> u32 {
        self.group
    }

    pub fn pan(&self) -> f32 {
        self.pan
    }

    pub fn pressure(&self) -> f32 {
        self.pressure
    }

    pub fn set_pressure(&mut self, pressure: f32) {
        self.pressure = pressure;
    }

    /// What makes this voice one of a unison stack: its group, its place in the stereo field and its
    /// own detune in cents. A plain voice is group 0 at the centre, in tune.
    pub fn set_character(&mut self, group: u32, pan: f32, detune_cents: f64) {
        self.group = group;
        self.pan = pan;
        self.detune_factor = if detune_cents == 0.0 {
            1.0
        } else {
            2.0f64.powf(detune_cents / 1200.0)
        };
        self.pressure = 0.0;
    }

    /// Sounding while any envelope still is.
    pub fn is_sounding(&self) -> bool {
        self.envelopes.iter().any(Envelope::is_active)
    }

    /// How quiet the voice is, as attenuation: the quietest carrier.
    pub fn quietness(&self, cfg: &VoiceConfig) -> i32 {
        let carriers = cfg.carriers();
        (0..NUM_OPERATORS)
            .filter(|i| carriers & (1 << i) != 0)
            .map(|i| self.envelopes[i].current())
            .fold(LOG_MAX, i32::min)
    }

    /// One sample. `glide_coefficient` is 0 for an instant jump, else the per-sample fraction of the
    /// remaining interval a portamento covers.
    pub fn render(
        &mut self,
        cfg: &VoiceConfig,
        glide_coefficient: f64,
        ctl: &Controls,
        mods: &Mods,
    ) -> (f32, f32) {
        if !self.is_sounding() {
            return (0.0, 0.0);
        }
        if glide_coefficient > 0.0 && self.current_hz != self.target_hz {
            // Glided in the log of frequency: the same musical distance per unit time everywhere.
            let log_now = self.current_hz.ln();
            let log_to = self.target_hz.ln();
            self.current_hz = (log_now + (log_to - log_now) * glide_coefficient).exp();
            if (log_to - self.current_hz.ln()).abs() < 1.0e-5 {
                self.current_hz = self.target_hz;
            }
        } else {
            self.current_hz = self.target_hz;
        }
        let bend = self.pitch_env.tick();
        let hz = self.current_hz * 2.0f64.powf(bend / 12.0);
        // Neutral controls multiply by exactly 1.0, so a patch played without them is unchanged.
        let hz = hz * (ctl.bend_factor * self.detune_factor);
        let hz = if self.mpe_bend != 1.0 {
            hz * self.mpe_bend
        } else {
            hz
        };
        // The LFOs: a voice's own where it is set to restart at the note, else the shared one, each
        // faded in over its time. Nothing is computed for a patch that uses none.
        let pressure = self.pressure.max(ctl.channel_pressure);
        let (mut lfo, lfos_used) = ([0.0f32; 2], mods.lfos_used());
        if lfos_used {
            for k in 0..2 {
                let s = &mods.lfo[k];
                let raw = if s.key {
                    self.lfo[k].tick(s.wave, s.rate_hz * ctl.lfo_rate[k], self.sr)
                } else {
                    ctl.global_lfo[k]
                };
                let fade = if s.fade_s > 0.0 {
                    (self.since_start as f64 / (s.fade_s * self.sr)).min(1.0) as f32
                } else {
                    1.0
                };
                lfo[k] = raw * fade;
            }
        }
        self.since_start += 1;
        // The matrix, from this voice's own sources; nothing at all for a patch without routes.
        let t = if mods.matrix.has_voice_routes() {
            let m = &mods.matrix;
            let mut env = [0.0f32; 2];
            for (k, e) in env.iter_mut().enumerate() {
                if m.uses(SRC_ENV1 + k) {
                    *e = self.menv[k].tick(&mods.menv[k], self.sr as f32);
                }
            }
            let mut src = [0.0f32; SOURCES];
            src[SRC_LFO1] = lfo[0];
            src[SRC_LFO2] = lfo[1];
            src[SRC_ENV1] = env[0];
            src[SRC_ENV2] = env[1];
            src[SRC_VELOCITY] = self.velocity as f32 / 127.0;
            src[SRC_KEY] = ((self.note - 60) as f32 / 48.0).clamp(-1.0, 1.0);
            src[SRC_WHEEL] = ctl.wheel;
            src[SRC_PRESSURE] = pressure;
            src[SRC_EXPRESSION] = ctl.expression;
            src[SRC_MACRO1..SRC_MACRO1 + 4].copy_from_slice(&ctl.macros);
            src[SRC_RANDOM] = self.random;
            src[SRC_ACCENT] = self.accent;
            Some(m.voice_targets(&src))
        } else {
            None
        };
        let t: VoiceTargets = t.unwrap_or_default();
        self.pan_mod = t.pan;
        let hz = if t.pitch != 0.0 {
            hz * 2.0f64.powf(t.pitch / 12.0)
        } else {
            hz
        };
        let hz = if lfos_used {
            let semitones = f64::from(lfo[0])
                * (mods.lfo[0].pitch
                    + f64::from(ctl.wheel) * mods.wheel_vibrato
                    + f64::from(pressure) * mods.after_vibrato)
                + f64::from(lfo[1]) * mods.lfo[1].pitch;
            if semitones != 0.0 {
                hz * 2.0f64.powf(semitones / 12.0)
            } else {
                hz
            }
        } else {
            hz
        };
        let mut brightness = ctl.brightness;
        if self.timbre > 0.0 {
            brightness -= (self.timbre * 3.0 * 256.0).round() as i32;
        }
        if t.bright_db != 0.0 {
            brightness -= (f64::from(t.bright_db) / DB_PER_OCTAVE * 256.0).round() as i32;
        }
        if lfos_used {
            for k in 0..2 {
                if mods.lfo[k].bright > 0 {
                    let amount = (lfo[k] * 0.5 + 0.5) * mods.lfo[k].bright as f32 / 99.0;
                    brightness -= (amount * 3.0 * 256.0).round() as i32;
                }
            }
        }
        for i in 0..NUM_OPERATORS {
            let c = &cfg.op[i];
            let op_hz = if c.fixed {
                c.fixed_hz
            } else {
                hz * ratio_for(c.coarse, c.fine, c.detune)
            };
            let op_hz = if t.ratio[i] != 0.0 {
                op_hz * 2.0f64.powf(t.ratio[i] / 12.0)
            } else {
                op_hz
            };
            self.operators[i].set_frequency(op_hz, self.sr);
        }
        let a = algorithm(cfg.algorithm);
        let carriers = cfg.carriers();
        let mut out = 0.0f32;
        // A panned carrier moves to one side: left is the sum less it, right the sum plus it.
        let mut side = 0.0f32;
        for op in (0..NUM_OPERATORS).rev() {
            let mut modulation = 0.0f32;
            if let Some(c) = &cfg.custom {
                // Any operator into any other: a later one's output of this sample, an earlier
                // one's of the last (the order the fixed algorithms run in, 6 down to 1).
                for m in (0..NUM_OPERATORS).filter(|m| *m != op) {
                    modulation += c.amount[op][m] * self.last_out[m];
                }
            } else {
                for m in 0..NUM_OPERATORS {
                    if a.modulators[op] & (1 << m) != 0 {
                        modulation += self.last_out[m];
                    }
                }
            }
            let fb = if let Some(c) = &cfg.custom {
                c.feedback[op]
            } else if op == a.feedback_op {
                if t.feedback != 0.0 {
                    (cfg.feedback + t.feedback.round() as i32).clamp(0, 7)
                } else {
                    cfg.feedback
                }
            } else {
                0
            };
            // An operator's own feedback, wherever it sits in the algorithm.
            let fb = fb.max(cfg.op[op].feedback);
            let mut attenuation = self.envelopes[op].tick();
            if cfg.op[op].muted {
                // Silenced, its envelope still running so the voice ends when it would have.
                self.last_out[op] = 0.0;
                continue;
            }
            // Brightness opens the modulators (an operator that reaches no output) and leaves a
            // silent one silent.
            if brightness != 0 && attenuation < LOG_MAX && carriers & (1 << op) == 0 {
                attenuation = (attenuation + brightness).max(0);
            }
            if t.level_db[op] != 0.0 && attenuation < LOG_MAX {
                let units = (f64::from(t.level_db[op]) / DB_PER_OCTAVE * 256.0).round() as i32;
                attenuation = (attenuation - units).clamp(0, LOG_MAX);
            }
            // The first LFO breathes the operator's level (down by up to twelve decibels).
            let ams = cfg.op[op].ams;
            if ams > 0 && attenuation < LOG_MAX {
                let amount = (lfo[0] * 0.5 + 0.5) * ams as f32 / 99.0;
                attenuation = (attenuation + (amount * 2.0 * 256.0).round() as i32).min(LOG_MAX);
            }
            self.last_out[op] =
                self.operators[op].process_wave(modulation, attenuation, fb, cfg.op[op].wave);
            if carriers & (1 << op) != 0 {
                let heard = match &cfg.custom {
                    Some(c) => self.last_out[op] * c.out[op],
                    None => self.last_out[op],
                };
                out += heard;
                if cfg.stereo {
                    side += heard * cfg.op[op].pan;
                }
            }
        }
        if lfos_used {
            for k in 0..2 {
                if mods.lfo[k].amp > 0.0 {
                    let g = 1.0 - mods.lfo[k].amp * (lfo[k] * 0.5 + 0.5);
                    out *= g;
                    side *= g;
                }
            }
        }
        if t.amp != 0.0 {
            out *= (1.0 + t.amp).max(0.0);
            side *= (1.0 + t.amp).max(0.0);
        }
        let f = &mods.filter;
        if f.mode != FilterMode::Off {
            let env = self
                .filter_env
                .tick(f.attack, f.decay, f.sustain, f.release, self.sr as f32);
            let octaves = f.env_octaves * env
                + f.key_tracking * (self.note + cfg.transpose - 60) as f32 / 12.0
                + f.velocity_octaves * (self.velocity as f32 / 127.0 - 0.5) * 2.0
                + f.wheel_octaves * ctl.wheel
                + lfo[0] * mods.lfo[0].cut
                + lfo[1] * mods.lfo[1].cut
                + t.cutoff;
            let cutoff = f.cutoff_hz * 2.0f32.powf(octaves);
            let resonance = if t.resonance != 0.0 {
                (f.resonance + t.resonance).clamp(0.0, 1.0)
            } else {
                f.resonance
            };
            if cfg.stereo {
                let (l, r) = (out - side, out + side);
                return (
                    self.filter
                        .process(l, f.mode, cutoff, resonance, self.sr as f32),
                    self.filter_r
                        .process(r, f.mode, cutoff, resonance, self.sr as f32),
                );
            }
            out = self
                .filter
                .process(out, f.mode, cutoff, resonance, self.sr as f32);
        }
        if cfg.stereo {
            (out - side, out + side)
        } else {
            (out, out)
        }
    }
}

/// What the stealing policy asks of a voice.
#[derive(Clone, Copy, Debug, Default)]
pub struct VoiceSnapshot {
    pub sounding: bool,
    pub held: bool,
    pub age: i64,
    /// Attenuation: bigger is quieter.
    pub quietness: i32,
}

/// Which voice to take when all are busy: an idle one, then the quietest released one, then the
/// oldest released one, and only then the oldest held one. `None` for no voices.
pub fn choose_voice_to_steal(voices: &[VoiceSnapshot]) -> Option<usize> {
    if let Some(i) = voices.iter().position(|v| !v.sounding) {
        return Some(i);
    }
    let mut best: Option<usize> = None;
    for (i, v) in voices.iter().enumerate().filter(|(_, v)| !v.held) {
        let better = match best {
            None => true,
            Some(b) => {
                let o = &voices[b];
                if v.quietness != o.quietness {
                    v.quietness > o.quietness
                } else {
                    v.age < o.age
                }
            }
        };
        if better {
            best = Some(i);
        }
    }
    if best.is_some() {
        return best;
    }
    for (i, v) in voices.iter().enumerate() {
        if best.is_none_or(|b| v.age < voices[b].age) {
            best = Some(i);
        }
    }
    best
}
