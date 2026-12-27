//! Reading and writing a box's times (the port of `BoxTime.h`).
//!
//! The document stores SECONDS (a sample is a unit of the sample rate and the music is not) and
//! everything that renders wants SAMPLES at the engine's rate. These functions are the seam, and the
//! only place the two units meet: no call site reads a time key directly.
//!
//! **Why named accessors and not a generic `get(box, key, rate)`.** A time key is not one kind of
//! number. A position rounds to the nearest sample on its own; a plain duration does the same but
//! has no anchor; a LENGTH is the difference of two rounded edges, measured from the position it
//! hangs off, and rounding it on its own is a one-sample hole between clips that were butted
//! together (see [`TimeConv`]: the naive rule breaks 19 of 39 boundaries where the edge rule breaks
//! none). Which of the three a key is, and what a span is anchored on, is a fact about that key, so
//! it lives here once rather than at each of ~230 call sites.
//!
//! **Writing a start and a length together: THE START GOES FIRST.** A length is stored as the
//! seconds from where the clip begins, so `set_length` measures from whatever start is on the box at
//! the time. Set the length first and it is measured from the old position. This is the opposite of
//! the order a rate CONVERSION needs, which is why neither order is left to a call site to remember:
//! use `set_window` when both are changing.
//!
//! **A clip's sample length depends on where it sits, by one sample.** Moving a clip whose length is
//! 0.5 s can change its rendered length between two values, because both edges round independently.
//! That is not a defect: it keeps the clip's END where the seconds say it is, which is what the next
//! clip's start is butted against.
//!
//! Readers take the box; writers take the graph and the box's id, because a write is an undoable
//! edit.

use zonus_box::{BoxData, BoxGraph, Uuid};

use crate::schema::key;
use crate::time::{SampleCount, TimeConv};

fn seconds_of(b: &BoxData, key: &str) -> f64 {
    b.get_ref(key)
        .map_or(0.0, |v| if v.is_void() { 0.0 } else { v.to_double() })
}

fn seconds_on(g: &BoxGraph, id: Uuid, key: &str) -> f64 {
    g.get_box(id).map_or(0.0, |b| seconds_of(b, key))
}

/// A point in time: on the timeline, or into a clip's source.
fn position(b: &BoxData, key: &str, tc: &TimeConv) -> SampleCount {
    tc.to_samples(seconds_of(b, key))
}

fn set_position(g: &mut BoxGraph, id: Uuid, key: &str, samples: SampleCount, tc: &TimeConv) {
    g.set(id, key, tc.to_seconds(samples));
}

/// A length with no anchor: a fade, a trim, a crossfade. Same arithmetic as a position; a separate
/// name because it is a separate meaning.
fn duration(b: &BoxData, key: &str, tc: &TimeConv) -> SampleCount {
    tc.to_samples(seconds_of(b, key))
}

fn set_duration(g: &mut BoxGraph, id: Uuid, key: &str, samples: SampleCount, tc: &TimeConv) {
    g.set(id, key, tc.to_seconds(samples));
}

/// A length measured from `anchor_key`, so two spans that abut still abut.
fn span(b: &BoxData, anchor_key: &str, length_key: &str, tc: &TimeConv) -> SampleCount {
    tc.span_length(seconds_of(b, anchor_key), seconds_of(b, length_key))
}

fn set_span(
    g: &mut BoxGraph,
    id: Uuid,
    anchor_key: &str,
    length_key: &str,
    samples: SampleCount,
    tc: &TimeConv,
) {
    let anchor = seconds_on(g, id, anchor_key);
    g.set(id, length_key, tc.span_seconds(anchor, samples));
}

// --- where a clip, take or comp region sits on the timeline ---------------------------------
// A take's is 0: its placement comes from the comp group, and its window from the offset below.

pub fn start(b: &BoxData, tc: &TimeConv) -> SampleCount {
    position(b, key::START_SEC, tc)
}

pub fn set_start(g: &mut BoxGraph, id: Uuid, samples: SampleCount, tc: &TimeConv) {
    set_position(g, id, key::START_SEC, samples, tc);
}

/// How much of the source is visible, measured from `start`.
pub fn length(b: &BoxData, tc: &TimeConv) -> SampleCount {
    span(b, key::START_SEC, key::LENGTH_SEC, tc)
}

pub fn set_length(g: &mut BoxGraph, id: Uuid, samples: SampleCount, tc: &TimeConv) {
    set_span(g, id, key::START_SEC, key::LENGTH_SEC, samples, tc);
}

pub fn has_length(b: &BoxData) -> bool {
    b.has(key::LENGTH_SEC)
}

/// Both at once, in the order that makes the length mean what the caller meant.
pub fn set_window(
    g: &mut BoxGraph,
    id: Uuid,
    start_samples: SampleCount,
    length_samples: SampleCount,
    tc: &TimeConv,
) {
    set_start(g, id, start_samples, tc); // first: the length below is measured from it
    set_length(g, id, length_samples, tc);
}

/// Where the visible window begins inside the source. An engine-rate number like the rest: a clip's
/// media is presented at the engine's rate, whatever the file's own rate is.
pub fn offset(b: &BoxData, tc: &TimeConv) -> SampleCount {
    position(b, key::OFFSET_SEC, tc)
}

pub fn set_offset(g: &mut BoxGraph, id: Uuid, samples: SampleCount, tc: &TimeConv) {
    set_position(g, id, key::OFFSET_SEC, samples, tc);
}

/// A comp group's take length: the loop region's length, measured from its start.
pub fn loop_length(b: &BoxData, tc: &TimeConv) -> SampleCount {
    span(b, key::START_SEC, key::LOOP_LENGTH_SEC, tc)
}

pub fn set_loop_length(g: &mut BoxGraph, id: Uuid, samples: SampleCount, tc: &TimeConv) {
    set_span(g, id, key::START_SEC, key::LOOP_LENGTH_SEC, samples, tc);
}

/// The part of the source a looped clip repeats, `(start, length)` in source samples, as the
/// loop was switched on; None for a clip that names none (it repeats its source from its head to
/// its end, as C++ does).
pub fn loop_region(b: &BoxData, tc: &TimeConv) -> Option<(SampleCount, SampleCount)> {
    if seconds_of(b, key::LOOP_UNIT_SEC) <= 0.0 {
        return None;
    }
    let len = span(b, key::LOOP_START_SEC, key::LOOP_UNIT_SEC, tc);
    (len > 0).then(|| (position(b, key::LOOP_START_SEC, tc), len))
}

/// The loop's part of the source set (`length` 0: none, the C++ loop again).
pub fn set_loop_region(
    g: &mut BoxGraph,
    id: Uuid,
    start: SampleCount,
    length: SampleCount,
    tc: &TimeConv,
) {
    set_position(g, id, key::LOOP_START_SEC, start, tc);
    set_span(g, id, key::LOOP_START_SEC, key::LOOP_UNIT_SEC, length, tc);
}

pub fn set_region(
    g: &mut BoxGraph,
    id: Uuid,
    start_samples: SampleCount,
    length_samples: SampleCount,
    tc: &TimeConv,
) {
    set_start(g, id, start_samples, tc);
    set_loop_length(g, id, length_samples, tc);
}

// --- durations: lengths with nothing either side to stay flush with -------------------------

macro_rules! durations {
    ($($(#[$doc:meta])* $get:ident, $set:ident, $key:path;)*) => {$(
        $(#[$doc])*
        pub fn $get(b: &BoxData, tc: &TimeConv) -> SampleCount {
            duration(b, $key, tc)
        }
        pub fn $set(g: &mut BoxGraph, id: Uuid, n: SampleCount, tc: &TimeConv) {
            set_duration(g, id, $key, n, tc);
        }
    )*};
}

durations! {
    fade_in, set_fade_in, key::FADE_IN_SEC;
    fade_out, set_fade_out, key::FADE_OUT_SEC;
    xfade, set_xfade, key::XFADE_SEC;
    trim_l, set_trim_l, key::TAKE_TRIM_L_SEC;
    trim_r, set_trim_r, key::TAKE_TRIM_R_SEC;
    /// A take's shift from the region start. Signed: a take can sit earlier than the region.
    slide, set_slide, key::TAKE_SLIDE_SEC;
    /// A take's UNSTRETCHED visible length, captured when follow-tempo was switched on.
    orig_len, set_orig_len, key::FOLLOW_ORIG_LEN_SEC;
}

pub fn has_fade_in(b: &BoxData) -> bool {
    b.has(key::FADE_IN_SEC)
}

pub fn has_fade_out(b: &BoxData) -> bool {
    b.has(key::FADE_OUT_SEC)
}

pub fn has_orig_len(b: &BoxData) -> bool {
    b.has(key::FOLLOW_ORIG_LEN_SEC)
}
