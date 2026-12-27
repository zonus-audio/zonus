//! How a pan position maps to a left / right gain pair (the C++ `engine/PanLaw.h`). Track pan and
//! every kind of send share this one function. The four laws differ only in the centre
//! attenuation; all reach the same hard-left (1, 0) and hard-right (0, 1) ends.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanLaw {
    /// Centre 0 dB: the near channel stays at unity, the far one is attenuated. The default.
    #[default]
    Balance0dB = 0,
    /// Centre -3 dB: constant-power sin/cos.
    SinCos3dB = 1,
    /// Centre -4.5 dB: the geometric mean of -3 and -6.
    Compromise45dB = 2,
    /// Centre -6 dB: linear.
    Linear6dB = 3,
}

pub const NUM_PAN_LAWS: i32 = 4;

impl PanLaw {
    /// A persisted or UI number; anything unknown is the default.
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::SinCos3dB,
            2 => Self::Compromise45dB,
            3 => Self::Linear6dB,
            _ => Self::Balance0dB,
        }
    }

    /// The label menus and read-outs show.
    pub fn name(self) -> &'static str {
        match self {
            Self::SinCos3dB => "-3 dB (constant power)",
            Self::Compromise45dB => "-4.5 dB",
            Self::Linear6dB => "-6 dB (linear)",
            Self::Balance0dB => "0 dB (balance)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanGain {
    pub l: f32,
    pub r: f32,
}

/// The left / right multipliers for `pan` in -1..1 under `law`: the pan term only; the caller
/// multiplies in its own gain and polarity.
pub fn pan_gains(pan: f32, law: PanLaw) -> PanGain {
    if law == PanLaw::Balance0dB {
        // bit-exact with the original inline formula
        return PanGain {
            l: if pan > 0.0 { 1.0 - pan } else { 1.0 },
            r: if pan < 0.0 { 1.0 + pan } else { 1.0 },
        };
    }
    const HALF_PI: f32 = 1.570_796_4;
    let x = 0.5 * (pan + 1.0); // 0 hard left .. 1 hard right
    let cl = (x * HALF_PI).cos();
    let sr = (x * HALF_PI).sin();
    match law {
        PanLaw::SinCos3dB => PanGain { l: cl, r: sr },
        PanLaw::Linear6dB => PanGain { l: 1.0 - x, r: x },
        _ => PanGain {
            l: (cl * (1.0 - x)).sqrt(),
            r: (sr * x).sqrt(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centres_and_ends() {
        let db = |g: f32| 20.0 * g.log10();
        assert_eq!(
            pan_gains(0.0, PanLaw::Balance0dB),
            PanGain { l: 1.0, r: 1.0 }
        );
        assert!((db(pan_gains(0.0, PanLaw::SinCos3dB).l) + 3.01).abs() < 0.01);
        assert!((db(pan_gains(0.0, PanLaw::Compromise45dB).r) + 4.52).abs() < 0.01);
        assert_eq!(
            pan_gains(0.0, PanLaw::Linear6dB),
            PanGain { l: 0.5, r: 0.5 }
        );
        for law in (0..NUM_PAN_LAWS).map(PanLaw::from_i32) {
            let (l, r) = (pan_gains(-1.0, law), pan_gains(1.0, law));
            assert!(
                l.l > 0.999 && l.r.abs() < 1e-6 && r.l.abs() < 1e-6 && r.r > 0.999,
                "{law:?}"
            );
        }
        assert_eq!(
            pan_gains(0.5, PanLaw::Balance0dB),
            PanGain { l: 0.5, r: 1.0 }
        );
        assert_eq!(PanLaw::from_i32(9), PanLaw::Balance0dB);
    }
}
