//! Per-command icons (the C++ `model/CommandIconMap`): command id to a stable icon KEY (a string,
//! so it survives the icon list being reordered). A command with no entry has its built-in icon;
//! the key "none" says the user cleared it.

use zonus_box::{Object, Value};

/// The key that clears a built-in icon.
pub const NO_ICON: &str = "none";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandIconMap {
    pub entries: Vec<(i32, String)>,
}

impl CommandIconMap {
    pub fn has(&self, id: i32) -> bool {
        self.entries.iter().any(|(c, _)| *c == id)
    }
    /// The key set for `id`, or None for the built-in default.
    pub fn get(&self, id: i32) -> Option<&str> {
        self.entries
            .iter()
            .find(|(c, _)| *c == id)
            .map(|(_, k)| k.as_str())
    }
    pub fn set(&mut self, id: i32, key: &str) {
        match self.entries.iter_mut().find(|(c, _)| *c == id) {
            Some(e) => e.1 = key.into(),
            None => self.entries.push((id, key.into())),
        }
    }
    /// Back to the built-in default.
    pub fn reset(&mut self, id: i32) {
        self.entries.retain(|(c, _)| *c != id);
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn to_value(&self) -> Value {
        let entries: Vec<Value> = self
            .entries
            .iter()
            .map(|(c, k)| Object::new().with("id", *c).with("icon", k.as_str()).into())
            .collect();
        Object::new().with("entries", entries).into()
    }

    /// None when it is not an object; an entry without an id is skipped.
    pub fn from_value(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        Some(Self {
            entries: v
                .get("entries")
                .as_array()
                .unwrap_or(&[])
                .iter()
                .filter(|e| e.is_object() && e.has_property("id"))
                .map(|e| (e.get("id").to_int(), e.get("icon").to_text()))
                .collect(),
        })
    }
}

use crate::commands::*;

/// The built-in icons of the default surfaces: bundled Lucide keys. Everything else has none, and
/// the user may give it one from the same palette.
#[rustfmt::skip]
const DEFAULTS: &[(CommandId, &str)] = &[
    (UNDO, "svg:undo-2"), (REDO, "svg:redo-2"), (CUT_CLIPS, "svg:scissors"), (COPY_CLIPS, "svg:copy"),
    (PASTE_CLIPS, "svg:clipboard-paste"), (DUPLICATE_CLIPS, "svg:copy-plus"), (SPLIT_CLIPS, "svg:split"),
    (GLUE_CLIPS, "svg:combine"), (DELETE_CLIPS, "svg:trash-2"), (ADD_TRACK, "svg:list-plus"),
    (TOGGLE_SNAP, "svg:magnet"), (GRID_OVER_CLIPS, "svg:grid-3x3"), (AUTOSCROLL, "svg:chevrons-right"),
    (SHOW_MIXER, "svg:sliders-vertical"), (ZOOM_IN_HORIZONTAL, "svg:zoom-in"), (ZOOM_IN_VERTICAL, "svg:zoom-in"),
    (ZOOM_OUT_HORIZONTAL, "svg:zoom-out"),
    // The envelope lanes' own zoom borrows the vocabulary rather than inventing a second one.
    (AUTOMATION_LANES_SHORTER, "svg:chevrons-down-up"), (AUTOMATION_LANES_TALLER, "svg:chevrons-up-down"),
    (ZOOM_OUT_VERTICAL, "svg:zoom-out"), (ZOOM_RESET, "svg:search-x"), (SETTINGS, "svg:settings"),
    (SAVE_PROJECT, "svg:save"),
    // Sound OFF, which is what panic means; a square would read as stop.
    (PANIC, "svg:volume-x"),
    (RETURN_TO_START, "svg:skip-back"), (PREVIOUS_BAR, "svg:rewind"), (TRANSPORT_PLAY_STOP, "svg:play"),
    (TRANSPORT_STOP, "svg:square"), (TRANSPORT_RECORD, "svg:circle"), (NEXT_BAR, "svg:fast-forward"),
    (TOGGLE_LOOP, "svg:repeat"), (TOGGLE_PUNCH, "svg:punch"), (SET_PUNCH_IN, "svg:punch-in"),
    (SET_PUNCH_OUT, "svg:punch-out"), (TOGGLE_METRONOME, "svg:metronome"),
    // A ring with an empty middle: the count-in draws its bar count inside it.
    (CYCLE_COUNT_IN, "svg:rotate-cw"),
];

/// The built-in icon key of a command, if it has one.
pub fn default_icon_key(id: CommandId) -> Option<&'static str> {
    DEFAULTS.iter().find(|(c, _)| *c == id).map(|(_, k)| *k)
}

/// What a command shows: the user's choice (a bundled "svg:", an imported "ext:", or "none"), else
/// the built-in default.
pub fn effective_icon_key(map: &CommandIconMap, id: CommandId) -> Option<String> {
    match map.get(id.0 as i32) {
        Some(k) => Some(k.to_string()),
        None => default_icon_key(id).map(str::to_string),
    }
}

/// Every command that shows an icon and its key: the built-in ones as `map` leaves or changes
/// them, and those the user gave one; none the user cleared.
pub fn icon_commands(map: &CommandIconMap) -> Vec<(CommandId, String)> {
    let mut ids: Vec<CommandId> = DEFAULTS.iter().map(|(c, _)| *c).collect();
    for (c, _) in &map.entries {
        let id = CommandId(*c as u32);
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.into_iter()
        .filter_map(|id| Some((id, effective_icon_key(map, id).filter(|k| k != NO_ICON)?)))
        .collect()
}

/// The colour a command's button takes when it is ON: the transport keeps its own colours, the rest
/// the accent. A role, which the theme resolves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnColour {
    Record,
    Play,
    Punch,
    Metronome,
    Loop,
    Accent,
}

pub fn on_colour(id: CommandId) -> OnColour {
    match id {
        TRANSPORT_RECORD => OnColour::Record,
        TRANSPORT_PLAY_STOP => OnColour::Play,
        TOGGLE_PUNCH | SET_PUNCH_IN | SET_PUNCH_OUT => OnColour::Punch,
        TOGGLE_METRONOME => OnColour::Metronome,
        TOGGLE_LOOP => OnColour::Loop,
        _ => OnColour::Accent,
    }
}
