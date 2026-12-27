//! How a meter of many channels is drawn in a few bars (the C++ `app/MeterBars.h`), and the small
//! meters' dB scale (`meterlook::linearToNorm`).

use crate::metering_state::{ChannelLevels, ChannelMeter};

/// The track header's meter column holds at most this many bars.
pub const HEADER_MAX_BARS: usize = 4;

/// How many channels one bar shows: one each while they fit, else an even group, so a pair is never
/// split across two bars.
pub fn channels_per_bar(num_channels: usize, max_bars: usize) -> usize {
    if num_channels <= max_bars || max_bars < 1 {
        return 1;
    }
    let per = num_channels.div_ceil(max_bars);
    per + (per & 1)
}

pub fn bar_count(num_channels: usize, max_bars: usize) -> usize {
    num_channels
        .div_ceil(channels_per_bar(num_channels, max_bars))
        .max(1)
}

/// What bar `bar` shows when each holds `per_bar` channels: the loudest of them in every respect,
/// clipped when any of them clipped.
pub fn bar_levels(lv: &ChannelLevels, bar: usize, per_bar: usize) -> ChannelMeter {
    let first = bar * per_bar;
    let last = lv.num_channels.min(first + per_bar);
    let mut out = ChannelMeter::default();
    for m in &lv.ch[first.min(last)..last] {
        out.bar = out.bar.max(m.bar);
        out.rms = out.rms.max(m.rms);
        out.hold = out.hold.max(m.hold);
        out.peak = out.peak.max(m.peak);
        out.clip |= m.clip;
    }
    out
}

/// A linear level as 0..1 of a -60..0 dBFS bar.
pub fn linear_to_norm(lin: f32) -> f32 {
    if lin <= 0.00001 {
        return 0.0;
    }
    ((20.0 * lin.log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_group_in_even_runs_and_a_bar_shows_the_loudest() {
        assert_eq!((channels_per_bar(2, 4), bar_count(2, 4)), (1, 2));
        assert_eq!((channels_per_bar(4, 4), bar_count(4, 4)), (1, 4));
        assert_eq!((channels_per_bar(6, 4), bar_count(6, 4)), (2, 3));
        assert_eq!((channels_per_bar(10, 4), bar_count(10, 4)), (4, 3));
        let mut lv = ChannelLevels {
            num_channels: 3,
            ..Default::default()
        };
        lv.ch[0].bar = 0.2;
        lv.ch[1].bar = 0.5;
        lv.ch[1].clip = true;
        lv.ch[2].bar = 0.9;
        let b = bar_levels(&lv, 0, 2);
        assert_eq!((b.bar, b.clip), (0.5, true));
        assert_eq!(bar_levels(&lv, 1, 2).bar, 0.9);
        assert_eq!(linear_to_norm(1.0), 1.0);
        assert!(
            (linear_to_norm(0.001) - 0.0).abs() < 1e-6,
            "-60 dB is the floor"
        );
    }
}
