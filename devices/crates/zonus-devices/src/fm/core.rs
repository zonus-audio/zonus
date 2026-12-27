//! The arithmetic a six-operator FM engine is built out of, in the shape of the DX7's OPS chip:
//! a log-sine table of 1024 entries for a quarter period, an exponential table, an envelope that is
//! added in the logarithmic domain, and a feedback path with an averaged "anti-hunting" tap.
//!
//! Ported from `devices/src/dsp/FmCore.{h,cpp}` operation for operation, because the null test holds
//! the Rust voice to the C++ one: where the C++ rounds a `double` to an `int`, so does this. Only the
//! shape of the chip is claimed, not bit-exactness with one (see the C++ header for what each table
//! is measured against).

use std::sync::OnceLock;

/// Phase steps in a quarter of the sine, and in the whole cycle.
pub const SINE_QUARTER: usize = 1024;
pub const SINE_STEPS: usize = SINE_QUARTER * 4;
pub const PHASE_BITS: u32 = 32;
const TWO_PI: f64 = std::f64::consts::TAU;

/// Log-domain units per octave: the envelope's Q8 format, linear gain `2^(v/256)`.
pub const LOG_ONE: i32 = 256;
/// Silence: fourteen octaves down.
pub const LOG_MAX: i32 = 14 * LOG_ONE;

pub const NUM_OPERATORS: usize = 6;
pub const NUM_ALGORITHMS: usize = 32;

/// The two tables, built once.
pub struct Tables {
    log_sin: [u16; SINE_QUARTER],
    exp2: [u16; 1024],
}

impl Tables {
    fn build() -> Self {
        let mut log_sin = [0u16; SINE_QUARTER];
        for (i, slot) in log_sin.iter_mut().enumerate() {
            let s = ((i as f64 + 0.5) / SINE_QUARTER as f64 * (TWO_PI / 4.0)).sin();
            let att = -s.log2() * f64::from(LOG_ONE);
            *slot = att.min(f64::from(LOG_MAX)).round() as i64 as u16;
        }
        let mut exp2 = [0u16; 1024];
        for (i, slot) in exp2.iter_mut().enumerate() {
            *slot = (2.0f64.powf(-(i as f64) / 1024.0) * 32768.0).round() as i64 as u16;
        }
        Self { log_sin, exp2 }
    }

    pub fn get() -> &'static Tables {
        static T: OnceLock<Tables> = OnceLock::new();
        T.get_or_init(Tables::build)
    }

    /// `-log2(sin(phase))` in Q8 for a phase of the 4096-step cycle, and whether the quadrant makes
    /// the sine negative.
    pub fn sine_attenuation(&self, phase4096: i32) -> (u16, bool) {
        let p = (phase4096 as usize) & (SINE_STEPS - 1);
        let negative = p & (SINE_STEPS / 2) != 0;
        let quarter = p & (SINE_QUARTER - 1);
        let mirrored = p & SINE_QUARTER != 0;
        let index = if mirrored {
            SINE_QUARTER - 1 - quarter
        } else {
            quarter
        };
        (self.log_sin[index], negative)
    }

    /// `2^(-att/256)`: an octave shift and a table lookup.
    pub fn from_log(&self, att: i32) -> f32 {
        if att >= LOG_MAX {
            return 0.0;
        }
        let att = att.max(0);
        let octave = att >> 8;
        let within = att & 0xff;
        let m = f32::from(self.exp2[(within * 4) as usize]) * (1.0 / 32768.0);
        m / (1i32 << octave) as f32
    }
}

/// One operator: a phase accumulator and its own last two outputs for feedback.
#[derive(Clone, Default)]
pub struct Operator {
    phase: u32,
    increment: u32,
    previous: [f32; 2],
    /// The noise wave's generator.
    noise: u32,
}

impl Operator {
    pub fn reset(&mut self) {
        self.phase = 0;
        self.previous = [0.0; 2];
    }

    /// Starts the noise wave's sequence at `seed`, so that two voices, or two operators of one, do
    /// not play the same noise (which would add up as one louder copy rather than as noise).
    pub fn seed_noise(&mut self, seed: u32) {
        self.noise = seed;
    }

    pub fn set_frequency(&mut self, hz: f64, sample_rate: f64) {
        let steps = hz / sample_rate * (1u64 << PHASE_BITS) as f64;
        self.increment = (steps as i64) as u32;
    }

    /// One sample. `modulation` is a phase offset in cycles, `attenuation` the level as log-domain
    /// attenuation added to the sine's own, `feedback` 0..7 (0 off).
    pub fn process(&mut self, modulation: f32, attenuation: i32, feedback: i32) -> f32 {
        self.process_wave(modulation, attenuation, feedback, 0)
    }

    /// `process`, with the operator's wave: 0 the sine, 1 its positive half (the negative half
    /// silent), 2 its absolute value, 3 the sine at double the phase; then the extended waves
    /// (FM Six 2): 4 the double sine in the first half of the cycle and silence after, 5 its absolute
    /// value, 6 the rising quarters of the sine's absolute value, 7 those at double the phase in the
    /// first half; 8 a saw, 9 a square and 10 a triangle (band-limited by polyBLEP at the operator's
    /// own frequency), 11 noise. Wave 0 is `process` exactly.
    pub fn process_wave(
        &mut self,
        modulation: f32,
        attenuation: i32,
        feedback: i32,
        wave: u8,
    ) -> f32 {
        let t = Tables::get();
        let mut fb = 0.0f32;
        if feedback > 0 {
            let averaged = 0.5 * (self.previous[0] + self.previous[1]);
            fb = averaged * (1i32 << feedback) as f32 * (1.0 / 128.0);
        }
        let offset = (f64::from(modulation + fb) * (1u64 << PHASE_BITS) as f64) as i64;
        let p = (i64::from(self.phase) + offset) as u32;
        let out = if wave >= 8 {
            self.shaped(p, attenuation, wave, t)
        } else {
            let first_half = p & 0x8000_0000 == 0;
            let rising = p & 0x4000_0000 == 0;
            let p2 = if matches!(wave, 3 | 4 | 5 | 7) {
                p << 1
            } else {
                p
            };
            // The extended waves that are silent in part of the cycle.
            let silent = match wave {
                4 | 5 => !first_half,
                6 => !rising,
                7 => !first_half || p2 & 0x4000_0000 != 0,
                _ => false,
            };
            if silent {
                0.0
            } else {
                let (sine, negative) = t.sine_attenuation((p2 >> (PHASE_BITS - 12)) as i32);
                let att = i32::from(sine) + attenuation;
                let out = t.from_log(att);
                if negative {
                    match wave {
                        1 => 0.0,
                        2 | 5 | 6 | 7 => out,
                        _ => -out,
                    }
                } else {
                    out
                }
            }
        };
        self.previous[1] = self.previous[0];
        self.previous[0] = out;
        self.phase = self.phase.wrapping_add(self.increment);
        out
    }
}

impl Operator {
    /// The waves that are not a sine: the shape at phase `p` times the level, the edges of the saw
    /// and the square rounded by polyBLEP over one sample of the operator's own frequency.
    fn shaped(&mut self, p: u32, attenuation: i32, wave: u8, t: &Tables) -> f32 {
        let level = t.from_log(attenuation);
        let x = p as f32 / 4_294_967_296.0;
        let dt = (self.increment as f32 / 4_294_967_296.0).max(1.0e-6);
        let blep = |t: f32| -> f32 {
            if t < dt {
                let u = t / dt;
                u + u - u * u - 1.0
            } else if t > 1.0 - dt {
                let u = (t - 1.0) / dt;
                u * u + u + u + 1.0
            } else {
                0.0
            }
        };
        let v = match wave {
            8 => 2.0 * x - 1.0 - blep(x),
            9 => {
                let sq = if x < 0.5 { 1.0 } else { -1.0 };
                sq + blep(x) - blep((x + 0.5).fract())
            }
            10 => 1.0 - 4.0 * (x - 0.5).abs(),
            _ => {
                self.noise = self
                    .noise
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223);
                (self.noise >> 8) as f32 / (1u32 << 23) as f32 - 1.0
            }
        };
        v * level
    }
}

/// One of the thirty-two algorithms: who modulates whom, who reaches the output, where the one
/// feedback loop is. Decoded from the routing the instrument prints on its panel.
#[derive(Clone, Copy)]
pub struct Algorithm {
    /// Per operator, a bitmask of the operators feeding its phase (bit 0 = OP1).
    pub modulators: [u8; 6],
    pub carriers: u8,
    pub feedback_op: usize,
}

const fn alg(modulators: [u8; 6], carriers: u8, feedback_op: usize) -> Algorithm {
    Algorithm {
        modulators,
        carriers,
        feedback_op,
    }
}

static ALGORITHMS: [Algorithm; NUM_ALGORITHMS] = [
    alg([0x02, 0x00, 0x08, 0x10, 0x20, 0x00], 0x05, 5), //  1
    alg([0x02, 0x00, 0x08, 0x10, 0x20, 0x00], 0x05, 1), //  2
    alg([0x02, 0x04, 0x00, 0x10, 0x20, 0x00], 0x09, 5), //  3
    alg([0x02, 0x04, 0x00, 0x10, 0x20, 0x00], 0x09, 3), //  4
    alg([0x02, 0x00, 0x08, 0x00, 0x20, 0x00], 0x15, 5), //  5
    alg([0x02, 0x00, 0x08, 0x00, 0x20, 0x00], 0x15, 4), //  6
    alg([0x02, 0x00, 0x18, 0x00, 0x20, 0x00], 0x05, 5), //  7
    alg([0x02, 0x00, 0x18, 0x00, 0x20, 0x00], 0x05, 3), //  8
    alg([0x02, 0x00, 0x18, 0x00, 0x20, 0x00], 0x05, 1), //  9
    alg([0x02, 0x04, 0x00, 0x30, 0x00, 0x00], 0x09, 2), // 10
    alg([0x02, 0x04, 0x00, 0x30, 0x00, 0x00], 0x09, 5), // 11
    alg([0x02, 0x00, 0x38, 0x00, 0x00, 0x00], 0x05, 1), // 12
    alg([0x02, 0x00, 0x38, 0x00, 0x00, 0x00], 0x05, 5), // 13
    alg([0x02, 0x00, 0x08, 0x30, 0x00, 0x00], 0x05, 5), // 14
    alg([0x02, 0x00, 0x08, 0x30, 0x00, 0x00], 0x05, 1), // 15
    alg([0x16, 0x00, 0x08, 0x00, 0x20, 0x00], 0x01, 5), // 16
    alg([0x16, 0x00, 0x08, 0x00, 0x20, 0x00], 0x01, 1), // 17
    alg([0x0e, 0x00, 0x00, 0x10, 0x20, 0x00], 0x01, 2), // 18
    alg([0x02, 0x04, 0x00, 0x20, 0x20, 0x00], 0x19, 5), // 19
    alg([0x04, 0x04, 0x00, 0x30, 0x00, 0x00], 0x0b, 2), // 20
    alg([0x04, 0x04, 0x00, 0x20, 0x20, 0x00], 0x1b, 2), // 21
    alg([0x02, 0x00, 0x20, 0x20, 0x20, 0x00], 0x1d, 5), // 22
    alg([0x00, 0x04, 0x00, 0x20, 0x20, 0x00], 0x1b, 5), // 23
    alg([0x00, 0x00, 0x20, 0x20, 0x20, 0x00], 0x1f, 5), // 24
    alg([0x00, 0x00, 0x00, 0x20, 0x20, 0x00], 0x1f, 5), // 25
    alg([0x00, 0x04, 0x00, 0x30, 0x00, 0x00], 0x0b, 5), // 26
    alg([0x00, 0x04, 0x00, 0x30, 0x00, 0x00], 0x0b, 2), // 27
    alg([0x02, 0x00, 0x08, 0x10, 0x00, 0x00], 0x25, 4), // 28
    alg([0x00, 0x00, 0x08, 0x00, 0x20, 0x00], 0x17, 5), // 29
    alg([0x00, 0x00, 0x08, 0x10, 0x00, 0x00], 0x27, 4), // 30
    alg([0x00, 0x00, 0x00, 0x00, 0x20, 0x00], 0x1f, 5), // 31
    alg([0x00, 0x00, 0x00, 0x00, 0x00, 0x00], 0x3f, 5), // 32
];

/// `algorithm(1)`..`algorithm(32)`, DX7 numbering; out of range clamps.
pub fn algorithm(one_based: i32) -> &'static Algorithm {
    let i = one_based.clamp(1, NUM_ALGORITHMS as i32) - 1;
    &ALGORITHMS[i as usize]
}

/// The DX7's frequency ratio for an operator in ratio mode: coarse 0 is one half, fine adds
/// hundredths, detune moves it a little either side.
pub fn ratio_for(coarse: i32, fine: i32, detune: i32) -> f64 {
    let base = if coarse == 0 { 0.5 } else { f64::from(coarse) };
    let with_fine = base * (1.0 + f64::from(fine) / 100.0);
    let cents = f64::from(detune - 7) * 2.7;
    with_fine * 2.0f64.powf(cents / 1200.0)
}

/// Where each operator sits when the algorithm is drawn: column and row, row 0 at the bottom with
/// the carriers. Derived from the same table the audio renders from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    pub column: i32,
    pub row: i32,
}

pub fn algorithm_layout(one_based: i32) -> [Placement; NUM_OPERATORS] {
    let a = algorithm(one_based);
    let mut row = [-1i32; NUM_OPERATORS];
    for (i, r) in row.iter_mut().enumerate() {
        if a.carriers & (1 << i) != 0 {
            *r = 0;
        }
    }
    for _ in 0..NUM_OPERATORS {
        for op in 0..NUM_OPERATORS {
            for m in 0..NUM_OPERATORS {
                if a.modulators[op] & (1 << m) != 0 && row[op] >= 0 {
                    row[m] = row[m].max(row[op] + 1);
                }
            }
        }
    }
    // An operator that reaches nothing is put on the top row rather than dropped, so a table edit
    // that made one shows as a box instead of a missing one.
    let highest = row.iter().copied().max().unwrap_or(0).max(0);
    for r in row.iter_mut() {
        if *r < 0 {
            *r = highest + 1;
        }
    }
    let mut next_column = [0i32; NUM_OPERATORS + 2];
    let mut out = [Placement::default(); NUM_OPERATORS];
    for i in 0..NUM_OPERATORS {
        let r = row[i];
        out[i].row = r;
        let slot = (r as usize).min(NUM_OPERATORS + 1);
        out[i].column = next_column[slot];
        next_column[slot] += 1;
    }
    out
}
