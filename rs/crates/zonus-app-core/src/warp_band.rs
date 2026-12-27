//! A clip's warp-marker band (C++ `ArrangementViewPaintWarp`, W-2), as data: where the band is,
//! where each marker stands, the rate of the span on each side of it, and which labels have room.
//! The band is grabbed at the TOP of the clip, deliberately: the body is already a move drag.
//!
//! Every x goes through the same timeline-to-pixel mapping the playhead is drawn through, so a
//! marker and the playhead agree by construction (C++ `warpMarkerX`'s lesson).

use zonus_model::project::WarpMarker;

/// The band: 11 px under the 15 px name header, the clip's width less 2 px a side.
pub const BAND_TOP: f32 = 15.0;
pub const BAND_HEIGHT: f32 = 11.0;
/// The diamond's half-diagonal.
pub const DIAMOND: f32 = 4.0;
/// How near a marker counts as under the pointer, in pixels.
pub const GRAB_PX: f32 = 5.0;
/// A rate label needs this much room, and takes at most `LABEL_MAX`.
const LABEL_MIN: f32 = 34.0;
pub const LABEL_MAX: f32 = 46.0;

/// Which way a span runs: the colour says which way at a glance, the label how much.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RateTone {
    /// Within half a percent of 1: no claim either way.
    Unchanged,
    /// Stretched (> 1).
    Slower,
    /// Compressed (< 1).
    Faster,
}

pub fn tone(rate: f64) -> RateTone {
    if (rate - 1.0).abs() < 0.005 {
        RateTone::Unchanged
    } else if rate > 1.0 {
        RateTone::Slower
    } else {
        RateTone::Faster
    }
}

/// "1.25x".
pub fn rate_text(rate: f64) -> String {
    format!("{rate:.2}x")
}

/// A rate written at strip x `x`, `width` wide at most.
#[derive(Clone, Debug, PartialEq)]
pub struct RateLabel {
    pub x: f32,
    pub width: f32,
    pub rate: f64,
}

/// One marker on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct WarpMark {
    /// Its index among the clip's markers.
    pub index: usize,
    pub x: f32,
    /// Placed by follow-tempo: a thin line in its rate's colour, no handle (it cannot be grabbed).
    pub generated: bool,
    /// The spans arriving at it and leaving it: each half of the diamond.
    pub rate_in: f64,
    pub rate_out: f64,
    /// Being dragged.
    pub active: bool,
    pub label: Option<RateLabel>,
}

/// The band of one clip, in strip pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WarpBand {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Where the clip's body ends: the lines run down to it.
    pub bottom: f32,
    pub marks: Vec<WarpMark>,
    /// The span from the clip's start to the first marker, written at the left edge.
    pub head: Option<RateLabel>,
}

/// What the band needs of one clip: its rectangle, its window in its own media, its markers (the
/// previewed set while one is dragged) and their rates.
pub struct BandInput<'a> {
    /// The clip's rectangle in strip pixels.
    pub rect: (f32, f32, f32, f32),
    /// The window's offset into the media, in samples.
    pub offset: i64,
    /// How long the window is.
    pub length: i64,
    pub markers: &'a [WarpMarker],
    /// The rate of span `i` (-1: the head before the first marker), `Project::warp_segment_rate`.
    pub rate: &'a dyn Fn(i32) -> f64,
    /// Strip x of a position in the clip's window (0 = its left edge).
    pub x_of: &'a dyn Fn(i64) -> f32,
    pub show_generated: bool,
    /// The marker being dragged, if one of this clip's is.
    pub dragging: Option<usize>,
}

/// The band's rectangle over a clip at `rect` (C++ `warpBandOf`), empty: what a press hits on a
/// clip nobody has warped yet, so ⇧ can put the first marker there.
pub fn frame(rect: (f32, f32, f32, f32)) -> WarpBand {
    let (cx, cy, cw, ch) = rect;
    WarpBand {
        x: cx + 2.0,
        y: cy + 2.0 + BAND_TOP,
        w: (cw - 4.0).max(0.0),
        h: BAND_HEIGHT,
        bottom: cy + ch - 2.0,
        ..Default::default()
    }
}

/// The band, or None: no markers, none visible (the generated ones hidden), or a clip too narrow.
/// A clip nobody has warped looks exactly as it always did.
pub fn band(input: &BandInput) -> Option<WarpBand> {
    let (cx, _, cw, _) = input.rect;
    let visible = |m: &WarpMarker| input.show_generated || !m.automatic;
    if input.markers.is_empty() || cw <= 4.0 || !input.markers.iter().any(visible) {
        return None;
    }
    let (x, w) = (cx + 2.0, cw - 4.0);
    let right = x + w;
    // A marker's dst is an output position in the clip's own media: on screen only inside the
    // window, and only on the drawn part of the clip.
    let x_at = |dst: i64| -> Option<f32> {
        let rel = dst - input.offset;
        if rel < 0 || rel > input.length {
            return None;
        }
        let mx = (input.x_of)(rel).round();
        (mx >= x && mx <= right).then_some(mx)
    };
    let next_visible_x = |i: usize| {
        (input.markers[i + 1..].iter())
            .find(|m| visible(m))
            .map_or(right, |m| x_at(m.dst).unwrap_or(right))
    };
    let mut marks = Vec::new();
    for (i, m) in input.markers.iter().enumerate() {
        if !visible(m) {
            continue;
        }
        let Some(mx) = x_at(m.dst) else { continue };
        let rate_out = (input.rate)(i as i32);
        // A handle's label clears its diamond; a generated mark's can start closer. The room runs
        // from the line to the next VISIBLE marker: one cut short by a hidden neighbour would read
        // as a layout bug.
        // (C++ measures a handle's room past the diamond's half and starts its text 3 px later.)
        let (clearance, reach) = if m.automatic {
            (3.0, 3.0)
        } else {
            (DIAMOND + 3.0, DIAMOND)
        };
        let room = next_visible_x(i) - mx - reach - 4.0;
        marks.push(WarpMark {
            index: i,
            x: mx,
            generated: m.automatic,
            rate_in: (input.rate)(i as i32 - 1),
            rate_out,
            active: input.dragging == Some(i),
            label: (room >= LABEL_MIN).then(|| RateLabel {
                x: mx + clearance,
                width: room.min(LABEL_MAX),
                rate: rate_out,
            }),
        });
    }
    // The head: from the clip's start to the first marker, written at the left edge. Measured
    // straight through the mapping, which says which side of the clip it went off.
    let first = (input.x_of)(input.markers[0].dst - input.offset).round();
    let left = x + 3.0;
    let room = first.min(right) - left - 6.0;
    let head = (room >= LABEL_MIN).then(|| RateLabel {
        x: left,
        width: room.min(LABEL_MAX),
        rate: (input.rate)(-1),
    });
    Some(WarpBand {
        marks,
        head,
        ..frame(input.rect)
    })
}

/// The hand-placed marker within `GRAB_PX` of strip x `px`, nearest first (C++ `warpMarkerAt`): a
/// generated one is never grabbable -- it belongs to a tempo point.
pub fn marker_at(band: &WarpBand, px: f32) -> Option<usize> {
    (band.marks.iter())
        .filter(|m| !m.generated)
        .map(|m| ((m.x - px).abs(), m.index))
        .filter(|(d, _)| *d <= GRAB_PX)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, i)| i)
}
