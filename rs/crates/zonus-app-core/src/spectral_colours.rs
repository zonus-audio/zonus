//! The colours of a waveform coloured by frequency and of a spectrogram (the C++
//! `ui::spectralcolour`): where a column's
//! sound sits in its colour RANGE (which frequencies), looked up in its PALETTE (which colours) --
//! a way round the colour wheel from a low hue to a high one, at even brightness or rising with
//! pitch. Decided at paint time from the stored band levels, so range, palette and weighting change
//! without rebuilding a file. Colours are packed ARGB.

use zonus_model::project::{ColourHues, HueBrightness};

/// A column below the floor in every band.
pub const QUIET_ARGB: u32 = 0xff8a_8c96;

fn argb(r: f64, g: f64, b: f64) -> u32 {
    let byte = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u32;
    0xff00_0000 | byte(r) << 16 | byte(g) << 8 | byte(b)
}

fn channels(c: u32) -> (f64, f64, f64) {
    let f = |s: u32| f64::from((c >> s) & 0xff) / 255.0;
    (f(16), f(8), f(0))
}

/// The pure hue a picker shows for `hue` degrees (0 and 360 both red), as `(r, g, b)` 0..1: full
/// saturation at a lightness of 0.52.
pub fn pure_hue(hue: f64) -> (f64, f64, f64) {
    let h = hue.rem_euclid(360.0) / 360.0;
    let (s, l) = (1.0, 0.52);
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let ch = |t: f64| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (ch(h + 1.0 / 3.0), ch(h), ch(h - 1.0 / 3.0))
}

/// OKLab (Björn Ottosson, 2020): a colour space in which equal lightness LOOKS equally bright.
mod oklab {
    fn to_linear(c: f64) -> f64 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    pub(super) fn to_gamma(c: f64) -> f64 {
        if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    }

    /// `[L, a, b]` of an sRGB colour.
    pub(super) fn from_rgb((r, g, b): (f64, f64, f64)) -> [f64; 3] {
        let (r, g, b) = (to_linear(r), to_linear(g), to_linear(b));
        let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
        let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
        let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
        [
            0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
            1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
            0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
        ]
    }

    /// Linear sRGB of an OKLab colour -- outside 0..1 when sRGB cannot show it.
    pub(super) fn to_linear_rgb(l: f64, a: f64, b: f64) -> [f64; 3] {
        let l_ = (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
        let m_ = (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
        let s_ = (l - 0.089_484_177_5 * a - 1.291_485_548_0 * b).powi(3);
        [
            4.076_741_662_1 * l_ - 3.307_711_591_3 * m_ + 0.230_969_929_2 * s_,
            -1.268_438_004_6 * l_ + 2.609_757_401_1 * m_ - 0.341_319_396_5 * s_,
            -0.004_196_086_3 * l_ - 0.703_418_614_7 * m_ + 1.707_614_701_0 * s_,
        ]
    }

    /// Lightness `l` and hue angle `h` (radians) with as much chroma, up to `max_chroma`, as sRGB
    /// can show: a hue that cannot be that vivid at that lightness gives up saturation, never its
    /// hue or its lightness.
    pub(super) fn from_lch(l: f64, max_chroma: f64, h: f64) -> u32 {
        let in_gamut = |v: [f64; 3]| v.iter().all(|c| (-1.0e-4..=1.0001).contains(c));
        let at = |c: f64| to_linear_rgb(l, c * h.cos(), c * h.sin());
        let mut chroma = max_chroma;
        if !in_gamut(at(chroma)) {
            let (mut lo, mut hi) = (0.0, max_chroma);
            // Bisection: 2^-20 of the chroma, far below a colour step.
            for _ in 0..20 {
                let mid = 0.5 * (lo + hi);
                if in_gamut(at(mid)) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            chroma = lo;
        }
        let v = at(chroma);
        super::argb(to_gamma(v[0]), to_gamma(v[1]), to_gamma(v[2]))
    }
}

/// A coloured waveform's colours as 256 steps from its low end to its high one, worked out once
/// per choice of hues. The way between the hues is the picker's bar (0 to 240 through yellow and
/// green, 360 to 240 through magenta); each step takes the OKLab hue of that pure hue at one
/// lightness (EVEN, no hue louder than another) or rising dark to light (RISING, readable without
/// telling hues apart).
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    lut: Vec<u32>,
}

impl Palette {
    pub const EVEN_LIGHTNESS: f64 = 0.74;
    pub const RISING_FROM: f64 = 0.50;
    pub const RISING_TO: f64 = 0.88;
    pub const MAX_CHROMA: f64 = 0.14;

    pub fn new(low_hue: f64, high_hue: f64, rising: bool) -> Self {
        let lut = (0..256)
            .map(|i| {
                let t = f64::from(i) / 255.0;
                let lab = oklab::from_rgb(pure_hue(low_hue + (high_hue - low_hue) * t));
                let l = if rising {
                    Self::RISING_FROM + (Self::RISING_TO - Self::RISING_FROM) * t
                } else {
                    Self::EVEN_LIGHTNESS
                };
                oklab::from_lch(l, Self::MAX_CHROMA, lab[2].atan2(lab[1]))
            })
            .collect();
        Self { lut }
    }

    pub fn of(h: &ColourHues) -> Self {
        Self::new(h.low_hue, h.high_hue, h.brightness == HueBrightness::Rising)
    }

    /// The colour at `t`, 0 the low end and 1 the high one.
    pub fn at(&self, t: f32) -> u32 {
        self.lut[((t * 255.0).round() as i32).clamp(0, 255) as usize]
    }
}

/// Where a column's sound sits in the colour range `[lo_hz, hi_hz]`: 0 at its low edge, 1 at its
/// high one. The log-frequency centroid of the octave bands, each weighted by its AMPLITUDE (energy
/// let the low octaves decide every column), a band outside the range counted AT the edge it lies
/// beyond. Negative when nothing sounds.
pub fn position(amps: &[f32], lowest_centre_hz: f64, lo_hz: f64, hi_hz: f64) -> f32 {
    let (l_lo, l_hi, l0) = (lo_hz.log2(), hi_hz.log2(), lowest_centre_hz.log2());
    let (mut weight, mut moment) = (0.0, 0.0);
    for (i, &a) in amps.iter().enumerate() {
        let w = f64::from(a);
        weight += w;
        moment += w * (l0 + i as f64).clamp(l_lo, l_hi);
    }
    if weight > 1.0e-5 {
        ((moment / weight - l_lo) / (l_hi - l_lo)) as f32
    } else {
        -1.0
    }
}

/// A column's colour from its octave band amplitudes (linear RMS), its range and its palette.
pub fn for_bands(
    amps: &[f32],
    lowest_centre_hz: f64,
    lo_hz: f64,
    hi_hz: f64,
    palette: &Palette,
) -> u32 {
    let total: f32 = amps.iter().sum();
    // About -80 dB everywhere: nothing to say about it.
    let t = if total < 1.0e-4 {
        -1.0
    } else {
        position(amps, lowest_centre_hz, lo_hz, hi_hz)
    };
    if t < 0.0 { QUIET_ARGB } else { palette.at(t) }
}

/// A spectrogram's colour for a level `v` (0..1 of what is shown): black through violet and
/// orange to pale yellow. Brightness rises with level, so it reads without hue too.
pub fn for_spectrogram(v: f32) -> u32 {
    const STOPS: [u32; 6] = [
        0xff00_0004,
        0xff28_0b54,
        0xff78_1c6d,
        0xffc8_3c55,
        0xfff5_7d15,
        0xfffc_fdbf,
    ];
    let n = STOPS.len() - 1;
    let x = v.clamp(0.0, 1.0) * n as f32;
    let i = (x as usize).min(n - 1);
    let f = f64::from(x - i as f32);
    let (a, b) = (channels(STOPS[i]), channels(STOPS[i + 1]));
    argb(
        a.0 + (b.0 - a.0) * f,
        a.1 + (b.1 - a.1) * f,
        a.2 + (b.2 - a.2) * f,
    )
}

/// How a spectrogram level (0..1 of the analysis's -96..0 dB scale) becomes a colour level: the
/// top 80 dB of it, so a real recording's noise floor is near black rather than violet.
pub fn spectrogram_shade(level01: f32, gain_db: f32) -> f32 {
    let db = -96.0 + level01 * 96.0 + gain_db;
    ((db + 80.0) / 80.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_hues_are_the_pickers() {
        let red = pure_hue(0.0);
        assert!(red.0 > 0.99 && red.1 < 0.05 && red.2 < 0.05, "{red:?}");
        assert_eq!(pure_hue(360.0), pure_hue(0.0));
        let blue = pure_hue(240.0);
        assert!(blue.2 > 0.99 && blue.0 < 0.05, "{blue:?}");
    }

    #[test]
    fn an_even_palette_holds_its_lightness() {
        let p = Palette::new(0.0, 270.0, false);
        let lightness = |c: u32| oklab::from_rgb(channels(c))[0];
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let l = lightness(p.at(t));
            assert!((l - Palette::EVEN_LIGHTNESS).abs() < 0.02, "t {t}: L {l}");
        }
        let rising = Palette::new(0.0, 270.0, true);
        let (lo, hi) = (lightness(rising.at(0.0)), lightness(rising.at(1.0)));
        assert!(lo < 0.52 && hi > 0.86, "rising {lo}..{hi}");
    }

    #[test]
    fn the_centroid_places_a_band_and_quiet_is_grey() {
        let mut amps = [0.0f32; 10];
        amps[0] = 1.0; // 31.25 Hz, below a 100 Hz range: its low edge
        assert_eq!(position(&amps, 31.25, 100.0, 1600.0), 0.0);
        amps[0] = 0.0;
        amps[4] = 1.0; // 500 Hz
        let t = position(&amps, 31.25, 125.0, 2000.0);
        assert!((t - 0.5).abs() < 1.0e-6, "{t}");
        let p = Palette::new(0.0, 270.0, false);
        assert_eq!(for_bands(&[0.0; 10], 31.25, 30.0, 16000.0, &p), QUIET_ARGB);
        assert_eq!(for_bands(&amps, 31.25, 125.0, 2000.0, &p), p.at(0.5));
    }

    #[test]
    fn the_spectrogram_ramp_and_shade() {
        assert_eq!(for_spectrogram(0.0), 0xff00_0004);
        assert_eq!(for_spectrogram(1.0), 0xfffc_fdbf);
        assert_eq!(for_spectrogram(0.2), 0xff28_0b54);
        assert_eq!(spectrogram_shade(1.0, 0.0), 1.0);
        assert_eq!(spectrogram_shade(16.0 / 96.0, 0.0), 0.0);
        assert!((spectrogram_shade(1.0, -40.0) - 0.5).abs() < 1.0e-6);
    }
}
