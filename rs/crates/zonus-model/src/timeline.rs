//! The plain data the document's root lists and comp maps hold: tempo and meter points, markers,
//! comp segments, fade curves, and the few constants the schema seeds boxes with.
//!
//! In C++ these sat in `engine/` (`TempoMap.h`, `MeterMap.h`, `CompGroup.h`, `Types.h`) and the
//! schema reached down into the engine for them. In Rust the engine depends on the model, so the data
//! lives here and the engine (P2) builds its maps from it.

use crate::time::SampleCount;

/// One point of the tempo curve, in quarter-note beats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoPoint {
    pub beat: f64,
    pub bpm: f64,
    /// Ramp linearly from the preceding point (true) or jump here.
    pub ramp: bool,
}

impl Default for TempoPoint {
    fn default() -> Self {
        Self {
            beat: 0.0,
            bpm: 120.0,
            ramp: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeSignature {
    pub numerator: i32,
    pub denominator: i32,
}

impl Default for TimeSignature {
    fn default() -> Self {
        Self {
            numerator: 4,
            denominator: 4,
        }
    }
}

impl TimeSignature {
    /// A positive numerator and denominator.
    pub fn normalised(self) -> Self {
        Self {
            numerator: self.numerator.max(1),
            denominator: self.denominator.max(1),
        }
    }

    /// Compound (felt beat = a dotted note of three sub-units): denominator 8 or more, numerator a
    /// multiple of 3 and above 3 (so 3/8 stays simple).
    pub fn is_compound(self) -> bool {
        self.denominator >= 8 && self.numerator > 3 && self.numerator % 3 == 0
    }

    /// Bar length in quarter-note beats, the engine's beat unit everywhere.
    pub fn bar_length_in_beats(self) -> f64 {
        f64::from(self.numerator) * 4.0 / f64::from(self.denominator.max(1))
    }

    /// Felt beats per bar: what the metronome counts.
    pub fn beats_per_bar(self) -> i32 {
        if self.is_compound() {
            self.numerator / 3
        } else {
            self.numerator
        }
    }

    /// One felt beat in quarter-note beats.
    pub fn beat_length_in_beats(self) -> f64 {
        let bpb = self.beats_per_bar();
        if bpb > 0 {
            self.bar_length_in_beats() / f64::from(bpb)
        } else {
            self.bar_length_in_beats()
        }
    }
}

/// One point of the meter map: the signature from `bar` on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeterPoint {
    pub bar: i32,
    pub sig: TimeSignature,
}

/// A timeline marker (length 0) or a named region (length > 0), in samples at the engine's rate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marker {
    /// Sample position; the region's start when `length > 0`.
    pub start: i64,
    pub length: i64,
    pub name: String,
    /// Packed ARGB; 0 = the default colour.
    pub colour: u32,
}

impl Marker {
    pub fn is_region(&self) -> bool {
        self.length > 0
    }

    pub fn end(&self) -> i64 {
        self.start + self.length
    }
}

/// One segment of a comp map: from `from` to `to` (both positions), play take lane `lane`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompSegment {
    pub from: SampleCount,
    pub to: SampleCount,
    pub lane: i32,
}

/// One comp (A/B/C...): a full comp map over the shared lanes, plus its own crossfade length.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comp {
    pub name: String,
    pub segments: Vec<CompSegment>,
    pub xfade: SampleCount,
}

/// Clip fade and crossfade curve shapes, stored in the graph as the enum's int value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum FadeCurve {
    /// A straight line.
    Linear = 0,
    /// sin/cos, constant power: the default, especially for crossfades.
    #[default]
    EqualPower = 1,
    /// Raised cosine: smooth, musical.
    SCurve = 2,
    /// Slow, then fast.
    Exponential = 3,
    /// Fast, then slow.
    Logarithmic = 4,
}

/// The fewest channels a track carries, and what an absent `channels` key means.
pub const MIN_TRACK_CHANNELS: i32 = 2;
/// The most channels a track carries.
pub const MAX_TRACK_CHANNELS: i32 = 64;
/// A new track's lane height in px.
pub const DEFAULT_TRACK_HEIGHT_PX: i32 = 84;
/// The comp boundary crossfade a new comp gets, in ms.
pub const DEFAULT_COMP_XFADE_MS: f64 = 10.0;
/// The input name meaning "explicitly nothing" (`trackio::noneSentinel`), as opposed to an absent
/// key, which means the default channels or any MIDI input.
pub const NONE_SENTINEL: &str = "(none)";

/// A comp map re-tiled onto a new region window: segments clipped to `[start, end)`, sorted, and
/// every gap filled with the active take (C++ `engine::segmentsForRegion`).
pub fn segments_for_region(
    segs: &[CompSegment],
    start: SampleCount,
    end: SampleCount,
    active_lane: i32,
) -> Vec<CompSegment> {
    if segs.is_empty() || end <= start {
        return Vec::new();
    }
    let mut clipped: Vec<CompSegment> = segs
        .iter()
        .filter_map(|s| {
            let (f, t) = (s.from.max(start), s.to.min(end));
            (t > f).then_some(CompSegment {
                from: f,
                to: t,
                lane: s.lane,
            })
        })
        .collect();
    // std::sort in C++ (not stable); equal starts keep their order here.
    clipped.sort_by_key(|s| s.from);
    let mut out = Vec::new();
    let mut cursor = start;
    for s in clipped {
        if s.from > cursor {
            out.push(CompSegment {
                from: cursor,
                to: s.from,
                lane: active_lane,
            });
        }
        cursor = s.to;
        out.push(s);
    }
    if cursor < end {
        out.push(CompSegment {
            from: cursor,
            to: end,
            lane: active_lane,
        });
    }
    out
}

/// The automatic crossfades over `spans` -- (start, length), in samples, sorted by start -- as
/// (fade-in, fade-out) for each, -1 where no overlap asks for one (C++ `crossfadeOverlaps`' rule):
/// a tail-over-head overlap gives the left item's fade-out and the right one's fade-in its length.
/// One rule for the commit (`Project::crossfade_overlaps`) and the arrangement's live preview.
pub fn auto_crossfades(spans: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut want = vec![(-1i64, -1i64); spans.len()];
    for i in 0..spans.len().saturating_sub(1) {
        let ((l_start, l_len), (r_start, r_len)) = (spans[i], spans[i + 1]);
        let l_end = l_start + l_len;
        if r_start < l_end && l_end <= r_start + r_len {
            let ov = (l_end - r_start).min(l_len).min(r_len);
            if ov > 0 {
                want[i].1 = ov;
                want[i + 1].0 = ov;
            }
        }
    }
    want
}
