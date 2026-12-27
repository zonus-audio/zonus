//! The four-rate / four-level envelope generator and the two things that bend it: how hard the key
//! was hit and where on the keyboard it was. Ported from `devices/src/dsp/FmEnvelope.h`.
//!
//! Its output is attenuation in the log domain (0 full scale, `LOG_MAX` silence), so an operator
//! adds it to its sine with no conversion. A decay is a straight line in dB and an attack
//! decelerates; they are different code on purpose.

use super::core::{LOG_MAX, LOG_ONE};

/// Decibels in one octave.
const DB_PER_OCTAVE: f64 = 6.020599913279624;

/// How long a full sweep takes at `rate` (0..99), seconds: a few milliseconds at 99, tens of seconds
/// at 0, exponential between.
pub fn full_sweep_seconds(rate: i32) -> f64 {
    const FASTEST: f64 = 0.006;
    const SLOWEST: f64 = 40.0;
    let r = f64::from(rate.clamp(0, 99)) / 99.0;
    SLOWEST * (FASTEST / SLOWEST).powf(r)
}

/// Key rate scaling 0..7 as a multiplier on an envelope's speed.
pub fn rate_scaling_factor(midi_note: i32, scaling: i32) -> f64 {
    let octaves_above_middle = (f64::from(midi_note) - 60.0) / 12.0;
    let per_octave = f64::from(scaling.clamp(0, 7)) / 7.0 * (2.0 / 3.0);
    2.0f64.powf(octaves_above_middle * per_octave)
}

/// The four curve shapes either side of the break point, in the DX7's order. Appended to, never
/// reordered: a patch stores the index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScalingCurve {
    #[default]
    NegLinear = 0,
    NegExponential,
    PosExponential,
    PosLinear,
}

impl ScalingCurve {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::NegExponential,
            2 => Self::PosExponential,
            3 => Self::PosLinear,
            _ => Self::NegLinear,
        }
    }
}

/// Key level scaling as a signed offset in level units (0..99).
pub fn level_scaling_offset(
    midi_note: i32,
    break_point: i32,
    left_depth: i32,
    right_depth: i32,
    left_curve: ScalingCurve,
    right_curve: ScalingCurve,
) -> f64 {
    let distance = midi_note - break_point;
    if distance == 0 {
        return 0.0;
    }
    let below = distance < 0;
    let depth = (if below { left_depth } else { right_depth }).clamp(0, 99);
    let curve = if below { left_curve } else { right_curve };
    if depth == 0 {
        return 0.0;
    }
    let octaves = (f64::from(distance.abs()) / 12.0).min(4.0);
    let amount = match curve {
        ScalingCurve::NegLinear | ScalingCurve::PosLinear => octaves / 4.0,
        ScalingCurve::NegExponential | ScalingCurve::PosExponential => {
            ((octaves / 4.0 * 2.0).exp() - 1.0) / (2.0f64.exp() - 1.0)
        }
    };
    let positive = matches!(
        curve,
        ScalingCurve::PosLinear | ScalingCurve::PosExponential
    );
    (if positive { 1.0 } else { -1.0 }) * amount * f64::from(depth)
}

/// Velocity sensitivity 0..7 as attenuation to add, Q8 log units.
pub fn velocity_attenuation(velocity: i32, sensitivity: i32) -> i32 {
    let s = sensitivity.clamp(0, 7);
    if s == 0 {
        return 0;
    }
    let v = f64::from(velocity.clamp(1, 127)) / 127.0;
    let db = (1.0 - v) * 30.0 * (f64::from(s) / 7.0);
    (db / DB_PER_OCTAVE * f64::from(LOG_ONE)).round() as i32
}

/// A 0..99 level as log-domain attenuation: a decibel taper reaching zero at 99 and silence at 0.
/// The operator's LEVEL dial and an envelope stage's level share it.
pub fn attenuation_for_level(level: i32) -> i32 {
    let l = level.clamp(0, 99);
    if l <= 0 {
        return LOG_MAX;
    }
    let floor_db = 14.0 * DB_PER_OCTAVE;
    let t = 1.0 - f64::from(l) / 99.0;
    let db = t.powf(1.6) * (floor_db - 1.0);
    (db / DB_PER_OCTAVE * f64::from(LOG_ONE)).round() as i32
}

#[derive(Clone, Copy, Debug)]
pub struct EnvelopeParams {
    pub rate: [i32; 4],
    pub level: [i32; 4],
    /// Each stage's time as a multiple of what its rate says: the device's attack and release
    /// for all operators (stages 1 and 4). 1 changes nothing, to the bit.
    pub time: [f64; 4],
}

impl Default for EnvelopeParams {
    fn default() -> Self {
        Self {
            rate: [99; 4],
            level: [99, 99, 99, 0],
            time: [1.0; 4],
        }
    }
}

impl EnvelopeParams {
    /// How long a full sweep of stage `s` takes, seconds, before key rate scaling.
    pub fn sweep_seconds(&self, s: usize) -> f64 {
        full_sweep_seconds(self.rate[s]) * self.time[s]
    }
}

#[derive(Clone)]
pub struct Envelope {
    params: EnvelopeParams,
    ceiling: i32,
    speed: f64,
    sr: f64,
    attenuation: f64,
    target: f64,
    step: f64,
    arrival_window: f64,
    attack_coefficient: f64,
    stage: i32,
    running: bool,
}

impl Default for Envelope {
    fn default() -> Self {
        Self {
            params: EnvelopeParams::default(),
            ceiling: 0,
            speed: 1.0,
            sr: 44100.0,
            attenuation: f64::from(LOG_MAX),
            target: f64::from(LOG_MAX),
            step: 1.0,
            arrival_window: 1.0,
            attack_coefficient: 0.1,
            stage: 0,
            running: false,
        }
    }
}

impl Envelope {
    /// `output_level_attenuation` is where the operator's dial and key scaling put the ceiling.
    pub fn configure(
        &mut self,
        p: &EnvelopeParams,
        output_level_attenuation: i32,
        rate_multiplier: f64,
        sample_rate: f64,
    ) {
        self.params = *p;
        self.ceiling = output_level_attenuation.clamp(0, LOG_MAX);
        self.speed = if rate_multiplier > 0.0 {
            rate_multiplier
        } else {
            1.0
        };
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            44100.0
        };
    }

    pub fn key_on(&mut self) {
        self.stage = 0;
        self.running = true;
        self.enter_stage();
    }

    pub fn key_off(&mut self) {
        if !self.running {
            return;
        }
        self.stage = 3;
        self.enter_stage();
    }

    pub fn is_active(&self) -> bool {
        self.running
    }

    /// One sample of attenuation; the envelope advances.
    pub fn tick(&mut self) -> i32 {
        if !self.running {
            return LOG_MAX;
        }
        // This domain is ATTENUATION: a falling number is getting louder, and that decelerates.
        if self.attenuation > self.target {
            self.attenuation -= (self.attenuation - self.target) * self.attack_coefficient;
        } else if self.attenuation < self.target {
            self.attenuation += self.step;
        }
        if (self.attenuation - self.target).abs() <= self.arrival_window {
            self.attenuation = self.target;
            if self.stage < 2 {
                self.stage += 1;
                self.enter_stage();
            } else if self.stage == 3 && self.attenuation >= f64::from(LOG_MAX) - 0.5 {
                self.running = false;
            }
        }
        (self.attenuation.round() as i32).clamp(0, LOG_MAX)
    }

    /// Where the envelope is, without advancing it.
    pub fn current(&self) -> i32 {
        (self.attenuation.round() as i32).clamp(0, LOG_MAX)
    }

    fn attenuation_for_stage_level(&self, level: i32) -> i32 {
        let l = level.clamp(0, 99);
        if l <= 0 {
            return LOG_MAX;
        }
        (attenuation_for_level(l) + self.ceiling).clamp(0, LOG_MAX)
    }

    fn enter_stage(&mut self) {
        let s = self.stage.clamp(0, 3) as usize;
        self.target = f64::from(self.attenuation_for_stage_level(self.params.level[s]));
        let seconds = (self.params.sweep_seconds(s) / self.speed).max(1.0e-4);
        let samples = (seconds * self.sr).max(1.0);
        self.step = f64::from(LOG_MAX) / samples;
        self.arrival_window = self.step.max(1.0);
        // Derived so the attack crosses the whole range in the time the rate dial says.
        self.attack_coefficient =
            ((f64::from(LOG_MAX) / self.arrival_window).max(2.0).ln() / samples).clamp(1.0e-9, 0.5);
        // Nothing is reset: a re-triggered envelope attacks from where it is, so a fast repeated
        // note does not click.
    }
}

/// How long the whole shape takes, for an editor to frame it by.
pub fn envelope_span_seconds(p: &EnvelopeParams, rate_multiplier: f64) -> f64 {
    let speed = if rate_multiplier > 0.0 {
        rate_multiplier
    } else {
        1.0
    };
    let mut total = 0.0;
    let mut from = 0;
    for i in 0..4 {
        let to = p.level[i].clamp(0, 99);
        total += p.sweep_seconds(i) / speed * (f64::from((to - from).abs()) / 99.0);
        from = to;
    }
    total.clamp(0.1, 10.0)
}

/// The envelope's own output over time, for drawing: the real generator run at a coarse rate.
pub fn trace_envelope(
    p: &EnvelopeParams,
    ceiling: i32,
    rate_multiplier: f64,
    points: usize,
    release_after: f64,
    seconds: f64,
) -> Vec<i32> {
    if points <= 1 || seconds <= 0.0 {
        return Vec::new();
    }
    let mut e = Envelope::default();
    e.configure(p, ceiling, rate_multiplier, points as f64 / seconds);
    e.key_on();
    let release_point = (release_after * points as f64) as usize;
    (0..points)
        .map(|i| {
            if i == release_point {
                e.key_off();
            }
            e.tick()
        })
        .collect()
}
