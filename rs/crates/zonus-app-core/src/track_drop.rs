//! A header drag's drop, decided in rows on screen (the C++ `TrackLayout.h` drop helpers and
//! `TrackHeaderColumn::dropSlotAndDepthAt` / `parentForDrop`): which gap between lanes a point
//! means, how deep the track lands there (the pointer's x picks it, at most one level under the
//! track above), and the move that makes it so -- in the project under the default layout, in the
//! layout under a named one.

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::track_layouts::{self as lay, Scope};

use crate::track_layout::{LaneRow, TrackRows};
use crate::typed_number::round_to_int;

/// Pixels of x per level of nesting a drop asks for.
pub const DEPTH_STEP_PX: f64 = 18.0;

/// How many lanes at the top cannot be moved: the master's, when it is shown.
pub fn pinned_lanes(rows: &TrackRows, lanes: &[LaneRow]) -> usize {
    lanes
        .iter()
        .take_while(|l| !rows.tracks[l.index].caps.can_be_reordered())
        .count()
}

/// The gap a drop at content y means: 0 above the first lane, `lanes.len()` below the last; by the
/// lane's midpoint, and never above the pinned lanes.
pub fn drop_slot_at_y(lanes: &[LaneRow], y: i32, pinned: usize) -> usize {
    let mut slot = lanes.len();
    for l in lanes {
        if y < l.top + l.height {
            slot = if y > l.top + l.height / 2 {
                l.row + 1
            } else {
                l.row
            };
            break;
        }
    }
    slot.clamp(pinned.min(lanes.len()), lanes.len())
}

/// The content y the drop line for `slot` is drawn at.
pub fn slot_top(lanes: &[LaneRow], slot: usize) -> i32 {
    match lanes.get(slot) {
        Some(l) => l.top,
        None => lanes.last().map_or(0, |l| l.top + l.height),
    }
}

/// Where an item moving from `from` lands when dropped just before the item at `before` (None:
/// after the last) in a list of `size` it is erased from first.
pub fn drop_position(from: Option<usize>, before: Option<usize>, size: usize) -> usize {
    match before {
        None => size.saturating_sub(1),
        Some(b) => b - usize::from(from.is_some_and(|f| f < b)),
    }
}

/// The track just above `slot`, the moving one skipped: what bounds the drop's depth.
fn track_above(
    rows: &TrackRows,
    lanes: &[LaneRow],
    slot: usize,
    pinned: usize,
    moving: Uuid,
) -> Option<usize> {
    (pinned..slot.min(lanes.len()))
        .rev()
        .map(|r| lanes[r].index)
        .find(|&i| rows.tracks[i].id != moving)
}

/// The gap and the depth a drop at content (x, y) means, for the track `moving`.
pub fn drop_slot_and_depth(
    rows: &TrackRows,
    lanes: &[LaneRow],
    x: f64,
    y: i32,
    moving: Uuid,
) -> (usize, usize) {
    let pinned = pinned_lanes(rows, lanes);
    let slot = drop_slot_at_y(lanes, y, pinned);
    let max_depth =
        track_above(rows, lanes, slot, pinned, moving).map_or(0, |a| rows.ancestors(a).len() + 1);
    let depth = round_to_int(x / DEPTH_STEP_PX).max(0) as usize;
    (slot, depth.min(max_depth))
}

/// The folder a drop at `slot` and `depth` puts the track in: the ancestor of the track above at
/// depth - 1; nil at depth 0 or with nothing above.
pub fn parent_for_drop(
    rows: &TrackRows,
    lanes: &[LaneRow],
    slot: usize,
    depth: usize,
    moving: Uuid,
) -> Uuid {
    let pinned = pinned_lanes(rows, lanes);
    let Some(mut p) = track_above(rows, lanes, slot, pinned, moving) else {
        return Uuid::nil();
    };
    if depth == 0 {
        return Uuid::nil();
    }
    loop {
        if rows.ancestors(p).len() < depth {
            return rows.tracks[p].id;
        }
        match rows.find(rows.tracks[p].parent) {
            Some(up) => p = up,
            None => return Uuid::nil(),
        }
    }
}

/// Drops `track` at `slot` among `lanes`: just before the lane there, or after the last. Under the
/// default layout the track moves in the project, into `parent`; under a named layout only its row
/// in that layout moves (a layout reorders lanes, it does not restructure the project).
pub fn drop_track_at(
    project: &mut Project,
    rows: &TrackRows,
    lanes: &[LaneRow],
    track: Uuid,
    slot: usize,
    parent: Uuid,
) {
    let before = lanes.get(slot).map(|l| rows.tracks[l.index].id);
    if let Some(active) = project.active_track_layout(Scope::Arrangement) {
        let mut edited = active.clone();
        edited.entries = lay::reconcile(&active, &project.track_box_ids_in_order());
        let mut from = None;
        let mut at = None;
        for (i, e) in edited.entries.iter().enumerate() {
            if e.is_separator() {
                continue;
            }
            if e.track == track {
                from = Some(i);
            }
            if Some(e.track) == before {
                at = Some(i);
            }
        }
        let Some(from) = from else { return };
        let n = edited.entries.len();
        let to = drop_position(Some(from), at, n).min(n.saturating_sub(1));
        if to != from {
            lay::move_entry(&mut edited.entries, from as i32, to as i32);
            project.save_track_layout(&edited);
        }
        return;
    }
    let ids: Vec<Uuid> = rows.tracks.iter().map(|t| t.id).collect();
    let from = ids.iter().position(|&i| i == track);
    let at = before.and_then(|b| ids.iter().position(|&i| i == b));
    if from.is_none() {
        return;
    }
    project.move_track_to(track, drop_position(from, at, ids.len()) as i64, parent);
}
