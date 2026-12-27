//! Pixel column to audio sample, and MIDI tick to timeline sample, through the tempo map (the C++
//! `TimelineMapping.h`). The ruler is uniform in beats and audio in samples, so a picture spreading
//! a block's buffer evenly across its pixels is wrong the moment the tempo changes. The rate is the
//! ENGINE's: what a clip is played against.

/// The sample the pixel column `x` starts at.
pub fn sample_for_x(
    x: i32,
    pixels_per_beat: f64,
    sample_rate: f64,
    beat_to_seconds: impl Fn(f64) -> f64,
) -> i64 {
    if pixels_per_beat <= 0.0 || sample_rate <= 0.0 {
        return 0;
    }
    let samples = beat_to_seconds(f64::from(x) / pixels_per_beat) * sample_rate;
    if samples <= 0.0 { 0 } else { samples as i64 }
}

/// A MIDI clip's tick as a timeline sample.
pub fn sample_for_tick(tick: i64, sample_rate: f64, beat_to_seconds: impl Fn(f64) -> f64) -> i64 {
    if sample_rate <= 0.0 {
        return 0;
    }
    let samples = beat_to_seconds(crate::tempo_map::ticks_to_beats(tick)) * sample_rate;
    if samples <= 0.0 { 0 } else { samples as i64 }
}

/// A timeline sample as a tick.
pub fn tick_for_sample(
    samples: i64,
    sample_rate: f64,
    seconds_to_beats: impl Fn(f64) -> f64,
) -> i64 {
    if sample_rate <= 0.0 {
        return 0;
    }
    crate::tempo_map::beats_to_ticks(seconds_to_beats(samples as f64 / sample_rate))
}

/// The half-open window of source samples the column `[x, x+1)` covers, from `origin`, clamped
/// to `len`.
pub fn column_window(
    x: i32,
    pixels_per_beat: f64,
    sample_rate: f64,
    origin: i64,
    len: i64,
    beat_to_seconds: impl Fn(f64) -> f64,
) -> (i64, i64) {
    let clamp_to = |v: i64, lo: i64| if v < lo { lo } else { v.min(len) };
    let a = clamp_to(
        sample_for_x(x, pixels_per_beat, sample_rate, &beat_to_seconds) - origin,
        0,
    );
    let b = clamp_to(
        sample_for_x(x + 1, pixels_per_beat, sample_rate, &beat_to_seconds) - origin,
        a,
    );
    (a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_follow_the_tempo() {
        // 120 BPM: half a second a beat.
        let b2s = |b: f64| b * 0.5;
        assert_eq!(sample_for_x(10, 10.0, 48000.0, b2s), 24000);
        assert_eq!(sample_for_tick(960, 48000.0, b2s), 24000);
        assert_eq!(tick_for_sample(24000, 48000.0, |s| s * 2.0), 960);
        assert_eq!(column_window(0, 10.0, 48000.0, 1000, 3000, b2s), (0, 1400));
        assert_eq!(sample_for_x(5, 0.0, 48000.0, b2s), 0);
    }
}
