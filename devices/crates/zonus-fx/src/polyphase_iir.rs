//! The polyphase IIR half-band filter: two branches of first-order allpass sections, written from
//! the published algorithm (R. A. Valenzuela and A. G. Constantinides, "Digital signal processing
//! schemes for efficient interpolation and decimation", IEE Proceedings G 130(6), 1983; also
//! fred harris, *Multirate Signal Processing for Communication Systems*, ch. 10, and the elliptic
//! half-band design by allpass sections in M. Lutovac, D. Tosic and B. Evans, *Filter Design for
//! Signal Processing*, ch. 16).
//!
//! The half-band low pass at the higher rate is
//!
//! ```text
//! H(z) = 1/2 [ A0(z^2) + z^-1 A1(z^2) ],   Ai(z^2) = prod_k (a_k + z^-2) / (1 + a_k z^-2)
//! ```
//!
//! so each branch runs at the lower rate as first-order sections `(a + z^-1) / (1 + a z^-1)`.
//! Interpolating by two, branch 0 makes the even output sample and branch 1 the odd one from the
//! same input sample; decimating, branch 0 takes the even input sample, branch 1 the odd one a
//! sample earlier, and the half of their sum is the output.
//!
//! The coefficients are those of the elliptic (minimal Q factor) half-band filter of `2N + 1`
//! poles, from its transition width alone: the selectivity `k = tan^2((1 - 2 tw) pi / 4)`, the
//! modular nome `q` of the complementary modulus from its series, and each section's pole from
//! the theta-function expansion of the Jacobi elliptic sine. They come out sorted, and the
//! branches take them alternately, the smallest to branch 0.

/// One half-band design: how many allpass sections in all (`N`; the filter's order is `2N + 1`)
/// and the transition width, a fraction of the higher rate (the passband ends at `1/4 - tw/2`, the
/// stopband starts at `1/4 + tw/2`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HalfBandSpec {
    pub sections: usize,
    pub transition: f64,
}

/// The `spec.sections` coefficients of the elliptic half-band filter, ascending.
pub fn elliptic_coefficients(spec: HalfBandSpec) -> Vec<f64> {
    use std::f64::consts::PI;
    let n = spec.sections;
    let order = (2 * n + 1) as f64;
    let k = ((1.0 - 2.0 * spec.transition) * PI / 4.0).tan().powi(2);
    let kp = (1.0 - k * k).sqrt();
    let e = 0.5 * (1.0 - kp.sqrt()) / (1.0 + kp.sqrt());
    // The nome's series in e (its terms fall as e^4; four are more than f64 holds).
    let q = e * (1.0 + 2.0 * e.powi(4) + 15.0 * e.powi(8) + 150.0 * e.powi(12));
    let mut coefficients: Vec<f64> = (1..=n)
        .map(|i| {
            let angle = PI * i as f64 / order;
            let (mut num, mut den) = (0.0, 1.0);
            for m in 0..16 {
                let mf = m as f64;
                let sign = if m % 2 == 0 { 1.0 } else { -1.0 };
                num += sign * q.powf(mf * (mf + 1.0)) * ((2.0 * mf + 1.0) * angle).sin();
                if m > 0 {
                    den += 2.0 * sign * q.powf(mf * mf) * (2.0 * mf * angle).cos();
                }
            }
            let w = 2.0 * q.powf(0.25) * num / den;
            let w2 = w * w;
            let x = ((1.0 - w2 * k) * (1.0 - w2 / k)).sqrt() / (1.0 + w2);
            (1.0 - x) / (1.0 + x)
        })
        .collect();
    coefficients.sort_by(f64::total_cmp);
    coefficients
}

/// The delay at DC of the filter `coefficients` make, in samples of its (higher) rate: the mean of
/// the two branches' (they agree to the design's accuracy), each section `2 (1 - a) / (1 + a)`.
pub fn dc_delay(coefficients: &[f64]) -> f64 {
    let section = |a: &f64| 2.0 * (1.0 - a) / (1.0 + a);
    let b0: f64 = coefficients.iter().step_by(2).map(section).sum();
    let b1: f64 = 1.0
        + coefficients
            .iter()
            .skip(1)
            .step_by(2)
            .map(section)
            .sum::<f64>();
    0.5 * (b0 + b1)
}

/// The filter's complex response at `f`, a fraction of its (higher) rate: (re, im).
pub fn response(coefficients: &[f64], f: f64) -> (f64, f64) {
    let (b0, b1) = branch_phases(coefficients, f);
    (0.5 * (b0.cos() + b1.cos()), 0.5 * (b0.sin() + b1.sin()))
}

/// Each branch's phase at `f` (branch 1 with its delay), radians, each modulo 2 pi.
pub fn branch_phases(coefficients: &[f64], f: f64) -> (f64, f64) {
    let w = 2.0 * std::f64::consts::PI * f;
    let (s, c) = (2.0 * w).sin_cos();
    let section = |a: &f64| (-s).atan2(a + c) - (-a * s).atan2(1.0 + a * c);
    let b0: f64 = coefficients.iter().step_by(2).map(section).sum();
    let b1: f64 = -w
        + coefficients
            .iter()
            .skip(1)
            .step_by(2)
            .map(section)
            .sum::<f64>();
    (b0, b1)
}

/// A first-order allpass section `(a + z^-1) / (1 + a z^-1)` in transposed form: `y = a x + s`,
/// `s = x - a y`, each a fused multiply-add.
#[derive(Clone, Copy, Debug, Default)]
pub struct Allpass {
    a: f32,
    s: f32,
}

impl Allpass {
    pub fn new(a: f32) -> Self {
        Self { a, s: 0.0 }
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = zonus_dsp::contract::mul_add(self.a, x, self.s);
        self.s = zonus_dsp::contract::mul_add(-self.a, y, x);
        y
    }

    pub fn reset(&mut self) {
        self.s = 0.0;
    }
}

/// The most sections a half-band of this crate's designs has on a branch.
const MAX_BRANCH: usize = 8;

/// One branch: its sections in series.
#[derive(Clone, Copy, Debug, Default)]
struct Branch {
    sections: [Allpass; MAX_BRANCH],
    len: usize,
}

impl Branch {
    fn of(coefficients: &[f64], first: usize) -> Self {
        let mut b = Branch::default();
        for a in coefficients.iter().skip(first).step_by(2) {
            assert!(b.len < MAX_BRANCH, "a half-band of more than 16 sections");
            b.sections[b.len] = Allpass::new(*a as f32);
            b.len += 1;
        }
        b
    }

    #[inline]
    fn tick(&mut self, mut x: f32) -> f32 {
        for s in &mut self.sections[..self.len] {
            x = s.tick(x);
        }
        x
    }

    fn reset(&mut self) {
        self.sections.iter_mut().for_each(Allpass::reset);
    }
}

/// Doubling the rate: one sample in, the even and the odd sample out.
#[derive(Clone, Copy, Debug, Default)]
pub struct Interpolator {
    even: Branch,
    odd: Branch,
}

impl Interpolator {
    pub fn new(spec: HalfBandSpec) -> Self {
        let c = elliptic_coefficients(spec);
        Self {
            even: Branch::of(&c, 0),
            odd: Branch::of(&c, 1),
        }
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> [f32; 2] {
        [self.even.tick(x), self.odd.tick(x)]
    }

    pub fn reset(&mut self) {
        self.even.reset();
        self.odd.reset();
    }
}

/// Halving the rate: the even and the odd sample in, one out.
#[derive(Clone, Copy, Debug, Default)]
pub struct Decimator {
    even: Branch,
    odd: Branch,
    /// The last odd sample: branch 1 hears it a sample late.
    held: f32,
}

impl Decimator {
    pub fn new(spec: HalfBandSpec) -> Self {
        let c = elliptic_coefficients(spec);
        Self {
            even: Branch::of(&c, 0),
            odd: Branch::of(&c, 1),
            held: 0.0,
        }
    }

    #[inline]
    pub fn tick(&mut self, pair: [f32; 2]) -> f32 {
        let a = self.even.tick(pair[0]);
        let b = self.odd.tick(self.held);
        self.held = pair[1];
        0.5 * (a + b)
    }

    pub fn reset(&mut self) {
        self.even.reset();
        self.odd.reset();
        self.held = 0.0;
    }
}
