//! The insert section's arithmetic (the C++ `app/MixerInsertLayout`): how tall a slot is and what
//! a drag on its edge does. The header is fixed, the graph is per effect, and the COLUMN is the same
//! on every strip -- the tallest strip's -- so the faders line up and can be read across. The
//! previews drawn in it are the devices' (P4); the slots and their heights are here.

/// The slot's own row, carrying the plug-in's name; never dragged.
pub const HEADER_HEIGHT: i32 = 18;
/// The smallest a mini graph may be and still be a picture.
pub const MIN_GRAPH_HEIGHT: i32 = 20;
/// Zero is reachable: dragging a graph shut is switching it off, and the same edge reopens it.
pub const MIN_PREVIEW_HEIGHT: i32 = 0;
pub const MAX_PREVIEW_HEIGHT: i32 = 160;
pub const DEFAULT_PREVIEW_HEIGHT: i32 = 40;
/// The shortest a fader may be squeezed to: when the column and the fader compete, the column yields.
pub const MIN_FADER_HEIGHT: i32 = 56;

/// The stored height, or the default when nothing was stored; 0 IS a stored value (shut).
pub fn preview_height_or(stored: Option<i32>) -> i32 {
    stored.map_or(DEFAULT_PREVIEW_HEIGHT, |h| {
        h.clamp(MIN_PREVIEW_HEIGHT, MAX_PREVIEW_HEIGHT)
    })
}

/// The fixed header, plus this effect's graph when it has one switched on.
pub fn slot_height(preview_height: i32, graph_on: bool) -> i32 {
    HEADER_HEIGHT + if graph_on { preview_height.max(0) } else { 0 }
}

/// The picture gets ALL of the preview; below the minimum there is none and the slot is its header.
pub fn graph_height(preview_height: i32) -> i32 {
    if preview_height >= MIN_GRAPH_HEIGHT {
        preview_height
    } else {
        0
    }
}

/// A drag on a preview's bottom edge, 1:1 with the cursor.
pub fn drag_preview_height(start_height: i32, dy: i32) -> i32 {
    (start_height + dy).clamp(MIN_PREVIEW_HEIGHT, MAX_PREVIEW_HEIGHT)
}

/// The column capped at the room the strip has after everything not negotiable; positions that no
/// longer fit become the `+N more` the last visible slot says.
pub fn clamp_column_height(natural: i32, room_for_column: i32) -> i32 {
    natural.clamp(0, room_for_column.max(0))
}

/// How many positions fit in `height`, counted: the cap can cut the column anywhere.
pub fn slots_that_fit(height: i32, slots: i32, graphs_on: bool, preview_heights: &[i32]) -> i32 {
    let mut used = 0;
    let mut n = 0;
    for i in 0..slots.max(0) as usize {
        let preview = if graphs_on {
            preview_heights.get(i).map_or(0, |h| (*h).max(0))
        } else {
            0
        };
        let cost = HEADER_HEIGHT + preview;
        if used + cost > height {
            break;
        }
        used += cost;
        n += 1;
    }
    n
}

/// One strip's NATURAL column: what its own plug-ins ask for (one preview per FILLED position;
/// empty ones are a bare header each). Every strip is given the tallest of these.
pub fn natural_column_height(slots: i32, graphs_on: bool, preview_heights: &[i32]) -> i32 {
    let mut h = slots * HEADER_HEIGHT;
    if graphs_on {
        h += preview_heights
            .iter()
            .take(slots.max(0) as usize)
            .map(|p| (*p).max(0))
            .sum::<i32>();
    }
    h
}

/// How the master column divides the band above its fader: exactly as TALL as a track's, with the
/// monitor controls where a track has pan and buttons, the loudness under them, then the routing
/// row and the inserts. The column gives up what the controls need, the loudness goes next, and
/// only when even the monitor controls do not fit does the band grow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MasterReserve {
    /// The monitor controls, plus the loudness when it is kept.
    pub controls: i32,
    pub loudness: bool,
    /// The master's own insert column.
    pub column: i32,
    /// The whole band above the fader, gap included.
    pub total: i32,
}

pub fn master_reserve(
    track_above_routing: i32,
    routing_row: i32,
    column_h: i32,
    gap: i32,
    monitor_h: i32,
    loudness_h: i32,
) -> MasterReserve {
    let mut controls = track_above_routing.max(monitor_h);
    let mut loudness = true;
    let mut column = column_h - (controls - track_above_routing);
    if controls < monitor_h + loudness_h {
        let extra = monitor_h + loudness_h - controls;
        if column >= extra {
            controls += extra;
            column -= extra;
        } else {
            loudness = false;
        }
    }
    let column = column.max(0);
    MasterReserve {
        controls,
        loudness,
        column,
        total: controls + routing_row + column + gap,
    }
}
