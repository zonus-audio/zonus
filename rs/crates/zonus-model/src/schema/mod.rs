//! The project schema: typed helpers over the generic boxes (the port of `ProjectSchema.h`).
//!
//! There is no code generation: a box type is a name, its properties are keys (see [`keys`]), and
//! these functions are the one place each kind of box is built. Builders that take a graph and no
//! transaction of their own assume the caller has opened one, so a larger edit stays one undo step;
//! the `add_*` front doors open their own (transactions nest, so they also compose).
//!
//! Every value is written with the type C++ writes: an int where C++ has an int, a double where it
//! has a double. The fingerprint of the undo log sees the difference between `1` and `1.0`, and the
//! oracle test `builders_make_the_boxes_cpp_makes` checks every key against the corpus.

mod clips;
mod keys;

pub use clips::*;
pub use keys::*;

use zonus_box::{BoxData, BoxGraph, Object, Uuid, Value, uuid_from_str, uuid_to_string};

use crate::time::TimeConv;
use crate::timeline::{
    DEFAULT_COMP_XFADE_MS, DEFAULT_TRACK_HEIGHT_PX, FadeCurve, MAX_TRACK_CHANNELS,
    MIN_TRACK_CHANNELS, Marker, MeterPoint, NONE_SENTINEL, TempoPoint,
};

fn empty_array() -> Value {
    Value::from(Vec::<Value>::new())
}

// --- root-box lists ----------------------------------------------------------------------------
// The tempo curve, the meter map and the marker list are arrays of small objects on the root box.
// The writers live HERE rather than beside their readers because the project importer builds a root
// box with no Project in sight, and two spellings of one JSON shape is the kind of divergence that is
// invisible until a project written by one is read by the other. (The readers stay with the project:
// they also carry the migrations for projects saved before each list existed.)

pub fn tempo_points_to_value(points: &[TempoPoint]) -> Value {
    points
        .iter()
        .map(|p| {
            Object::new()
                .with("beat", p.beat)
                .with("bpm", p.bpm)
                .with("ramp", p.ramp)
                .into()
        })
        .collect()
}

pub fn meter_points_to_value(points: &[MeterPoint]) -> Value {
    points
        .iter()
        .map(|p| {
            Object::new()
                .with("bar", p.bar)
                .with("num", p.sig.numerator)
                .with("den", p.sig.denominator)
                .into()
        })
        .collect()
}

pub fn markers_to_value(tc: &TimeConv, markers: &[Marker]) -> Value {
    markers
        .iter()
        .map(|m| {
            // A region's length is a SPAN off its own start, so it is written measured from there:
            // two regions that meet keep meeting.
            let start_sec = tc.to_seconds(m.start);
            Object::new()
                .with("startSec", start_sec)
                .with("lengthSec", tc.span_seconds(start_sec, m.length))
                .with("name", m.name.as_str())
                // Packed ARGB as a signed int, bit for bit as C++'s `(int) colour` writes it.
                .with("colour", m.colour as i32)
                .into()
        })
        .collect()
}

/// The property key holding the (real, denormalised) value of one device parameter.
pub fn param_key(param_id: &str) -> String {
    format!("{}{param_id}", key::PARAM_PREFIX)
}

// --- child lists -------------------------------------------------------------------------------

/// Appends a box id to a box's array property. Undoable.
pub fn append_child(g: &mut BoxGraph, parent: Uuid, array_key: &str, child: Uuid) {
    let Some(p) = g.get_box(parent) else {
        return;
    };
    let mut items = p
        .get(array_key)
        .as_array()
        .map(<[Value]>::to_vec)
        .unwrap_or_default();
    items.push(uuid_to_string(child).into());
    g.set(parent, array_key, items);
}

/// Removes every occurrence of a box id from a box's array property. An id that is not there
/// changes nothing and records nothing.
pub fn remove_child(g: &mut BoxGraph, parent: Uuid, array_key: &str, child: Uuid) {
    let Some(p) = g.get_box(parent) else {
        return;
    };
    let Some(items) = p.get_ref(array_key).and_then(Value::as_array) else {
        return;
    };
    let gone: Value = uuid_to_string(child).into();
    let kept: Vec<Value> = items.iter().filter(|v| **v != gone).cloned().collect();
    g.set(parent, array_key, kept);
}

/// A box's array property of id strings, as ids.
pub fn child_ids(b: &BoxData, array_key: &str) -> Vec<Uuid> {
    b.get_ref(array_key)
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|v| uuid_from_str(&v.to_text())).collect())
        .unwrap_or_default()
}

/// A stored colour as packed ARGB. An opaque one is written as a negative number or, in older files,
/// as one past the 32-bit integers; its low 32 bits are the colour either way.
pub fn colour_argb(v: &Value) -> u32 {
    v.to_int64() as u32
}

/// Whether a property value is a list of CHILD box ids: an array naming at least one box in `g`
/// that is not a track. On a track box that tells its own children (clips, FX trees, envelopes)
/// from the tracks it merely refers to, because a track never holds a track: a folder's children
/// name it in `parent`, a VCA's members in `vcaMasters`. An entry that names no box does not count,
/// so a list of names (or of boxes long gone) is not a child list.
pub fn names_child_boxes(g: &BoxGraph, value: &Value) -> bool {
    value.as_array().is_some_and(|a| {
        a.iter().any(|v| {
            v.as_str()
                .and_then(|s| g.get_box(uuid_from_str(s)))
                .is_some_and(|b| b.box_type() != types::TRACK)
        })
    })
}

// --- root and tracks ---------------------------------------------------------------------------

/// Creates the single Root box (session settings and the track list), as one undo step.
pub fn create_root(g: &mut BoxGraph, project_name: &str, tempo: f64) -> Uuid {
    g.transaction(|g| {
        let root = g.create_box(types::ROOT);
        g.set(root, key::NAME, project_name);
        g.set(root, key::TEMPO, tempo); // kept for older-Zonus compatibility; the tempo map is authoritative
        let tp: Value = Object::new().with("beat", 0.0).with("bpm", tempo).into();
        g.set(root, key::TEMPO_POINTS, vec![tp]);
        let mp: Value = Object::new()
            .with("bar", 0)
            .with("num", 4)
            .with("den", 4)
            .into();
        g.set(root, key::METER_POINTS, vec![mp]); // a single 4/4 point at bar 0
        g.set(root, key::GRID_BEAT_OFFSET, 0.0); // 0 = grid anchored at time 0
        g.set(root, key::MARKERS, empty_array());
        g.set(root, key::PAN_LAW, 0); // PanLaw::balance0dB keeps existing projects bit-identical
        // Comp boundary crossfade. Project-wide because it is a house style, not a per-seam
        // decision: whoever is comping wants every join to sound the same.
        g.set(root, key::COMP_XFADE_MS, DEFAULT_COMP_XFADE_MS);
        g.set(root, key::COMP_XFADE_CURVE, FadeCurve::EqualPower as i32);
        g.set(root, key::INPUT_BUS_LAYOUT, empty_array());
        g.set(root, key::OUTPUT_BUS_LAYOUT, empty_array());
        g.set(root, key::MASTER_OUTPUT_BUS, "");
        g.set(root, key::SAMPLE_RATE, 48000.0);
        g.set(root, key::RECORD_BIT_DEPTH, 24);
        g.set(root, key::TRACKS, empty_array());
        root
    })
}

/// Seeds a fresh track box with its default properties. No transaction of its own. Tracks are
/// unified: the legacy `trackType` and `isFolder` keys are intentionally not written.
pub fn init_track_box(g: &mut BoxGraph, track: Uuid, name: &str, parent: Uuid) {
    g.set(track, key::NAME, name);
    g.set(track, key::GAIN, 1.0);
    g.set(track, key::PAN, 0.0);
    g.set(track, key::WIDTH, 1.0);
    for flag in [
        key::MUTED,
        key::SOLOED,
        key::SOLO_SAFE,
        key::PHASE_INVERT,
        key::ARMED,
        key::MONITORING,
    ] {
        g.set(track, flag, false);
    }
    let parent = if parent.is_nil() {
        String::new()
    } else {
        uuid_to_string(parent)
    };
    g.set(track, key::PARENT, parent);
    g.set(track, key::SENDS, empty_array());
    g.set(track, key::HW_SENDS, empty_array());
    // A new track takes NOTHING until told what it takes, neither the default audio channels nor
    // every MIDI source. Written explicitly with the sentinel rather than left absent, because
    // absent already means something else for each key ("the first channels" / "any input") and is
    // what every project saved before this reads as.
    g.set(track, key::INPUT_BUS, NONE_SENTINEL);
    g.set(track, key::MIDI_INPUT, NONE_SENTINEL);
    g.set(track, key::HEIGHT_PX, DEFAULT_TRACK_HEIGHT_PX);
    // Visibility is NOT seeded: absent means visible, which an older project must read as and a new
    // track must be.
    g.set(track, key::CLIPS, empty_array());
    g.set(track, key::COMP_GROUPS, empty_array());
    g.set(track, key::FX_TREES, empty_array()); // the default tree is added by add_track
}

/// Sets every property of a fresh FX-tree box. `tap` and `ret` are `Track::PathPoint` values. A
/// tree is created with no devices and no layout: an empty insert section, which is what a fresh
/// track's default tree is. No transaction of its own.
pub fn init_fx_tree_box(g: &mut BoxGraph, tree: Uuid, tap: i32, ret: i32, wet_gain: f64) {
    g.set(tree, key::TAP, tap);
    g.set(tree, key::RET, ret);
    g.set(tree, key::TREE_ENABLED, true);
    g.set(tree, key::WET, wet_gain);
    g.set(tree, key::FX, empty_array());
}

/// Adds an FX tree to a track. The FIRST one is the track's default tree: `tap == ret == pre-pan`
/// at full wet, a plain insert section. Every track has one from birth.
pub fn add_fx_tree(g: &mut BoxGraph, track: Uuid, tap: i32, ret: i32, wet_gain: f64) -> Uuid {
    let tree = g.create_box(types::FX_TREE);
    init_fx_tree_box(g, tree, tap, ret, wet_gain);
    append_child(g, track, key::FX_TREES, tree);
    tree
}

/// Sets every property of a fresh Automation box. Only `autoKey` and an empty point list are
/// written: `autoEnabled` and `autoMode` stay ABSENT, which already means "on" and "read".
pub fn init_automation_box(g: &mut BoxGraph, lane: Uuid, auto_key: &str) {
    g.set(lane, key::AUTO_KEY, auto_key);
    g.set(lane, key::AUTO_POINTS, empty_array());
}

/// Adds an automation lane to the box it automates. `auto_key` is a property key ON `owner`.
/// No transaction of its own; the project's `add_automation_lane` is the checked front door.
pub fn add_automation_lane_raw(g: &mut BoxGraph, owner: Uuid, auto_key: &str) -> Uuid {
    let lane = g.create_box(types::AUTOMATION);
    init_automation_box(g, lane, auto_key);
    append_child(g, owner, key::AUTOMATION, lane);
    lane
}

/// The automation lanes held by one box, in the order they were added.
pub fn automation_lanes(owner: &BoxData) -> Vec<Uuid> {
    child_ids(owner, key::AUTOMATION)
}

/// The body of `add_track` with no transaction of its own. `with_default_fx_tree` is false for a
/// track that can never hold an insert (a VCA master).
pub fn add_track_raw(
    g: &mut BoxGraph,
    root: Uuid,
    name: &str,
    parent: Uuid,
    with_default_fx_tree: bool,
) -> Uuid {
    let track = g.create_box(types::TRACK);
    init_track_box(g, track, name, parent);
    // The default tree: pre-pan in, pre-pan out (`0` is Track::PathPoint::PrePan).
    if with_default_fx_tree {
        add_fx_tree(g, track, 0, 0, 1.0);
    }
    append_child(g, root, key::TRACKS, track);
    track
}

/// Adds a track box with its default FX tree and links it under the root, as one undo step.
/// `parent` sets the routing: a track is a folder simply when others are parented to it.
pub fn add_track(g: &mut BoxGraph, root: Uuid, name: &str, parent: Uuid) -> Uuid {
    g.transaction(|g| add_track_raw(g, root, name, parent, true))
}

/// A track box's width. Absent is two, the width every track had before tracks had one, and a
/// stored value is clamped to what the engine can carry.
pub fn track_width_of(track: &BoxData) -> i32 {
    match track.get_ref(key::CHANNELS) {
        Some(v) => v.to_int().clamp(MIN_TRACK_CHANNELS, MAX_TRACK_CHANNELS),
        None => MIN_TRACK_CHANNELS,
    }
}
