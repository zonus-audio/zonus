//! The mixer strip's send section as geometry (the C++ `app/MixerSendLayout`): a slot per send under
//! the insert column, the same height as an insert header, carrying the target's name, the level
//! as a bar along its bottom and the dB on its right.

use crate::geometry::Rect;
use crate::typed_number::round_to_int;

/// A position: the insert header's height, so the two columns read as one.
pub const SLOT_HEIGHT: i32 = 18;
/// Between the insert column and the first send.
pub const GAP_ABOVE: i32 = 2;
/// A reverb and a delay; more say `+N more`.
pub const DEFAULT_SLOTS: i32 = 2;
pub const MAX_SLOTS: i32 = 8;

/// The leading edge, green: the colour S/R uses for "leaves".
pub const EDGE_W: i32 = 2;
/// The level, as a bar along the bottom of the slot.
pub const BAR_H: i32 = 2;
/// "-14.0" right-aligned.
pub const DB_W: i32 = 28;
/// Narrower than this, the name gets the room instead.
pub const MIN_WIDTH_FOR_DB: i32 = 76;

/// Vertical travel from silence to the top (`send_level::dragged`): a slot is a bigger target than
/// the send list's 120 px knob, so a little less touchy.
pub const DRAG_PIXELS_FOR_FULL_RANGE: i32 = 150;
/// With Shift: the same move, a quarter of the change.
pub const FINE_DRAG_FACTOR: i32 = 4;

/// The section's height for `positions`, its gap included; 0 for none.
pub fn section_height(positions: i32) -> i32 {
    if positions > 0 {
        GAP_ABOVE + positions.min(MAX_SLOTS) * SLOT_HEIGHT
    } else {
        0
    }
}

/// What a position shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Content {
    #[default]
    Empty,
    Send(usize),
    /// How many sends this last position stands for.
    More(i32),
}

/// Position `position` of `positions` on a track with `send_count` sends: the LAST position says
/// how many did not fit, or a list cut off at a fixed length would read as all of them.
pub fn content_at(position: i32, positions: i32, send_count: i32) -> Content {
    if position < 0 || position >= positions {
        return Content::Empty;
    }
    if position == positions - 1 && send_count > positions {
        return Content::More(send_count - positions + 1);
    }
    if position < send_count {
        return Content::Send(position as usize);
    }
    Content::Empty
}

/// The positions laid out in `area`: under the gap, ONLY AS MANY AS FIT (a short strip loses
/// positions, never its fader), each inset by a pixel like the insert slots.
pub fn layout_slots(mut area: Rect, positions: i32) -> Vec<Rect> {
    let mut out = Vec::new();
    if positions <= 0 || area.h < GAP_ABOVE + SLOT_HEIGHT {
        return out;
    }
    area.cut_top(GAP_ABOVE);
    for _ in 0..positions.min(MAX_SLOTS) {
        if area.h < SLOT_HEIGHT {
            break;
        }
        out.push(area.cut_top(SLOT_HEIGHT).reduced(1, 1));
    }
    out
}

/// The parts of one slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub edge: Rect,
    pub tag: Rect,
    pub name: Rect,
    pub db: Rect,
    pub bar: Rect,
}

/// One letter ("M") or a short word ("pre", "pFX"); 0 for a post-fader unmuted send, which says
/// nothing and so takes no room.
pub fn tag_width_for(characters: i32) -> i32 {
    match characters {
        c if c <= 0 => 0,
        1 => 12,
        _ => 22,
    }
}

pub fn parts_of(slot: Rect, tag_width: i32) -> Parts {
    let mut p = Parts::default();
    let mut r = slot;
    p.edge = r.cut_left(EDGE_W);
    p.bar = Rect::new(r.x, slot.bottom() - BAR_H - 1, r.w - 1, BAR_H);
    let mut content = r.without_left(3).without_right(3).without_bottom(BAR_H + 1);
    if tag_width > 0 {
        let w = tag_width.min(content.w / 2);
        p.tag = content.cut_left(w).reduced(0, 3);
        content.cut_left(2);
    }
    if slot.w >= MIN_WIDTH_FOR_DB {
        p.db = content.cut_right(DB_W);
    }
    p.name = content;
    p
}

/// How much of the bar a level fills, from its position along the control (0..1).
pub fn bar_fill(bar: &Rect, proportion: f32) -> i32 {
    round_to_int(f64::from(bar.w as f32 * proportion.clamp(0.0, 1.0)))
}
