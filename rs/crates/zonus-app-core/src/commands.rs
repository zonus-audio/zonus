//! Looking commands up, naming them for the app's state, and finding them by typing (the C++
//! `getCommandInfo` dynamic names, `CommandIDs::isAllowedInMacro` and `ui::commandsearch`).

pub use crate::command_ids::*;
use crate::snap_grid::SnapGrid;

/// What a command's name depends on: the few verbs that say what they will do.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NameContext {
    /// The MIDI editor has the keyboard focus: Split and Quantize act on notes there.
    pub midi_editor_focus: bool,
    /// 0 off, 1 per track, 2 all tracks.
    pub ripple_mode: i32,
    pub count_in_bars: i32,
    pub snap_grid: SnapGrid,
    /// The selected track is frozen: the verb is Unfreeze.
    pub selected_track_frozen: bool,
}

/// What `id` says about itself in its default state; None for an id that is not a command (a
/// macro's id is the macros' to describe).
pub fn info(id: CommandId) -> Option<&'static CommandInfo> {
    TABLE.iter().find(|c| c.id == id)
}

/// What a toolbar button of `id` draws on its icon now (C++ `commandBadge`): Count-In's bar count,
/// which a button merely lit cannot say -- it cycles 0, 1, 2; empty for every other command and
/// for no count-in.
pub fn badge(id: CommandId, ctx: &NameContext) -> String {
    match id {
        CYCLE_COUNT_IN if ctx.count_in_bars > 0 => ctx.count_in_bars.to_string(),
        _ => String::new(),
    }
}

/// The name and description `id` shows now.
pub fn display(id: CommandId, ctx: &NameContext) -> Option<(String, String)> {
    let i = info(id)?;
    let (name, desc): (String, String) = match id {
        SPLIT_CLIPS if ctx.midi_editor_focus => (
            "Split Notes at Cursor".into(),
            "Split the notes the edit cursor passes through".into(),
        ),
        QUANTIZE_STARTS if ctx.midi_editor_focus => (
            "Quantize Notes to Grid".into(),
            "Snap the selected notes to the editor's grid (right-click the grid for a strength)"
                .into(),
        ),
        CYCLE_RIPPLE_MODE => {
            let m = match ctx.ripple_mode {
                1 => "Per-Track",
                2 => "All Tracks",
                _ => "Off",
            };
            (format!("Ripple Edit: {m}"), i.description.into())
        }
        CYCLE_COUNT_IN => (
            format!("Count-In: {} bar(s)", ctx.count_in_bars),
            i.description.into(),
        ),
        CYCLE_SNAP_RESOLUTION => (
            format!("Snap Resolution: {}", ctx.snap_grid.label()),
            i.description.into(),
        ),
        FREEZE_SELECTED_TRACK if ctx.selected_track_frozen => (
            "Unfreeze Track".into(),
            "Play this track's clips and FX chain again, and let it be edited".into(),
        ),
        _ => (i.name.into(), i.description.into()),
    };
    Some((name, desc))
}

/// Whether a macro may hold `id` as a step. Not Undo or Redo: a macro is one undo step, and one
/// that undid would fold its own undo into itself. Not Record Macro: it would record itself.
pub fn is_allowed_in_macro(id: CommandId) -> bool {
    id != UNDO && id != REDO && id != RECORD_MACRO
}

/// One of the user's macros (their own range of ids).
pub fn is_macro_id(id: CommandId) -> bool {
    crate::macros::is_macro_id(id)
}

/// The comp take a take-assignment command assigns (1..=9).
pub fn assigned_take(id: CommandId) -> Option<u32> {
    (ASSIGN_TAKE1.0..=ASSIGN_TAKE9.0)
        .contains(&id.0)
        .then(|| id.0 - ASSIGN_TAKE1.0 + 1)
}

/// What the user typed, as the words a command must all contain: lower-cased, split on whitespace.
/// None is everything.
pub fn search_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split([' ', '\t'])
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether every word is in the command's name, its category or one of its shortcuts -- each word
/// on its own, anywhere, so "norm clip" finds Normalize in Clip. The fields are joined with a
/// newline, which no word holds, so no word matches across two.
pub fn search_matches(words: &[String], name: &str, category: &str, shortcuts: &[String]) -> bool {
    let hay = format!("{name}\n{category}\n{}", shortcuts.join("\n")).to_lowercase();
    words.iter().all(|w| hay.contains(w.as_str()))
}
