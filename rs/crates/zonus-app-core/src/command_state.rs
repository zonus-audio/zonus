//! Whether a command can run now (C++ `MainComponent::getCommandInfo`'s `setActive`): a menu shows
//! it greyed, a toolbar its button dimmed, and a key or a macro step that asks for it does nothing.
//!
//! The facts every condition reads are gathered once per refresh into [`CommandFacts`] by the app,
//! which can see the session, the view and the panels; [`enabled`] answers from them alone, so the
//! rules are tested without a window. A fact some panel has not reported yet is `None`, and a
//! command reading it stays enabled: nothing goes grey on a guess. A command with no condition is
//! always enabled, as in C++.

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::clip_commands::KeyFocus;
use crate::commands::{self as c, CommandId};
use crate::view_state::ViewState;

/// The selected track, as the commands that act on it ask about it (`engine::Track`'s
/// capabilities).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrackFacts {
    pub allows_clips: bool,
    pub can_be_renamed: bool,
    pub can_be_deleted: bool,
    pub can_be_reordered: bool,
    pub is_master: bool,
    pub allows_solo: bool,
    pub allows_arm: bool,
    pub allows_monitoring: bool,
    pub allows_hardware_output: bool,
    pub is_folder: bool,
    pub has_midi_clips: bool,
    pub has_comp_groups: bool,
}

/// The MIDI editor, when it has the keyboard focus: the Edit verbs act on its notes instead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MidiEditorFacts {
    pub has_notes: bool,
    pub has_selected_notes: bool,
    pub has_clipboard: bool,
    pub can_split_at_cursor: bool,
}

/// What the mouse is over in the lanes, for the "at the mouse" commands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseFacts {
    /// The mouse is over the lanes, so there is a time under it.
    pub has_cursor: bool,
    pub can_add_region_to_playhead: bool,
    pub clip_can_warp: bool,
    pub warp_marker: bool,
}

/// Everything a command's condition reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandFacts {
    pub can_undo: bool,
    pub can_redo: bool,
    /// The project has content: something to export.
    pub has_content: bool,
    pub has_master: bool,
    /// Some track holds a MIDI clip.
    pub any_midi_clips: bool,
    /// How many clips and comps are selected.
    pub clips_selected: usize,
    pub comps_selected: usize,
    pub audio_clip_selected: bool,
    pub midi_clip_selected: bool,
    /// The one selected clip is a MIDI clip.
    pub single_is_midi: bool,
    pub clipboard: bool,
    pub markers_selected: bool,
    pub tempo_points_selected: bool,
    /// The strip with the keys (the tempo lane, the markers, an envelope) has a selection, which
    /// Delete takes instead of the clips (`clip_commands::delete_in_strip`).
    pub strip_selection: bool,
    pub track: Option<TrackFacts>,
    /// Facts their panels report; None until one does.
    pub can_explode: Option<bool>,
    pub instrument_outputs: Option<bool>,
    pub coalesce_vca: Option<bool>,
    pub playhead_over_selected_clip: Option<bool>,
    pub warp_marker_at_playhead: Option<bool>,
    pub comp_at_playhead: Option<bool>,
    pub mouse: Option<MouseFacts>,
    /// Some while the MIDI editor has the keyboard focus.
    pub midi_editor: Option<MidiEditorFacts>,
    /// The FX panel: (can copy a block, can paste one).
    pub fx_block: Option<(bool, bool)>,
}

/// The facts the project and the view tell (the panels' are the app's to add): `clipboard` says
/// whether the lanes' clipboard holds clips, `focus` which strip has the keys.
pub fn gather(
    project: &Project,
    view: &ViewState,
    clipboard: bool,
    focus: KeyFocus,
) -> CommandFacts {
    let g = project.graph();
    let tracks = project.tracks();
    let clips = view.selected_clips();
    let is_midi = |id| project.midi_clip(id).is_some();
    let track = view.selected_track().and_then(|id| {
        let caps = project.caps(id)?;
        Some(TrackFacts {
            allows_clips: caps.allows_clips(),
            can_be_renamed: caps.can_be_renamed(),
            can_be_deleted: caps.can_be_deleted(),
            can_be_reordered: caps.can_be_reordered(),
            is_master: caps.is_master(),
            allows_solo: caps.allows_solo(),
            allows_arm: caps.allows_arm(),
            allows_monitoring: caps.allows_monitoring(),
            allows_hardware_output: caps.allows_hardware_output(),
            is_folder: project.is_folder(id),
            has_midi_clips: !project.midi_clip_ids(id).is_empty(),
            has_comp_groups: !project.comp_group_ids(id).is_empty(),
        })
    });
    // Gathered on every refresh, so cheap: any clip at all, not where the last one ends (C++
    // `getContentEndSamples() > 0`, which a clip of some length makes true wherever it starts).
    let has_clips =
        |t: &Uuid| !project.clip_ids(*t).is_empty() || !project.midi_clip_ids(*t).is_empty();
    CommandFacts {
        can_undo: g.can_undo(),
        can_redo: g.can_redo(),
        has_content: tracks.iter().any(has_clips),
        has_master: project.master_track().is_some(),
        any_midi_clips: tracks.iter().any(|t| !project.midi_clip_ids(*t).is_empty()),
        clips_selected: clips.len(),
        comps_selected: view.selected_comps().len(),
        audio_clip_selected: clips.iter().any(|c| !is_midi(*c)),
        midi_clip_selected: clips.iter().any(|c| is_midi(*c)),
        single_is_midi: clips.len() == 1 && is_midi(clips[0]),
        clipboard,
        markers_selected: !view.selected_markers().is_empty(),
        tempo_points_selected: !view.selected_tempo_points().is_empty(),
        // As `delete_in_strip` finds something to take.
        strip_selection: match focus {
            KeyFocus::Lanes => false,
            KeyFocus::Markers => !view.selected_markers().is_empty(),
            KeyFocus::Tempo => !view.selected_tempo_points().is_empty(),
            KeyFocus::Envelope(lane) => {
                view.selected_automation_lane() == Some(lane)
                    && !view.selected_automation_points().is_empty()
            }
        },
        // The model's own rule, so the menu and a shortcut agree with the refusal it gives.
        instrument_outputs: Some(
            view.selected_track()
                .is_some_and(|t| project.can_create_tracks_for_instrument_outputs(t).is_ok()),
        ),
        track,
        ..Default::default()
    }
}

/// Whether command `id` can run with `f` as things are.
pub fn enabled(id: CommandId, f: &CommandFacts) -> bool {
    let one_clip = f.clips_selected == 1;
    let one_comp = f.comps_selected == 1;
    let clips = f.clips_selected > 0;
    let clips_or_comps = clips || f.comps_selected > 0;
    let track = |rule: fn(&TrackFacts) -> bool| f.track.as_ref().is_some_and(rule);
    let known = |fact: Option<bool>| fact.unwrap_or(true);
    let mouse = |rule: fn(&MouseFacts) -> bool| f.mouse.as_ref().is_none_or(rule);
    // The Edit verbs act on the MIDI editor's notes while it has the focus.
    let notes = |rule: fn(&MidiEditorFacts) -> bool, clips: bool| match &f.midi_editor {
        Some(m) => rule(m),
        None => clips,
    };
    if (c::ASSIGN_TAKE1.0..=c::ASSIGN_TAKE9.0).contains(&id.0) {
        return known(f.comp_at_playhead);
    }
    match id {
        c::UNDO => f.can_undo,
        c::REDO => f.can_redo,
        c::EXPORT_AUDIO => f.has_content,
        c::EXPORT_MIDI_FILE => f.any_midi_clips,
        c::FILL_CLIP_WITH_CLICK | c::SAVE_MIDI_CLIPS => f.midi_clip_selected,
        c::EXPLODE_CLIP_TO_TRACKS => known(f.can_explode),
        c::CREATE_INSTRUMENT_OUTPUT_TRACKS => known(f.instrument_outputs),
        c::SAVE_TRACK_AS_MIDI => track(|t| t.has_midi_clips),
        c::SPLIT_CLIPS => f.midi_editor.is_none_or(|m| m.can_split_at_cursor),
        // Delete takes the keyed strip's selection when it has one (`delete_in_strip`).
        c::DELETE_CLIPS => notes(|m| m.has_selected_notes, clips || f.strip_selection),
        c::CUT_CLIPS | c::COPY_CLIPS => notes(|m| m.has_selected_notes, clips),
        c::DUPLICATE_CLIPS => notes(|m| m.has_selected_notes, clips_or_comps),
        c::PASTE_CLIPS => notes(|m| m.has_clipboard, f.clipboard),
        c::QUANTIZE_STARTS => notes(|m| m.has_notes, clips_or_comps),
        c::GLUE_CLIPS => clips,
        c::COALESCE_VCA => known(f.coalesce_vca),
        c::FLATTEN_COMPS => track(|t| t.has_comp_groups),
        c::TOGGLE_MASTER_LANE => f.has_master,
        c::ADD_MIDI_CLIP => track(|t| t.allows_clips),
        c::NORMALIZE_CLIPS => one_clip && !f.single_is_midi,
        c::CONVERT_TO_COMP => f.audio_clip_selected,
        c::ADD_WARP_MARKER => one_clip && known(f.playhead_over_selected_clip),
        c::DELETE_WARP_MARKER => known(f.warp_marker_at_playhead),
        c::TOGGLE_FOLLOW_TEMPO => one_clip || one_comp,
        c::REVERSE_CLIPS
        | c::MUTE_CLIPS
        | c::LOOP_CLIPS
        | c::RESET_CLIP_GAIN
        | c::REMOVE_FADES
        | c::RENAME_CLIP
        | c::DETECT_TEMPO
        | c::DETECT_BARS
        | c::DETECT_BEAT_GRID
        | c::SET_CLIP_TEMPO
        | c::CLEAR_WARP_MARKERS
        | c::STRETCH_CLIP_TO_LENGTH
        | c::STRETCH_CLIP_TO_TEMPO
        | c::TRANSPOSE_CLIP
        | c::TOGGLE_CLIP_FORMANTS
        | c::RESET_CLIP_TIME_AND_PITCH => one_clip,
        c::RENAME_COMP | c::DUPLICATE_COMP | c::DELETE_COMP | c::UNPACK_TAKES => one_comp,
        c::RENAME_TRACK => track(|t| t.can_be_renamed),
        // The one track there is exactly one of (the master) is neither copied nor deleted.
        c::DUPLICATE_TRACK | c::DELETE_TRACK => track(|t| t.can_be_deleted),
        c::SAVE_TRACK_AS_TEMPLATE | c::FREEZE_SELECTED_TRACK => track(|t| !t.is_master),
        c::MOVE_TRACK_UP | c::MOVE_TRACK_DOWN => track(|t| t.can_be_reordered),
        c::MUTE_SELECTED_TRACK | c::RESET_TRACK_HEIGHT => f.track.is_some(),
        // Not the master: soloing the output silences the mix.
        c::SOLO_SELECTED_TRACK | c::SOLO_EXCLUSIVE_TRACK | c::SOLO_SAFE_TRACK => {
            track(|t| t.allows_solo)
        }
        // The master and a VCA (no clips) are never rendered ahead.
        c::ALWAYS_LIVE_TRACK => track(|t| !t.is_master && t.allows_clips),
        c::ARM_SELECTED_TRACK => track(|t| t.allows_arm),
        c::MONITOR_SELECTED_TRACK => track(|t| t.allows_monitoring),
        c::TOGGLE_TRACK_MASTER_SEND => track(|t| t.allows_hardware_output),
        c::CYCLE_FOLDER_FOLD => track(|t| t.is_folder),
        c::ADD_MARKER_AT_MOUSE | c::ADD_TEMPO_POINT_AT_MOUSE | c::ADD_METER_POINT_AT_MOUSE => {
            mouse(|m| m.has_cursor)
        }
        c::ADD_REGION_MOUSE_TO_PLAYHEAD => mouse(|m| m.can_add_region_to_playhead),
        c::ADD_WARP_MARKER_AT_MOUSE => mouse(|m| m.clip_can_warp),
        c::DELETE_WARP_MARKER_AT_MOUSE => mouse(|m| m.warp_marker),
        c::DELETE_MARKERS => f.markers_selected,
        c::DELETE_TEMPO_POINTS => f.tempo_points_selected,
        c::DESELECT_ALL => clips_or_comps,
        c::COPY_FX_BLOCK => f.fx_block.is_none_or(|(copy, _)| copy),
        c::PASTE_FX_BLOCK => f.fx_block.is_none_or(|(_, paste)| paste),
        c::NUDGE_SPLICE_LEFT | c::NUDGE_SPLICE_RIGHT => known(f.comp_at_playhead),
        _ => true,
    }
}
