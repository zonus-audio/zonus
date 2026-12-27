//! The mixer meter's options and arithmetic (the C++ `app/MeterStyle.h`, the mixer half of
//! `MeterBars.h` and `meterlook`'s numbers): how it draws, on which dB range, what its bar shows,
//! how wide its column grows for many channels, and the scale's labels. Stored in `ui.json` as the
//! enums' numbers.

/// A smooth gradient bar, or a ladder of LEDs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeterStyle {
    #[default]
    Bar,
    Led,
}

/// The dB range: 0 to -60, 0 to -48, or an analog scale +6 to -40.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeterScale {
    #[default]
    Digital60,
    Digital48,
    Analog,
}

/// What the bar shows: the peak, the RMS, or the RMS with the peak drawn over it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeterMode {
    #[default]
    Peak,
    Rms,
    PeakRms,
}

/// The mixer-wide meter options.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeterConfig {
    pub style: MeterStyle,
    pub scale: MeterScale,
    pub mode: MeterMode,
}

impl MeterConfig {
    /// From `ui.json`'s numbers; an unknown one is the default.
    pub fn from_stored(style: i32, scale: i32, mode: i32) -> Self {
        Self {
            style: if style == 1 {
                MeterStyle::Led
            } else {
                MeterStyle::Bar
            },
            scale: match scale {
                1 => MeterScale::Digital48,
                2 => MeterScale::Analog,
                _ => MeterScale::Digital60,
            },
            mode: match mode {
                1 => MeterMode::Rms,
                2 => MeterMode::PeakRms,
                _ => MeterMode::Peak,
            },
        }
    }
}

/// The top and bottom of a scale, dB.
pub fn range(scale: MeterScale) -> (f32, f32) {
    match scale {
        MeterScale::Digital48 => (0.0, -48.0),
        MeterScale::Analog => (6.0, -40.0),
        MeterScale::Digital60 => (0.0, -60.0),
    }
}

/// A linear level as 0..1 of the scale's range.
pub fn norm(lin: f32, scale: MeterScale) -> f32 {
    if lin <= 0.00001 {
        return 0.0;
    }
    let (top, bottom) = range(scale);
    ((20.0 * lin.log10() - bottom) / (top - bottom)).clamp(0.0, 1.0)
}

/// The bar's level and the line over it (None: no line), from a channel's peak and RMS.
pub fn bar_levels_for(peak: f32, rms: f32, mode: MeterMode) -> (f32, Option<f32>) {
    match mode {
        MeterMode::Peak => (peak, None),
        MeterMode::Rms => (rms, None),
        MeterMode::PeakRms => (rms, Some(peak)),
    }
}

/// The colour zone of a height on the bar: 0 green, 1 amber (over 72 %), 2 red (over 88 %).
pub fn zone(norm: f32) -> usize {
    if norm > 0.88 {
        2
    } else if norm > 0.72 {
        1
    } else {
        0
    }
}

/// A mixer strip's meter holds at most this many bars, and widens by this for each past two.
pub const MIXER_MAX_BARS: usize = 8;
pub const MIXER_EXTRA_BAR_W: i32 = 3;

/// The meter column's width for `channels` on a skin whose stereo meter is `skin_w` wide.
pub fn mixer_meter_width(skin_w: i32, channels: usize) -> i32 {
    let bars = crate::meter_bars::bar_count(channels, MIXER_MAX_BARS) as i32;
    skin_w + (bars - 2).max(0) * MIXER_EXTRA_BAR_W
}

/// The scale's labels, dB, top first.
pub fn scale_labels(scale: MeterScale) -> [i32; 5] {
    match scale {
        MeterScale::Digital48 => [0, -6, -12, -24, -36],
        MeterScale::Analog => [6, 0, -6, -12, -24],
        MeterScale::Digital60 => [0, -6, -12, -24, -48],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scales_ranges_and_a_wide_meter() {
        assert_eq!(norm(1.0, MeterScale::Digital60), 1.0);
        assert!((norm(0.5, MeterScale::Digital60) - (60.0 - 6.0206) / 60.0).abs() < 1e-4);
        assert!(
            (norm(1.0, MeterScale::Analog) - 40.0 / 46.0).abs() < 1e-6,
            "0 dB under +6"
        );
        assert_eq!(zone(0.9), 2);
        assert_eq!(zone(0.8), 1);
        assert_eq!(mixer_meter_width(14, 2), 14);
        assert_eq!(mixer_meter_width(14, 6), 14 + 4 * 3);
        assert_eq!(
            MeterConfig::from_stored(1, 2, 2),
            MeterConfig {
                style: MeterStyle::Led,
                scale: MeterScale::Analog,
                mode: MeterMode::PeakRms
            }
        );
    }
}
