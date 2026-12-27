//! The helpers the clip operations share (the graph half of `ProjectClipsInternal.h`): the stretch
//! ratio, warp markers, and the media registry lookup. The warp map and the beat frame join this
//! with the stretch and warp operations. The runtime half
//! (`applyClipBox`) builds engine clips and comes with the engine.

use zonus_box::{BoxData, BoxGraph, Object, Uuid, Value};

use crate::boxtime;
use crate::schema::key;
use crate::time::TimeConv;

/// One warp marker: pins a SOURCE sample to an OUTPUT sample, so the stretch varies across a clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WarpMarker {
    pub src: i64,
    pub dst: i64,
    /// Placed by follow-tempo from a tempo point rather than by hand; regenerated whenever the tempo
    /// changes, and dragging one turns it into a hand-placed one.
    pub automatic: bool,
    /// The tempo-map beat it sits on, or -1 for none. Beat 0.0 is a real place on the grid, so it
    /// cannot double as the sentinel.
    pub beat: f64,
}

impl Default for WarpMarker {
    fn default() -> Self {
        Self {
            src: 0,
            dst: 0,
            automatic: false,
            beat: -1.0,
        }
    }
}

/// The ratio a clip box asks for. Absent means 1.0, which is why the key is never written by
/// default: an older project has no `stretchRatio` and loads bit-identically.
pub fn box_stretch_ratio(b: &BoxData) -> f64 {
    match b.get_ref(key::STRETCH_RATIO) {
        None => 1.0,
        Some(v) => {
            let r = v.to_double();
            if r > 0.0 { r } else { 1.0 }
        }
    }
}

/// Semitones the clip is transposed by; absent means 0.
pub fn box_transpose(b: &BoxData) -> f64 {
    b.get_ref(key::TRANSPOSE).map_or(0.0, Value::to_double)
}

pub fn box_formants(b: &BoxData) -> bool {
    b.get(key::PRESERVE_FORMANTS).to_bool()
}

pub fn same_ratio(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1.0e-9
}

fn prop_or(v: &Value, k: &str, default: Value) -> Value {
    v.as_object()
        .and_then(|o| o.get(k))
        .cloned()
        .unwrap_or(default)
}

/// The box's warp markers in samples, sorted by source; a marker with a negative edge is dropped.
pub fn read_warp_markers(b: &BoxData, tc: &TimeConv) -> Vec<WarpMarker> {
    let mut out: Vec<WarpMarker> = b
        .get(key::WARP_MARKERS)
        .as_array()
        .unwrap_or(&[])
        .iter()
        .map(|v| WarpMarker {
            src: tc.to_samples(prop_or(v, "srcSec", 0.0.into()).to_double()),
            dst: tc.to_samples(prop_or(v, "dstSec", 0.0.into()).to_double()),
            automatic: prop_or(v, "auto", false.into()).to_bool(),
            beat: prop_or(v, "beat", (-1.0).into()).to_double(),
        })
        .filter(|m| m.src >= 0 && m.dst >= 0)
        .collect();
    out.sort_by_key(|m| m.src);
    out
}

/// `auto` is written only when set (absent means hand-placed), `beat` only when captured.
pub fn write_warp_markers(tc: &TimeConv, markers: &[WarpMarker]) -> Value {
    markers
        .iter()
        .map(|m| {
            let mut o = Object::new()
                .with("srcSec", tc.to_seconds(m.src))
                .with("dstSec", tc.to_seconds(m.dst));
            if m.automatic {
                o = o.with("auto", true);
            }
            if m.beat >= 0.0 {
                o = o.with("beat", m.beat);
            }
            o.into()
        })
        .collect()
}

/// Writes a new ratio and moves the window and the markers' `dst` with it (they are in the domain
/// the window is). **The caller owns the transaction**: a stretch the user asked for is its own
/// undo step, one a tempo edit caused belongs inside that edit's step. False when nothing changed.
pub fn apply_stretch_ratio_to_box(g: &mut BoxGraph, clip: Uuid, tc: &TimeConv, ratio: f64) -> bool {
    let Some(b) = g.get_box(clip) else {
        return false;
    };
    let clamped = ratio.clamp(0.05, 20.0);
    let current = box_stretch_ratio(b);
    if same_ratio(clamped, current) {
        return false;
    }
    // The window is in timeline samples, so it already carries the OLD ratio: it moves by the ratio
    // between the two. `src` is untouched: the source did not move.
    let rescale = clamped / current;
    let offset = boxtime::offset(b, tc);
    let length = boxtime::length(b, tc);
    let markers = read_warp_markers(b, tc);
    let region = boxtime::loop_region(b, tc);
    let scaled = |n: i64| (n as f64 * rescale).round() as i64;
    g.set(clip, key::STRETCH_RATIO, clamped);
    boxtime::set_offset(g, clip, scaled(offset), tc);
    boxtime::set_length(g, clip, scaled(length), tc);
    // The loop's part is in the window's samples too.
    if let Some((start, len)) = region {
        boxtime::set_loop_region(g, clip, scaled(start), scaled(len), tc);
    }
    if !markers.is_empty() {
        let moved: Vec<WarpMarker> = markers
            .into_iter()
            .map(|m| WarpMarker {
                dst: (m.dst as f64 * rescale).round() as i64,
                ..m
            })
            .collect();
        g.set(clip, key::WARP_MARKERS, write_warp_markers(tc, &moved));
    }
    true
}

/// The rate the media registry records for a source file, 0 when it has none.
pub fn read_media_rate(root: &BoxData, file: &str) -> f64 {
    if file.is_empty() {
        return 0.0;
    }
    root.get(key::MEDIA_SOURCES)
        .as_array()
        .unwrap_or(&[])
        .iter()
        .find(|v| prop_or(v, "file", "".into()).to_text() == file)
        .map_or(0.0, |v| prop_or(v, "sampleRate", 0.0.into()).to_double())
}

// --- the warp map ------------------------------------------------------------------------------

/// Two markers closer than this (20 ms at 48 kHz, on both axes) would be a division by zero or a
/// segment running backwards.
pub const MIN_WARP_GAP: i64 = 960;

/// A clip window's own frame of reference, converting between a marker's OUTPUT position and the
/// timeline beat it sits on. One struct so the two directions cannot drift apart by a term.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClipBeats {
    pub start_sec: f64,
    pub sr: f64,
    pub offset_out: i64,
}

impl ClipBeats {
    pub fn valid(&self) -> bool {
        self.sr > 0.0
    }

    pub fn beat_of(&self, m: &crate::tempo_map::TempoMap, dst: i64) -> f64 {
        m.time_to_beat(self.start_sec + (dst - self.offset_out) as f64 / self.sr)
    }

    pub fn dst_of(&self, m: &crate::tempo_map::TempoMap, beat: f64) -> i64 {
        self.offset_out + ((m.beat_to_time(beat) - self.start_sec) * self.sr).round() as i64
    }
}

pub fn beat_frame_of(b: &BoxData, sr: f64) -> ClipBeats {
    if sr <= 0.0 {
        return ClipBeats::default();
    }
    let tc = TimeConv::new(sr);
    ClipBeats {
        start_sec: boxtime::start(b, &tc) as f64 / sr,
        sr,
        offset_out: boxtime::offset(b, &tc),
    }
}

/// C++ `WarpMarker::operator==`: beats equal within 1e-9.
pub fn same_markers(a: &[WarpMarker], b: &[WarpMarker]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.src == y.src
                && x.dst == y.dst
                && x.automatic == y.automatic
                && (x.beat - y.beat).abs() <= 1.0e-9
        })
}

/// What happens OUTSIDE the outermost markers: the stretcher's key-frame map constrains only the
/// points it names, so the head runs at `front.dst / front.src` and the tail at whatever is left
/// over, NOT at the slope of the adjacent segment (extrapolating that moved audio by 0.44 peak).
pub struct WarpEnds {
    pub head: f64,
    pub tail: f64,
}

pub fn warp_end_slopes(m: &[WarpMarker], ratio: f64, media_len: i64) -> WarpEnds {
    let mut e = WarpEnds {
        head: ratio,
        tail: ratio,
    };
    let (Some(first), Some(last)) = (m.first(), m.last()) else {
        return e;
    };
    if media_len <= 0 {
        return e;
    }
    if first.src > 0 {
        e.head = first.dst as f64 / first.src as f64;
    }
    let total_out = (media_len as f64 * ratio).round() as i64;
    if media_len > last.src && total_out > last.dst {
        e.tail = (total_out - last.dst) as f64 / (media_len - last.src) as f64;
    }
    e
}

/// The beats that get a marker: every tempo point inside the clip and, across any segment that
/// RAMPS, one per beat (a ramp is a curve and a straight chord between two markers is not). Laid out
/// in the POINTS' beats and handed back in GRID beats; only what falls strictly inside the window.
pub fn follow_tempo_beats(
    map: &crate::tempo_map::TempoMap,
    grid_start_beat: f64,
    beats: f64,
) -> Vec<f64> {
    let start = map.point_beat_for_grid_beat(grid_start_beat);
    let end = start + beats;
    let pts = map.points();
    let mut out: Vec<f64> = Vec::new();
    for i in 0..pts.len() {
        out.push(pts[i].beat);
        if i > 0 && pts[i].ramp {
            let mut b = pts[i - 1].beat.max(start).floor() + 1.0;
            let ramp_end = pts[i].beat.min(end);
            while b < ramp_end {
                out.push(b);
                b += 1.0;
            }
        }
    }
    let mut b = start.floor() + 1.0;
    while b < end {
        let here = map.tempo_at(map.grid_beat_for_point_beat(b));
        let before = map.tempo_at(map.grid_beat_for_point_beat(b - 1.0));
        if (here - before).abs() > 1.0e-9 {
            out.push(b);
        }
        b += 1.0;
    }
    out.sort_by(f64::total_cmp);
    out.dedup();
    out.retain(|b| *b > start + 1.0e-9 && *b < end - 1.0e-9);
    out.iter()
        .map(|b| map.grid_beat_for_point_beat(*b))
        .collect()
}

/// Clears the GENERATED markers out of the span a drag is free in: between the hand-placed
/// neighbours, or the window's edges (index 0 and the last, which stay).
pub fn free_span_around(input: Vec<WarpMarker>, index: i32) -> Vec<WarpMarker> {
    if index < 0 || index as usize >= input.len() {
        return input;
    }
    let index = index as usize;
    let (mut lo, mut hi) = (0usize, input.len() - 1);
    for i in (1..index).rev() {
        if !input[i].automatic {
            lo = i;
            break;
        }
    }
    for (i, m) in input
        .iter()
        .enumerate()
        .take(input.len() - 1)
        .skip(index + 1)
    {
        if !m.automatic {
            hi = i;
            break;
        }
    }
    input
        .into_iter()
        .enumerate()
        .filter(|(i, m)| !(*i > lo && *i < hi && m.automatic))
        .map(|(_, m)| m)
        .collect()
}

/// Sorted by source with whatever cannot fit dropped, so what comes back is a MAP. A collision
/// between a generated and a hand-placed marker is resolved in favour of the person.
pub fn resolve_warp_collisions(mut input: Vec<WarpMarker>) -> Vec<WarpMarker> {
    input.sort_by_key(|m| m.src);
    let mut out: Vec<WarpMarker> = Vec::new();
    let room = |out: &[WarpMarker], m: &WarpMarker| {
        out.last()
            .is_none_or(|l| m.src - l.src >= MIN_WARP_GAP && m.dst - l.dst >= MIN_WARP_GAP)
    };
    for m in input {
        while !m.automatic && out.last().is_some_and(|l| l.automatic) && !room(&out, &m) {
            out.pop();
        }
        if room(&out, &m) {
            out.push(m);
        }
    }
    out
}

/// Whether the markers describe an actual BEND or merely restate `dst = src * ratio`.
pub fn markers_bend(m: &[WarpMarker], ratio: f64) -> bool {
    m.iter()
        .any(|k| (k.dst as f64 - k.src as f64 * ratio).abs() > 2.0)
}

/// Output to source through the markers (the inverse walk).
pub fn map_output_to_source(
    m: &[WarpMarker],
    dst: i64,
    fallback_ratio: f64,
    media_len: i64,
) -> i64 {
    let safe = fallback_ratio.max(1.0e-6);
    let (Some(first), Some(last)) = (m.first(), m.last()) else {
        return (dst as f64 / safe).round() as i64;
    };
    let ends = warp_end_slopes(m, safe, media_len);
    let slope = |i: usize| {
        let dd = (m[i + 1].dst - m[i].dst) as f64;
        let ds = (m[i + 1].src - m[i].src) as f64;
        if ds > 0.0 && dd > 0.0 { dd / ds } else { safe }
    };
    if dst <= first.dst {
        return first.src + ((dst - first.dst) as f64 / ends.head.max(1.0e-6)).round() as i64;
    }
    for i in 0..m.len() - 1 {
        if dst <= m[i + 1].dst {
            return m[i].src + ((dst - m[i].dst) as f64 / slope(i)).round() as i64;
        }
    }
    last.src + ((dst - last.dst) as f64 / ends.tail.max(1.0e-6)).round() as i64
}

/// Source to output through the markers, the head and tail at the slopes the stretcher uses.
pub fn map_through_warp(m: &[WarpMarker], src: i64, fallback_ratio: f64, media_len: i64) -> i64 {
    let (Some(first), Some(last)) = (m.first(), m.last()) else {
        return (src as f64 * fallback_ratio).round() as i64;
    };
    let ends = warp_end_slopes(m, fallback_ratio.max(1.0e-6), media_len);
    let slope = |i: usize| {
        let ds = (m[i + 1].src - m[i].src) as f64;
        if ds > 0.0 {
            (m[i + 1].dst - m[i].dst) as f64 / ds
        } else {
            fallback_ratio
        }
    };
    if src <= first.src {
        return first.dst + ((src - first.src) as f64 * ends.head).round() as i64;
    }
    for i in 0..m.len() - 1 {
        if src <= m[i + 1].src {
            return m[i].dst + ((src - m[i].src) as f64 * slope(i)).round() as i64;
        }
    }
    last.dst + ((src - last.src) as f64 * ends.tail).round() as i64
}
