//! The engine's small shared types (the C++ `engine/Types.h`). The time types, the fade curves and
//! the channel limits live in the model, which the engine depends on.

pub use zonus_model::project::ALL_CHANNELS;
use zonus_model::timeline::TimeSignature;
pub use zonus_model::timeline::{MAX_TRACK_CHANNELS, MIN_TRACK_CHANNELS};

/// Sample-accurate positions and lengths.
pub type SampleCount = i64;

/// The metronome's last-resort grid (4/4) for a block with no meter.
pub const BEATS_PER_BAR: i32 = 4;

/// Where a device's `window` channels start on a track `track_width` wide when set to start at
/// `first`: there, or on the last `window` channels when the setting reaches past them.
pub fn channel_window_start(first: i32, track_width: i32, window: i32) -> i32 {
    first.clamp(0, (track_width - window).max(0))
}

/// How many channels a device works on: its window of two for a count of 0, every channel for
/// `ALL_CHANNELS`, else that many (never wider than the track).
pub fn device_window_width(track_width: i32, channel_count: i32) -> i32 {
    let track = track_width.max(1);
    if channel_count == ALL_CHANNELS {
        return track;
    }
    track.min(if channel_count > 0 { channel_count } else { 2 })
}

/// Where the transport is in musical terms, everything resolved through one tempo map together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MusicalTiming {
    /// The tempo AT this position.
    pub bpm: f64,
    /// Quarter-note beats at this position.
    pub ppq: f64,
    pub loop_start_ppq: f64,
    pub loop_end_ppq: f64,
    /// The meter at this position.
    pub sig: TimeSignature,
}

impl Default for MusicalTiming {
    fn default() -> Self {
        Self {
            bpm: 120.0,
            ppq: 0.0,
            loop_start_ppq: 0.0,
            loop_end_ppq: 0.0,
            sig: TimeSignature::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_windows() {
        assert_eq!(
            channel_window_start(5, 4, 2),
            2,
            "kept for when the track widens"
        );
        assert_eq!(channel_window_start(-3, 8, 2), 0);
        assert_eq!(device_window_width(6, 0), 2);
        assert_eq!(device_window_width(6, ALL_CHANNELS), 6);
        assert_eq!(device_window_width(2, 4), 2);
    }
}
