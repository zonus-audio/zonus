//! A rotary speaker: a crossover into a horn and a drum, each a short delay a rotor sweeps (the
//! Doppler) and a gain it swings (the beam), heard by two microphones up to half a turn apart, the
//! rotors ramping between their slow and fast speeds. The C++ `RotaryDevice`'s arithmetic, six
//! expressions written with [`fma`] where the null showed clang fuses them (found by testing
//! variants against the C++ output, not by disassembly: only the ramps' fusing is proved, the rest
//! sit under the crossover's floor); its crossover is `zonus-dsp`'s Linkwitz-Riley,
//! written from the published state-variable form where the C++ calls a library's (the crossover
//! and the multiband devices hold the two to -116 dBFS), so the block is class B by the rule. The
//! `rotary` device is this block; FM Six's rack uses it too.

use zonus_dsp::contract::mul_add as fma;
use zonus_dsp::crossover::LinkwitzRiley4;
use zonus_dsp::delay_line::FractionalDelayLine;

const HORN_BASE_MS: f32 = 3.0;
const HORN_SWING_MS: f32 = 1.6;
const DRUM_BASE_MS: f32 = 4.0;
const DRUM_SWING_MS: f32 = 0.9;
const HORN_AM: f32 = 0.45;
const DRUM_AM: f32 = 0.25;
pub const HORN_HZ: [f32; 3] = [0.0, 0.80, 6.80];
pub const DRUM_HZ: [f32; 3] = [0.0, 0.65, 5.70];

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// 0 stop, 1 slow, 2 fast.
    pub speed: usize,
    /// Seconds the horn and the drum take to change speed.
    pub horn_ramp: f32,
    pub drum_ramp: f32,
    pub crossover_hz: f32,
    /// 0..1: the Doppler's depth.
    pub doppler: f32,
    /// -1 drum only .. 1 horn only.
    pub balance: f32,
    /// 0..1: the microphones' angle apart, half a turn at 1.
    pub width: f32,
    pub mix: f32,
    pub dry_coeff: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Rotary {
    sr: f64,
    split: [LinkwitzRiley4; 2],
    crossover_hz: f32,
    horn: FractionalDelayLine,
    drum: FractionalDelayLine,
    horn_phase: f64,
    drum_phase: f64,
    horn_rate: f32,
    drum_rate: f32,
}

impl Rotary {
    pub fn prepare(&mut self, sample_rate: f64, speed: usize) {
        self.sr = sample_rate;
        self.crossover_hz = -1.0;
        for s in &mut self.split {
            s.reset();
        }
        let lines = |ms: f32| (f64::from(ms) * 0.001 * sample_rate).ceil() as usize + 4;
        self.horn.prepare(2, lines(HORN_BASE_MS + HORN_SWING_MS));
        self.drum.prepare(2, lines(DRUM_BASE_MS + DRUM_SWING_MS));
        self.horn_phase = 0.0;
        self.drum_phase = 0.5;
        self.start_at(speed);
    }

    /// Both rotors at `speed`'s rates already (0 stop, 1 slow, 2 fast), as the C++ `prepareToPlay`
    /// starts them from the switch it reads then.
    pub fn start_at(&mut self, speed: usize) {
        self.horn_rate = HORN_HZ[speed.min(2)];
        self.drum_rate = DRUM_HZ[speed.min(2)];
    }

    // 1.4142 is the C++ device's constant, not SQRT_2: the same number keeps the two the same.
    #[allow(clippy::approx_constant)]
    pub fn process_frame(&mut self, io: &mut [f32; 2], s: &Settings) {
        // The C++ works the crossover, the ramps' coefficients and the gains out once a block from
        // values that hold for the block; per frame here they come out the same.
        let hz = s.crossover_hz.clamp(100.0, (self.sr * 0.45) as f32);
        if hz != self.crossover_hz {
            self.crossover_hz = hz;
            for x in &mut self.split {
                x.set(self.sr, f64::from(hz));
            }
        }
        let coef = |seconds: f32| (-1.0 / (f64::from(seconds.max(0.01)) * self.sr)).exp() as f32;
        let (ht, dt) = (HORN_HZ[s.speed.min(2)], DRUM_HZ[s.speed.min(2)]);
        self.horn_rate = fma(self.horn_rate - ht, coef(s.horn_ramp), ht);
        self.drum_rate = fma(self.drum_rate - dt, coef(s.drum_ramp), dt);
        let bal = s.balance.clamp(-1.0, 1.0);
        let horn_gain = fma(bal, 0.5, 0.5).clamp(0.0, 1.0).sqrt() * 1.4142;
        let drum_gain = fma(-bal, 0.5, 0.5).clamp(0.0, 1.0).sqrt() * 1.4142;
        let mic_offset = 0.5 * f64::from(s.width.clamp(0.0, 1.0));
        let dop = s.doppler.clamp(0.0, 1.0);
        let to = self.sr as f32 * 0.001;
        let (in_l, in_r) = (io[0], io[1]);
        let (low_l, high_l) = self.split[0].process(in_l);
        let (low_r, high_r) = self.split[1].process(in_r);
        self.horn.write(0, high_l);
        self.horn.write(1, high_r);
        self.drum.write(0, low_l);
        self.drum.write(1, low_r);
        let mut out = [0.0f32; 2];
        for (mic, o) in out.iter_mut().enumerate() {
            let off = if mic == 1 { mic_offset } else { 0.0 };
            let hc = ((self.horn_phase + off) * std::f64::consts::TAU).cos() as f32;
            let dc = ((-self.drum_phase + off) * std::f64::consts::TAU).cos() as f32;
            let h = self.horn.read(
                mic,
                (fma(dop * HORN_SWING_MS, hc, HORN_BASE_MS) * to).max(0.0),
            );
            let d = self.drum.read(
                mic,
                (fma(dop * DRUM_SWING_MS, dc, DRUM_BASE_MS) * to).max(0.0),
            );
            let hg = fma(HORN_AM, hc, 1.0);
            let dg = fma(DRUM_AM, dc, 1.0);
            *o = fma(h * hg, horn_gain, d * dg * drum_gain);
        }
        io[0] = fma(in_l, s.dry_coeff, out[0] * s.mix);
        io[1] = fma(in_r, s.dry_coeff, out[1] * s.mix);
        self.horn_phase += f64::from(self.horn_rate) / self.sr;
        self.drum_phase += f64::from(self.drum_rate) / self.sr;
        if self.horn_phase >= 1.0 {
            self.horn_phase -= 1.0;
        }
        if self.drum_phase >= 1.0 {
            self.drum_phase -= 1.0;
        }
    }

    /// Where the horn points now, in turns (0..1): what the editor spins (C++ `hornAngle`).
    pub fn horn_angle(&self) -> f32 {
        self.horn_phase as f32
    }

    /// Where the drum points now, in turns; it turns the other way (C++ `drumAngle`).
    pub fn drum_angle(&self) -> f32 {
        self.drum_phase as f32
    }

    /// How fast the horn turns now, Hz; between the two speeds mid-ramp (C++ `hornRateHz`).
    pub fn horn_rate_hz(&self) -> f32 {
        self.horn_rate
    }

    /// How fast the drum turns now, Hz (C++ `drumRateHz`).
    pub fn drum_rate_hz(&self) -> f32 {
        self.drum_rate
    }
}
