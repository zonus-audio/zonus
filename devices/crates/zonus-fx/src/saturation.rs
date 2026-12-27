//! A saturator's memoryless shapes, the drive into them with an automatic level match, and a DC
//! blocker on the wet; and a bit crusher (word length and sample-rate reduction). Ported from
//! `devices/src/device/SaturationDevice.cpp` (whose oversampling is
//! `iir_oversampler` in the Rust device; these blocks run at whatever rate they are given) and
//! `BitCrusherDevice.cpp`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Character {
    Tape,
    Tube,
    Overdrive,
    Diode,
    Distortion,
    Fuzz,
    Fold,
}

impl Character {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Character::Tube,
            2 => Character::Overdrive,
            3 => Character::Diode,
            4 => Character::Distortion,
            5 => Character::Fuzz,
            6 => Character::Fold,
            _ => Character::Tape,
        }
    }
}

const FOLD_LIMIT: f32 = 4.0 * std::f32::consts::PI;
/// The level the automatic gain matches at.
pub const AUTO_GAIN_REFERENCE: f32 = 0.3;

fn shape_of(c: Character, x: f32) -> f32 {
    match c {
        Character::Overdrive => {
            let a = x.abs();
            if a <= 0.5 {
                x
            } else {
                zonus_dsp::contract::mul_add(0.5, 1.0 - (-2.0 * (a - 0.5)).exp(), 0.5).copysign(x)
            }
        }
        Character::Distortion => x.clamp(-1.0, 1.0),
        Character::Fuzz => x.clamp(-0.55, 1.0),
        Character::Tube => {
            if x >= 0.0 {
                x.tanh()
            } else {
                (x * 1.7).tanh() / 1.7
            }
        }
        Character::Diode => x / (1.0 + x.abs().powf(4.0)).powf(0.25),
        Character::Fold => x.clamp(-FOLD_LIMIT, FOLD_LIMIT).sin(),
        Character::Tape => x.tanh(),
    }
}

/// The shape through the origin whatever the bias: its value at the bias taken away.
pub fn saturate(c: Character, x: f32, bias: f32) -> f32 {
    shape_of(c, x + bias) - shape_of(c, bias)
}

/// What brings the shaped reference level back to the reference.
pub fn compensation(c: Character, drive: f32, bias: f32) -> f32 {
    let shaped = saturate(c, AUTO_GAIN_REFERENCE * drive, bias);
    if shaped.abs() > 1.0e-6 {
        AUTO_GAIN_REFERENCE / shaped.abs()
    } else {
        1.0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub character: Character,
    /// Linear drive into the shape.
    pub drive: f32,
    pub bias: f32,
    pub mix: f32,
    pub dry_coeff: f32,
    /// Linear gain after.
    pub output: f32,
    pub auto_gain: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            character: Character::Tape,
            drive: 2.0,
            bias: 0.0,
            mix: 1.0,
            dry_coeff: 0.0,
            output: 1.0,
            auto_gain: true,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Saturator {
    dc_pole: f32,
    prev_in: [f32; 2],
    prev_out: [f32; 2],
}

impl Saturator {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.dc_pole = 1.0 - (std::f64::consts::TAU * 5.0 / sample_rate.max(1.0)) as f32;
        self.prev_in = [0.0; 2];
        self.prev_out = [0.0; 2];
    }

    /// One sample of a stereo pair, in place; `comp` from `compensation` (1 without auto gain),
    /// worked out once per block as the device does.
    pub fn process_frame(&mut self, io: &mut [f32; 2], s: &Settings, comp: f32) {
        for ch in 0..2 {
            let dry = io[ch];
            let shaped = saturate(s.character, dry * s.drive, s.bias) * comp;
            let blocked = shaped - self.prev_in[ch] + self.dc_pole * self.prev_out[ch];
            self.prev_in[ch] = shaped;
            self.prev_out[ch] = blocked;
            io[ch] = (blocked * s.mix + dry * s.dry_coeff) * s.output;
        }
    }
}

const MIN_BITS: f32 = 1.0;
const MAX_BITS: f32 = 16.0;

pub fn bit_crush(x: f32, bits: f32) -> f32 {
    let levels = 2.0f32.powf(bits.clamp(MIN_BITS, MAX_BITS) - 1.0);
    (x * levels).round() / levels
}

/// How many input samples one captured sample is held for (C++ `holdLengthSamples`): 1 when the
/// rate is at or above the host's, which turns rate reduction off.
pub fn hold_length(rate_hz: f32, sample_rate: f64) -> f32 {
    if sample_rate <= 0.0 || rate_hz <= 0.0 {
        1.0
    } else {
        ((sample_rate / f64::from(rate_hz)) as f32).max(1.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CrushSettings {
    pub bits: f32,
    pub rate_hz: f32,
    pub mix: f32,
    pub dry_coeff: f32,
    pub output: f32,
}

#[derive(Clone, Debug)]
pub struct Crusher {
    sr: f64,
    phase: [f32; 2],
    held: [f32; 2],
}

impl Default for Crusher {
    fn default() -> Self {
        Self {
            sr: 48000.0,
            phase: [1.0; 2],
            held: [0.0; 2],
        }
    }
}

impl Crusher {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = sample_rate;
        self.phase = [1.0; 2];
        self.held = [0.0; 2];
    }

    fn hold_length(&self, rate_hz: f32) -> f32 {
        hold_length(rate_hz, self.sr)
    }

    pub fn process_frame(&mut self, io: &mut [f32; 2], s: &CrushSettings) {
        let step = 1.0 / self.hold_length(s.rate_hz);
        for ch in 0..2 {
            let dry = io[ch];
            self.phase[ch] += step;
            if self.phase[ch] >= 1.0 {
                self.phase[ch] -= self.phase[ch].floor();
                self.held[ch] = bit_crush(dry, s.bits);
            }
            // Fused as clang fuses the C++ device's expression.
            io[ch] =
                zonus_dsp::contract::mul_add(self.held[ch], s.mix, dry * s.dry_coeff) * s.output;
        }
    }
}
