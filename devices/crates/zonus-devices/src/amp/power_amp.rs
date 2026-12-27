//! The half of a guitar amplifier that is not the preamp (C++ `PowerAmp.h`): a long-tailed-pair
//! phase inverter, a push-pull output pair, the speaker it drives and the output transformer,
//! with the negative feedback loop around all of them.
//!
//! - Push-pull: the two tubes' even products cancel, so it adds odd harmonics where the preamp's
//!   single triodes add even ones.
//! - The output transformer is a band around the clipper (30 Hz to 9 kHz).
//! - PRESENCE low-passes the feedback, so the top end is corrected less and breaks up sooner;
//!   RESONANCE takes the lows out of it the same way, its corner following the speaker, so the
//!   speaker's own bass resonance (`SpeakerDivider`, inside the loop) comes through.
//! - The feedback is computable with one sample of delay at the oversampled rate.
//!
//! Class A: the C++ arithmetic in `f32`, the multiply-adds clang fused (read off the reference's
//! disassembly of `PowerAmp::process` and `PowerAmp::set`) written as `mul_add`.

use zonus_dsp::contract::mul_add as fma;

use super::triode_stage::{high_pass_alpha, low_state, one_pole};
use crate::speaker_load::{SpeakerDivider, SpeakerLoad};

/// The forward gain around which the feedback closes: a loop gain near 2, about 9 dB of feedback.
const PHASE_INVERTER_GAIN: f32 = 5.0;
const POWER_DRIVE: f32 = 1.0;
/// The default feedback factor.
pub const FEEDBACK: f32 = 0.25;

#[derive(Clone, Debug)]
pub struct PowerAmp {
    sr: f64,
    push: f32,
    pres: f32,
    reso: f32,
    beta: f32,
    ot_low: f32,
    ot_high: f32,
    fb_low: f32,
    fb_deep: f32,
    hp_state: f32,
    hp_prev: f32,
    lp_state: f32,
    fb_state: f32,
    fb_deep_state: f32,
    fed: f32,
    last_speaker_hz: f32,
    divider: SpeakerDivider,
}

impl Default for PowerAmp {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            push: 1.0,
            pres: 0.0,
            reso: 0.0,
            beta: 0.25,
            ot_low: 0.99,
            ot_high: 0.5,
            fb_low: 0.1,
            fb_deep: 0.02,
            hp_state: 0.0,
            hp_prev: 0.0,
            lp_state: 0.0,
            fb_state: 0.0,
            fb_deep_state: 0.0,
            fed: 0.0,
            last_speaker_hz: -1.0,
            divider: SpeakerDivider::default(),
        }
    }
}

impl PowerAmp {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = sample_rate.max(1000.0);
        // The output transformer's band, and the presence corner.
        self.ot_low = high_pass_alpha(self.sr, 30.0);
        self.ot_high = one_pole(self.sr, 9000.0);
        self.fb_low = one_pole(self.sr, 700.0);
        self.divider.prepare(self.sr);
        // The divider was just reset: the next `set` rebuilds it.
        self.last_speaker_hz = -1.0;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.hp_state = 0.0;
        self.hp_prev = 0.0;
        self.lp_state = 0.0;
        self.fb_state = 0.0;
        self.fb_deep_state = 0.0;
        self.fed = 0.0;
        self.divider.reset();
    }

    /// `drive` (the master volume, an attenuator), `presence` and `resonance` 0..1; the speaker's
    /// resonance in Hz; `feedback` the loop's factor ([`FEEDBACK`] in the amp).
    pub fn set(
        &mut self,
        drive: f32,
        presence: f32,
        resonance: f32,
        speaker_hz: f32,
        feedback: f32,
    ) {
        self.push = drive.max(0.0);
        self.pres = presence.clamp(0.0, 1.0);
        self.reso = resonance.clamp(0.0, 1.0);
        self.beta = feedback.max(0.0);
        if speaker_hz != self.last_speaker_hz {
            self.last_speaker_hz = speaker_hz;
            // The resonance control's corner follows the speaker.
            let hz = speaker_hz.clamp(30.0, 300.0);
            self.fb_deep = one_pole(self.sr, hz);
            let load = SpeakerLoad {
                fs: f64::from(hz),
                ..SpeakerLoad::default()
            };
            // A pentode stage's own output impedance: the loop is what damps it.
            self.divider.set(load, 0.5);
        }
    }

    pub fn process(&mut self, x: f32) -> f32 {
        // The feedback the loop sees: PRESENCE takes the top out of it, RESONANCE the bottom.
        low_state(&mut self.fb_state, self.fed, self.fb_low);
        let after_presence = fma(self.pres, self.fb_state, self.fed * (1.0 - self.pres));
        low_state(&mut self.fb_deep_state, after_presence, self.fb_deep);
        let fb = fma(-self.reso, self.fb_deep_state, after_presence);

        // The phase inverter: the master attenuates the signal, not the loop.
        let pi = soft_limit(
            fma(x, self.push, -(fb * self.beta)) * PHASE_INVERTER_GAIN,
            1.6,
        );
        // The push-pull pair, into the speaker, through the output transformer.
        let clipped = pentode(pi * POWER_DRIVE);
        let driven = self.divider.process(clipped);
        let hp = self.ot_low * (self.hp_state + driven - self.hp_prev);
        self.hp_prev = driven;
        self.hp_state = hp;
        low_state(&mut self.lp_state, hp, self.ot_high);
        self.fed = self.lp_state;
        self.lp_state
    }

    /// What the speaker load is doing to the response, for the editor to draw.
    pub fn load(&self) -> &SpeakerDivider {
        &self.divider
    }
}

fn soft_limit(v: f32, k: f32) -> f32 {
    k * (v / k).tanh()
}

/// The output stage's static curve: symmetric, harder than a triode's knee.
pub fn pentode(v: f32) -> f32 {
    let a = v.abs();
    let y = if a < 1.0 {
        a - a * a * a / 3.0
    } else {
        2.0 / 3.0
    };
    y.copysign(v) * 1.5
}
