//! The default keys and modifiers, as data: `resources/keymap-default.json`,
//! embedded so the binary is self-contained, read once. It holds the commands' keys (global), the
//! actions' keys (each in its context) and the gesture roles' modifiers. Changing a default is an
//! edit of that file, with no Rust change.
//!
//! The code declares what it handles -- the contexts with their parents, the actions and the
//! roles -- and a test keeps the file and the declarations in step.

use std::sync::OnceLock;

use zonus_box::{Value, json};

use crate::commands::CommandId;
use crate::keys::{KeyPress, Mods};

/// The context commands are bound in.
pub const GLOBAL: &str = "global";
/// The context of a mouse gesture in progress.
pub const DRAG: &str = "drag";
/// Esc while dragging: the gesture given up, nothing changed.
pub const DRAG_CANCEL: &str = "drag.cancel";
pub const DIALOG: &str = "dialog";
pub const DIALOG_CONFIRM: &str = "dialog.confirm";
pub const DIALOG_CANCEL: &str = "dialog.cancel";

/// The contexts a key is resolved in, each with its parent; the toolkit's own first.
pub const CONTEXTS: &[(&str, &str)] = &[
    ("text", "focus"),
    ("menu", "focus"),
    ("focus", "drag"),
    ("drag", "global"),
    ("arrangement", "global"),
    ("pianoRoll", "global"),
    ("eventList", "global"),
    ("midiKeyboard", "global"),
    ("tempoLane", "global"),
    ("tempoTable", "global"),
    ("markerLane", "global"),
    ("automationLane", "global"),
    ("fxChain", "global"),
    ("browserList", "global"),
    ("pluginBrowser", "global"),
    ("commandPicker", "global"),
    (DIALOG, "global"),
    ("global", ""),
];

/// The actions the code handles: id, name for the Shortcuts tab, context.
/// The FX panel's graph, focused: its block copied and pasted (C++ `FxChainPanel::keyPressed`).
pub const FX_CHAIN: &str = "fxChain";
pub const FX_COPY: &str = "fxChain.copy";
pub const FX_PASTE: &str = "fxChain.paste";

/// A Browser list (Files, Project Media, Presets, Get JSFX Effects), focused: its selection moved
/// and used from the keyboard.
pub const BROWSER_LIST: &str = "browserList";
pub const LIST_UP: &str = "browserList.up";
pub const LIST_DOWN: &str = "browserList.down";
pub const LIST_PAGE_UP: &str = "browserList.pageUp";
pub const LIST_PAGE_DOWN: &str = "browserList.pageDown";
pub const LIST_FIRST: &str = "browserList.first";
pub const LIST_LAST: &str = "browserList.last";
pub const LIST_OPEN: &str = "browserList.open";

/// The piano roll, focused: its note verbs (C++ `PianoRollPanel::keyPressed`).
pub const PIANO_ROLL: &str = "pianoRoll";
pub const PR_DELETE: &str = "pianoRoll.deleteNotes";
pub const PR_SELECT_ALL: &str = "pianoRoll.selectAll";
pub const PR_COPY: &str = "pianoRoll.copy";
pub const PR_CUT: &str = "pianoRoll.cut";
pub const PR_PASTE: &str = "pianoRoll.paste";
pub const PR_DUPLICATE: &str = "pianoRoll.duplicate";
pub const PR_LEFT: &str = "pianoRoll.nudgeLeft";
pub const PR_RIGHT: &str = "pianoRoll.nudgeRight";
pub const PR_UP: &str = "pianoRoll.semitoneUp";
pub const PR_DOWN: &str = "pianoRoll.semitoneDown";
pub const PR_OCTAVE_UP: &str = "pianoRoll.octaveUp";
pub const PR_OCTAVE_DOWN: &str = "pianoRoll.octaveDown";

/// The MIDI event list's table, focused: its selected rows deleted.
pub const EVENT_LIST: &str = "eventList";
pub const EL_DELETE: &str = "eventList.deleteEvents";

/// The MIDI keyboard panel, focused: the computer keys that play it (C++ `MidiKeyboardPanel`, the
/// tracker row: the home row white keys from C, the row above the sharps where a piano has them)
/// and its octave. A note action's id ends in its offset from the octave's C.
pub const MIDI_KEYBOARD: &str = "midiKeyboard";
pub const MK_OCTAVE_DOWN: &str = "midiKeyboard.octaveDown";
pub const MK_OCTAVE_UP: &str = "midiKeyboard.octaveUp";
pub const MK_NOTES: [(&str, i32); 15] = [
    ("midiKeyboard.play0", 0),
    ("midiKeyboard.play1", 1),
    ("midiKeyboard.play2", 2),
    ("midiKeyboard.play3", 3),
    ("midiKeyboard.play4", 4),
    ("midiKeyboard.play5", 5),
    ("midiKeyboard.play6", 6),
    ("midiKeyboard.play7", 7),
    ("midiKeyboard.play8", 8),
    ("midiKeyboard.play9", 9),
    ("midiKeyboard.play10", 10),
    ("midiKeyboard.play11", 11),
    ("midiKeyboard.play12", 12),
    ("midiKeyboard.play14", 14),
    ("midiKeyboard.play16", 16),
];

pub const ACTIONS: &[(&str, &str, &str)] = &[
    (DRAG_CANCEL, "Cancel the drag", DRAG),
    (DIALOG_CONFIRM, "Confirm the dialog", DIALOG),
    (DIALOG_CANCEL, "Cancel the dialog", DIALOG),
    (FX_COPY, "Copy the selected block", FX_CHAIN),
    (FX_PASTE, "Paste the block after the selection", FX_CHAIN),
    (LIST_UP, "Select the row above", BROWSER_LIST),
    (LIST_DOWN, "Select the row below", BROWSER_LIST),
    (LIST_PAGE_UP, "Select a page up", BROWSER_LIST),
    (LIST_PAGE_DOWN, "Select a page down", BROWSER_LIST),
    (LIST_FIRST, "Select the first row", BROWSER_LIST),
    (LIST_LAST, "Select the last row", BROWSER_LIST),
    (LIST_OPEN, "Use the selected row", BROWSER_LIST),
    (EL_DELETE, "Delete the selected events", EVENT_LIST),
    (PR_DELETE, "Delete the selected notes", PIANO_ROLL),
    (PR_SELECT_ALL, "Select every note", PIANO_ROLL),
    (PR_COPY, "Copy the selected notes", PIANO_ROLL),
    (PR_CUT, "Cut the selected notes", PIANO_ROLL),
    (PR_PASTE, "Paste the notes at the edit cursor", PIANO_ROLL),
    (PR_DUPLICATE, "Duplicate the selected notes", PIANO_ROLL),
    (
        PR_LEFT,
        "Move the selected notes a grid step earlier",
        PIANO_ROLL,
    ),
    (
        PR_RIGHT,
        "Move the selected notes a grid step later",
        PIANO_ROLL,
    ),
    (PR_UP, "Move the selected notes a semitone up", PIANO_ROLL),
    (
        PR_DOWN,
        "Move the selected notes a semitone down",
        PIANO_ROLL,
    ),
    (
        PR_OCTAVE_UP,
        "Move the selected notes an octave up",
        PIANO_ROLL,
    ),
    (
        PR_OCTAVE_DOWN,
        "Move the selected notes an octave down",
        PIANO_ROLL,
    ),
    (MK_NOTES[0].0, "Play C", MIDI_KEYBOARD),
    (MK_NOTES[1].0, "Play C#", MIDI_KEYBOARD),
    (MK_NOTES[2].0, "Play D", MIDI_KEYBOARD),
    (MK_NOTES[3].0, "Play D#", MIDI_KEYBOARD),
    (MK_NOTES[4].0, "Play E", MIDI_KEYBOARD),
    (MK_NOTES[5].0, "Play F", MIDI_KEYBOARD),
    (MK_NOTES[6].0, "Play F#", MIDI_KEYBOARD),
    (MK_NOTES[7].0, "Play G", MIDI_KEYBOARD),
    (MK_NOTES[8].0, "Play G#", MIDI_KEYBOARD),
    (MK_NOTES[9].0, "Play A", MIDI_KEYBOARD),
    (MK_NOTES[10].0, "Play A#", MIDI_KEYBOARD),
    (MK_NOTES[11].0, "Play B", MIDI_KEYBOARD),
    (MK_NOTES[12].0, "Play the next C", MIDI_KEYBOARD),
    (MK_NOTES[13].0, "Play the next D", MIDI_KEYBOARD),
    (MK_NOTES[14].0, "Play the next E", MIDI_KEYBOARD),
    (MK_OCTAVE_DOWN, "Play an octave lower", MIDI_KEYBOARD),
    (MK_OCTAVE_UP, "Play an octave higher", MIDI_KEYBOARD),
];

/// The gesture roles' ids, as the code reads them.
pub mod role {
    pub const SNAP_BYPASS: &str = "snap.bypass";
    pub const SELECT_TOGGLE: &str = "select.toggle";
    pub const SELECT_RANGE: &str = "select.range";
    pub const POINT_TOOL: &str = "lane.pointTool";
    pub const FREE_PLACE: &str = "lane.freePlace";
    pub const TOGGLE_SHAPE: &str = "lane.toggleShape";
    pub const DRAG_COPY: &str = "drag.copy";
    pub const DRAG_FINE: &str = "drag.fine";
    pub const VALUE_RESET: &str = "value.reset";
    pub const SOLO_EXCLUSIVE: &str = "solo.exclusive";
    pub const TAKE_SLIDE: &str = "take.slide";
    pub const PIANO_ROLL_ERASE: &str = "pianoRoll.erase";
    pub const PIANO_ROLL_VELOCITY: &str = "pianoRoll.velocity";
    pub const PIANO_ROLL_MARQUEE: &str = "pianoRoll.marquee";
    pub const PIANO_ROLL_COPY_LENGTH: &str = "pianoRoll.copyLength";
    pub const PIANO_ROLL_DELETE_NOTE: &str = "pianoRoll.deleteNote";
    pub const WHEEL_ZOOM_H: &str = "wheel.zoomH";
    pub const WHEEL_ZOOM_V: &str = "wheel.zoomV";
    pub const WHEEL_SIDEWAYS: &str = "wheel.sideways";
    pub const FOLD_RESIZE_ALL: &str = "foldResize.all";
    pub const AT_PLAYHEAD: &str = "command.atPlayhead";
    pub const TOOLBAR_EDIT: &str = "toolbar.edit";
    pub const SEND_PRE_FADER: &str = "send.preFader";
    pub const PRESET_APPEND: &str = "preset.append";
}

/// The gesture roles the code reads: id, name for the Shortcuts tab.
pub const ROLES: &[(&str, &str)] = &[
    (role::SNAP_BYPASS, "Bypass snap"),
    (role::SELECT_TOGGLE, "Add to or take from the selection"),
    (role::SELECT_RANGE, "Select a range"),
    (role::POINT_TOOL, "Add or remove points"),
    (role::FREE_PLACE, "Place off the grid"),
    (role::TOGGLE_SHAPE, "Toggle the shape"),
    (role::DRAG_COPY, "Copy while dragging"),
    (role::DRAG_FINE, "Drag finely"),
    (role::VALUE_RESET, "Reset the value"),
    (role::SOLO_EXCLUSIVE, "Solo exclusively"),
    (role::TAKE_SLIDE, "Slide a take's content"),
    (role::PIANO_ROLL_ERASE, "Erase notes"),
    (role::PIANO_ROLL_VELOCITY, "Set velocity"),
    (role::PIANO_ROLL_MARQUEE, "Draw a marquee"),
    (role::PIANO_ROLL_COPY_LENGTH, "Use the last note's length"),
    (
        role::PIANO_ROLL_DELETE_NOTE,
        "Delete a note with a right-click",
    ),
    (role::WHEEL_ZOOM_H, "Wheel zooms horizontally"),
    (role::WHEEL_ZOOM_V, "Wheel zooms vertically"),
    (role::WHEEL_SIDEWAYS, "Wheel scrolls sideways"),
    (role::FOLD_RESIZE_ALL, "Resize every fold"),
    (role::AT_PLAYHEAD, "Act at the playhead"),
    (role::TOOLBAR_EDIT, "Edit the toolbar"),
    (role::SEND_PRE_FADER, "Drop a cable as pre-fader sends"),
    (role::PRESET_APPEND, "Append a dropped chain"),
];

/// The gesture scopes: id, name for the Shortcuts tab, and the roles each one reads together --
/// which therefore must not share a modifier set (`gestures::conflict`). A scope is one gesture,
/// where it starts: a role read in two places is in two scopes.
pub const SCOPES: &[(&str, &str, &[&str])] = &[
    (
        "lane.pointClick",
        "A click in the tempo lane or an envelope",
        &[role::POINT_TOOL, role::SELECT_TOGGLE],
    ),
    (
        "lane.pointPlace",
        "A point placed in the tempo lane or an envelope",
        &[role::POINT_TOOL, role::FREE_PLACE, role::TOGGLE_SHAPE],
    ),
    (
        "lanes.drag",
        "A drag in the lanes, the ruler or the timeline",
        &[role::SNAP_BYPASS],
    ),
    (
        "clips.press",
        "A press on a clip, a take or an empty lane",
        &[role::SELECT_TOGGLE, role::SELECT_RANGE, role::TAKE_SLIDE],
    ),
    (
        "clips.drag",
        "A clip's body dragged: copied, the original left, while held",
        &[role::DRAG_COPY],
    ),
    (
        "warp.press",
        "A press in a clip's warp band",
        &[role::POINT_TOOL],
    ),
    (
        "fold.resize",
        "A take folder's edge dragged",
        &[role::FOLD_RESIZE_ALL],
    ),
    (
        "header.press",
        "A press on a track header",
        &[role::SELECT_TOGGLE, role::SELECT_RANGE],
    ),
    (
        "header.solo",
        "A click on a header's solo",
        &[role::SOLO_EXCLUSIVE],
    ),
    (
        "inspector.solo",
        "A click on the Inspector's solo",
        &[role::SOLO_EXCLUSIVE],
    ),
    (
        "marker.press",
        "A press on the marker lane",
        &[role::SNAP_BYPASS, role::POINT_TOOL],
    ),
    ("ruler.press", "A press on the ruler", &[role::SNAP_BYPASS]),
    (
        "wheel",
        "The wheel over the arrangement",
        &[role::WHEEL_ZOOM_V, role::WHEEL_ZOOM_H, role::WHEEL_SIDEWAYS],
    ),
    (
        "cable.drop",
        "A send cable dropped on a header or a mixer strip",
        &[role::SEND_PRE_FADER],
    ),
    (
        "mixer.select",
        "A press on a mixer strip's name",
        &[role::SELECT_TOGGLE, role::SELECT_RANGE],
    ),
    (
        "mixer.solo",
        "A click on a mixer strip's solo",
        &[role::SOLO_EXCLUSIVE],
    ),
    (
        "send.press",
        "A press on a send's level: a mixer position, a send list, the matrix",
        &[role::VALUE_RESET],
    ),
    (
        "pianoRoll.press",
        "A press on the piano roll's grid",
        &[
            role::PIANO_ROLL_MARQUEE,
            role::PIANO_ROLL_VELOCITY,
            role::PIANO_ROLL_COPY_LENGTH,
        ],
    ),
    (
        "pianoRoll.secondary",
        "A right-click on the piano roll's grid",
        &[role::PIANO_ROLL_DELETE_NOTE],
    ),
    (
        "pianoRoll.drag",
        "A note's velocity dragged in the piano roll",
        &[role::PIANO_ROLL_VELOCITY],
    ),
    (
        "pianoRoll.lane",
        "A drag in the piano roll's controller lane",
        &[role::PIANO_ROLL_ERASE],
    ),
    (
        "send.drag",
        "A send's level dragged at its mixer position",
        &[role::DRAG_FINE],
    ),
    (
        "command.run",
        "A command run from a key or a menu",
        &[role::AT_PLAYHEAD],
    ),
    (
        "toolbar.drag",
        "A toolbar item pressed, dragged and dropped",
        &[role::TOOLBAR_EDIT, role::DRAG_COPY],
    ),
    (
        "preset.drop",
        "A preset dropped on a track or in the FX panel",
        &[role::PRESET_APPEND],
    ),
];

/// The scopes that read role `id`; none for a role no ported view reads yet.
pub fn scopes_of(id: &str) -> impl Iterator<Item = &'static str> + '_ {
    SCOPES
        .iter()
        .filter(move |(_, _, roles)| roles.contains(&id))
        .map(|(s, ..)| *s)
}

/// An action bound to a key in a context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionBinding {
    pub context: String,
    pub action: String,
    pub key: KeyPress,
}

/// What the defaults file says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Defaults {
    pub commands: Vec<(CommandId, KeyPress)>,
    pub actions: Vec<ActionBinding>,
    pub gestures: Vec<(String, Mods)>,
}

const FILE: &str = include_str!("../resources/keymap-default.json");

/// The platform a binding's `"platform"` names.
fn this_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

/// One binding of a keymap file: a command's key (global), or an action's in its context; None
/// for what it cannot read, or a binding for another platform.
pub(crate) enum Entry {
    Command(CommandId, KeyPress),
    Action(ActionBinding),
}

pub(crate) fn entry(e: &Value) -> Option<Entry> {
    if let Some(p) = e.get("platform").as_str()
        && p != this_platform()
    {
        return None;
    }
    let key = KeyPress::from_description(e.get("key").as_str()?)?;
    if let Some(action) = e.get("action").as_str() {
        let context = e.get("context").as_str().unwrap_or(GLOBAL);
        return Some(Entry::Action(ActionBinding {
            context: context.to_string(),
            action: action.to_string(),
            key,
        }));
    }
    let id = CommandId(u32::try_from(e.get("command").to_int64()).ok()?);
    Some(Entry::Command(id, key))
}

/// The defaults, read once.
pub fn defaults() -> &'static Defaults {
    static D: OnceLock<Defaults> = OnceLock::new();
    D.get_or_init(|| parse(FILE))
}

/// A keymap file's text, read as the defaults are.
pub fn parse(text: &str) -> Defaults {
    let Ok(v) = json::parse(text) else {
        return Defaults::default();
    };
    let mut d = Defaults::default();
    for e in v.get("keys").as_array().into_iter().flatten() {
        match entry(e) {
            Some(Entry::Command(c, k)) => d.commands.push((c, k)),
            Some(Entry::Action(a)) => d.actions.push(a),
            None => {}
        }
    }
    if let Some(g) = v.get("gestures").as_object() {
        for (role, mods) in g.iter() {
            if let Some(m) = mods.as_str().and_then(Mods::from_description) {
                d.gestures.push((role.to_string(), m));
            }
        }
    }
    d
}

/// The context `name`'s parent; None for `global` or a context the code does not declare.
pub fn parent_of(name: &str) -> Option<&'static str> {
    CONTEXTS
        .iter()
        .find(|(c, _)| *c == name)
        .map(|(_, p)| *p)
        .filter(|p| !p.is_empty())
}

/// Whether the code handles action `id`.
pub fn is_action(id: &str) -> bool {
    ACTIONS.iter().any(|(a, ..)| *a == id)
}

/// Whether the code reads role `id`.
pub fn is_role(id: &str) -> bool {
    ROLES.iter().any(|(r, _)| *r == id)
}
