//! A guitar speaker's electrical impedance and the divider an amplifier drives into it (C++
//! `SpeakerLoad.h`): the amp's power stage and, next, the cab's resonance.
//!
//! The speaker is the Thiele-Small model, `Z(s)/Re = 1 + s Le/Re + (peak - 1) B(s)`, `B` a band
//! pass normalised to unity at the resonance `fs`. What reaches the cone is the divider between the
//! amplifier's own output impedance and that curve, `H(s) = Z / (Zout + Z)`, realised as a
//! third-order filter (bilinear, in `f64`) and scaled so the mid band, where the speaker is simply
//! Re, comes out at unity.
//!
//! Class A: the C++ arithmetic in `f64`, the multiply-adds clang fused (read off the reference's
//! disassembly of `SpeakerDivider::set` and `bilinearCubic`) written as `mul_add_f64`.

use zonus_dsp::contract::mul_add_f64 as fma;

const TWO_PI: f64 = std::f64::consts::TAU;

/// A speaker's small-signal parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeakerLoad {
    /// DC resistance: about 6 for an 8 ohm speaker.
    pub re: f64,
    /// Bass resonance, Hz.
    pub fs: f64,
    /// How sharp the resonance is.
    pub qms: f64,
    /// Impedance at resonance, as a multiple of Re.
    pub peak: f64,
    /// Voice coil inductance, henry: the rising top end.
    pub le_henry: f64,
}

impl Default for SpeakerLoad {
    fn default() -> Self {
        Self {
            re: 6.0,
            fs: 85.0,
            qms: 3.5,
            peak: 18.0,
            le_henry: 0.7e-3,
        }
    }
}

/// A complex number, as much of one as the curves need.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }

    pub fn scale(self, k: f64) -> Self {
        Self::new(self.re * k, self.im * k)
    }
}

impl std::ops::Add for Complex {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.re + o.re, self.im + o.im)
    }
}

impl std::ops::Sub for Complex {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.re - o.re, self.im - o.im)
    }
}

impl std::ops::Mul for Complex {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
}

impl std::ops::Div for Complex {
    type Output = Self;
    fn div(self, o: Self) -> Self {
        let d = o.re * o.re + o.im * o.im;
        Self::new(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        )
    }
}

impl SpeakerLoad {
    /// `Z(j w) / Re`, for drawing the curve the audio runs through.
    pub fn normalised(&self, hz: f64) -> Complex {
        let s = Complex::new(0.0, TWO_PI * hz.max(0.1));
        let wf = TWO_PI * self.fs;
        let a = wf / self.qms.max(0.1);
        let w2 = wf * wf;
        let bandpass = s.scale(a) / (s * s + s.scale(a) + Complex::new(w2, 0.0));
        Complex::new(1.0, 0.0) + s.scale(self.le_henry / self.re) + bandpass.scale(self.peak - 1.0)
    }

    pub fn ohms(&self, hz: f64) -> f64 {
        self.re * self.normalised(hz).abs()
    }
}

/// The divider between the power stage's output impedance and the speaker: a third-order filter.
#[derive(Clone, Debug)]
pub struct SpeakerDivider {
    sr: f64,
    load: SpeakerLoad,
    damping: f32,
    b: [f64; 4],
    a: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
    gain: f64,
}

impl Default for SpeakerDivider {
    fn default() -> Self {
        Self {
            sr: 96_000.0,
            load: SpeakerLoad::default(),
            damping: 0.5,
            b: [1.0, 0.0, 0.0, 0.0],
            a: [0.0; 3],
            x: [0.0; 3],
            y: [0.0; 3],
            gain: 1.0,
        }
    }
}

/// The output impedance as a multiple of Re: `jmap (damping, 3.0, 0.15)`.
fn z_out(damping: f32) -> f64 {
    fma(f64::from(damping), 0.15 - 3.0, 3.0)
}

impl SpeakerDivider {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = sample_rate.max(1000.0);
        self.reset();
        self.set(self.load, self.damping);
    }

    pub fn reset(&mut self) {
        self.x = [0.0; 3];
        self.y = [0.0; 3];
    }

    /// `d` is 0..1: 1 a tightly damped amplifier (a low output impedance), 0 one that lets the
    /// speaker do as it likes.
    pub fn set(&mut self, l: SpeakerLoad, d: f32) {
        self.load = l;
        self.damping = d.clamp(0.0, 1.0);
        let z = z_out(self.damping);

        let tau = l.le_henry / l.re;
        let wf = TWO_PI * l.fs;
        let a = wf / l.qms.max(0.1);
        let w2 = wf * wf;
        let m = l.peak - 1.0;

        // N(s) = Z(s)/Re over the common denominator D(s) = s^2 + a s + w2.
        let n = [w2, fma(m, a, fma(tau, w2, a)), fma(tau, a, 1.0), tau];
        let dd = [w2, a, 1.0, 0.0];
        let mut den = [0.0; 4];
        for i in 0..4 {
            den[i] = fma(z, dd[i], n[i]);
        }
        self.bilinear_cubic(&n, &den);
        // Mid band, where the speaker is simply Re, is H(0) = 1/(1+zOut): normalised out.
        self.gain = 1.0 + z;
    }

    /// One sample through the divider, in `f64`: a third-order direct form whose poles sit a ten
    /// thousandth of a radian from z = 1 at 8x would collapse in `f32`.
    pub fn process(&mut self, x: f32) -> f32 {
        let xd = f64::from(x);
        let [b0, b1, b2, b3] = self.b;
        let [a1, a2, a3] = self.a;
        let [x1, x2, x3] = self.x;
        let [y1, y2, y3] = self.y;
        let mut y = fma(b0, xd, b1 * x1);
        y = fma(b2, x2, y);
        y = fma(b3, x3, y);
        y = fma(-a1, y1, y);
        y = fma(-a2, y2, y);
        y = fma(-a3, y3, y);
        self.x = [xd, x1, x2];
        self.y = [y, y1, y2];
        (y * self.gain) as f32
    }

    /// The divider's magnitude at `hz`, dB, solved from the continuous-time form.
    pub fn response_db(&self, hz: f64) -> f32 {
        let z_out = z_out(self.damping);
        let z = self.load.normalised(hz);
        let h = z / (Complex::new(z_out, 0.0) + z);
        (20.0 * (h.abs() * (1.0 + z_out)).max(1.0e-9).log10()) as f32
    }

    pub fn speaker(&self) -> &SpeakerLoad {
        &self.load
    }

    /// Bilinear-transform a cubic over a cubic: each `s^k` becomes `c^k (1-z^-1)^k (1+z^-1)^(3-k)`.
    fn bilinear_cubic(&mut self, num: &[f64; 4], den: &[f64; 4]) {
        let c = 2.0 * self.sr;
        let (mut bz, mut az) = ([0.0f64; 4], [0.0f64; 4]);
        for k in 0..4 {
            let mut term = [1.0f64, 0.0, 0.0, 0.0];
            let mut len = 1;
            let mut mul = |lo: f64, hi: f64, term: &mut [f64; 4]| {
                let mut out = [0.0f64; 4];
                for i in 0..len {
                    out[i] += term[i] * lo;
                    out[i + 1] += term[i] * hi;
                }
                *term = out;
                len += 1;
            };
            for _ in 0..k {
                mul(1.0, -1.0, &mut term);
            }
            for _ in 0..3 - k {
                mul(1.0, 1.0, &mut term);
            }
            let ck = c.powf(k as f64);
            let (nk, dk) = (num[k] * ck, den[k] * ck);
            for i in 0..4 {
                bz[i] = fma(nk, term[i], bz[i]);
                az[i] = fma(dk, term[i], az[i]);
            }
        }
        let norm = if az[0] != 0.0 { az[0] } else { 1.0 };
        self.b = [bz[0] / norm, bz[1] / norm, bz[2] / norm, bz[3] / norm];
        self.a = [az[1] / norm, az[2] / norm, az[3] / norm];
    }
}
