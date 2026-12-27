//! Whether a command can run now (C++ `getCommandInfo`'s `setActive`), from the facts the app
//! gathers: each rule as C++ has it, a fact no panel reported leaving its commands enabled, and a
//! command with no rule always enabled.

use zonus_app_core::command_state::*;
use zonus_app_core::commands as c;

fn on(id: c::CommandId, f: &CommandFacts) -> bool {
    enabled(id, f)
}

#[test]
fn undo_redo_and_export_follow_the_project() {
    let mut f = CommandFacts::default();
    assert!(
        !on(c::UNDO, &f) && !on(c::REDO, &f),
        "nothing to undo or redo"
    );
    assert!(!on(c::EXPORT_AUDIO, &f), "nothing to export");
    assert!(!on(c::EXPORT_MIDI_FILE, &f));
    f.can_undo = true;
    f.has_content = true;
    f.any_midi_clips = true;
    assert!(on(c::UNDO, &f) && !on(c::REDO, &f));
    assert!(on(c::EXPORT_AUDIO, &f) && on(c::EXPORT_MIDI_FILE, &f));
    assert!(
        on(c::SAVE_PROJECT, &f) && on(c::ADD_TRACK, &f),
        "no rule: enabled"
    );
}

#[test]
fn the_clip_verbs_need_their_selection() {
    let mut f = CommandFacts::default();
    for id in [
        c::DELETE_CLIPS,
        c::COPY_CLIPS,
        c::GLUE_CLIPS,
        c::DUPLICATE_CLIPS,
        c::DETECT_TEMPO,
    ] {
        assert!(!on(id, &f), "{id:?} with nothing selected");
    }
    f.clips_selected = 2;
    assert!(on(c::DELETE_CLIPS, &f) && on(c::GLUE_CLIPS, &f));
    assert!(
        !on(c::DETECT_TEMPO, &f) && !on(c::RENAME_CLIP, &f),
        "one clip only"
    );
    f.clips_selected = 1;
    assert!(on(c::DETECT_TEMPO, &f) && on(c::NORMALIZE_CLIPS, &f));
    f.single_is_midi = true;
    assert!(
        !on(c::NORMALIZE_CLIPS, &f),
        "audio only: a MIDI clip has no samples to measure"
    );
    assert!(!on(c::PASTE_CLIPS, &f));
    f.clipboard = true;
    assert!(on(c::PASTE_CLIPS, &f));
    f.comps_selected = 1;
    f.clips_selected = 0;
    assert!(
        on(c::DUPLICATE_CLIPS, &f) && on(c::DESELECT_ALL, &f),
        "a comp counts"
    );
    assert!(on(c::RENAME_COMP, &f) && on(c::TOGGLE_FOLLOW_TEMPO, &f));
    assert!(!on(c::DELETE_CLIPS, &f), "but is no clip");
}

#[test]
fn the_midi_editors_focus_turns_the_edit_verbs_to_its_notes() {
    let mut f = CommandFacts {
        clips_selected: 1,
        clipboard: true,
        ..Default::default()
    };
    f.midi_editor = Some(MidiEditorFacts::default());
    assert!(!on(c::DELETE_CLIPS, &f), "no notes selected");
    assert!(!on(c::PASTE_CLIPS, &f), "its own clipboard is empty");
    assert!(!on(c::SPLIT_CLIPS, &f), "nothing under the edit cursor");
    f.midi_editor = Some(MidiEditorFacts {
        has_notes: true,
        has_selected_notes: true,
        has_clipboard: true,
        can_split_at_cursor: true,
    });
    for id in [
        c::DELETE_CLIPS,
        c::CUT_CLIPS,
        c::PASTE_CLIPS,
        c::SPLIT_CLIPS,
        c::QUANTIZE_STARTS,
    ] {
        assert!(on(id, &f), "{id:?}");
    }
    f.midi_editor = None;
    assert!(
        on(c::SPLIT_CLIPS, &f),
        "Split at Playhead has no rule in the lanes"
    );
}

#[test]
fn the_track_verbs_ask_the_selected_tracks_capabilities() {
    let mut f = CommandFacts::default();
    for id in [
        c::RENAME_TRACK,
        c::DELETE_TRACK,
        c::MUTE_SELECTED_TRACK,
        c::ADD_MIDI_CLIP,
    ] {
        assert!(!on(id, &f), "{id:?} with no track selected");
    }
    let master = TrackFacts {
        is_master: true,
        can_be_renamed: false,
        ..Default::default()
    };
    f.track = Some(master);
    assert!(on(c::MUTE_SELECTED_TRACK, &f));
    assert!(
        !on(c::SOLO_SELECTED_TRACK, &f),
        "soloing the output silences the mix"
    );
    assert!(!on(c::DELETE_TRACK, &f) && !on(c::FREEZE_SELECTED_TRACK, &f));
    assert!(!on(c::ADD_MIDI_CLIP, &f), "the master takes no clips");
    f.track = Some(TrackFacts {
        allows_clips: true,
        can_be_renamed: true,
        can_be_deleted: true,
        allows_solo: true,
        is_folder: false,
        ..Default::default()
    });
    for id in [
        c::RENAME_TRACK,
        c::DELETE_TRACK,
        c::SOLO_SELECTED_TRACK,
        c::ADD_MIDI_CLIP,
    ] {
        assert!(on(id, &f), "{id:?}");
    }
    assert!(!on(c::CYCLE_FOLDER_FOLD, &f), "not a folder");
}

#[test]
fn a_fact_no_panel_reported_leaves_its_commands_enabled() {
    let mut f = CommandFacts::default();
    for id in [
        c::EXPLODE_CLIP_TO_TRACKS,
        c::COALESCE_VCA,
        c::DELETE_WARP_MARKER,
        c::NUDGE_SPLICE_LEFT,
        c::ASSIGN_TAKE1,
        c::ADD_MARKER_AT_MOUSE,
        c::COPY_FX_BLOCK,
    ] {
        assert!(on(id, &f), "{id:?} unknown: enabled");
    }
    f.can_explode = Some(false);
    f.comp_at_playhead = Some(false);
    f.mouse = Some(MouseFacts::default());
    f.fx_block = Some((false, true));
    assert!(!on(c::EXPLODE_CLIP_TO_TRACKS, &f));
    assert!(!on(c::ASSIGN_TAKE9, &f) && !on(c::NUDGE_SPLICE_RIGHT, &f));
    assert!(
        !on(c::ADD_MARKER_AT_MOUSE, &f),
        "the mouse is not over the lanes"
    );
    assert!(!on(c::COPY_FX_BLOCK, &f) && on(c::PASTE_FX_BLOCK, &f));
}

#[test]
fn the_project_and_the_view_tell_the_core_facts() {
    use zonus_app_core::session::Session;
    use zonus_app_core::view_state::ViewState;
    use zonus_model::project::ClipInput;
    let mut s = Session::untitled(48_000.0, 24);
    let mut view = ViewState::default();
    let f = gather(&s.project, &view, false, Default::default());
    assert!(!f.can_undo && !f.has_content && f.has_master && f.track.is_none());
    assert!(!enabled(c::UNDO, &f) && !enabled(c::EXPORT_AUDIO, &f));

    let t = s.project.add_track("Drums", Default::default());
    let clip = s.project.add_clip(
        t,
        &ClipInput {
            name: "take".into(),
            length: 48_000,
            source_rate: 48_000.0,
            ..Default::default()
        },
        "take.wav",
    );
    view.select_track(Some(t));
    view.select_clip(clip);
    let f = gather(&s.project, &view, true, Default::default());
    println!("{f:?}");
    assert!(f.can_undo && f.has_content && f.clipboard);
    assert_eq!(
        (f.clips_selected, f.audio_clip_selected, f.single_is_midi),
        (1, true, false)
    );
    let track = f.track.expect("the selected track");
    assert!(track.allows_clips && track.can_be_deleted && !track.is_master);
    for id in [
        c::UNDO,
        c::EXPORT_AUDIO,
        c::NORMALIZE_CLIPS,
        c::DELETE_TRACK,
        c::PASTE_CLIPS,
    ] {
        assert!(enabled(id, &f), "{id:?}");
    }
    let master = s.project.master_track().unwrap();
    view.select_track(Some(master));
    let f = gather(&s.project, &view, true, Default::default());
    assert!(f.track.unwrap().is_master && !enabled(c::DELETE_TRACK, &f));
}

#[test]
fn delete_takes_the_keyed_strips_selection_too() {
    use zonus_app_core::clip_commands::KeyFocus;
    use zonus_app_core::session::Session;
    use zonus_app_core::view_state::ViewState;
    let s = Session::untitled(48_000.0, 24);
    let mut view = ViewState::default();
    view.select_tempo_points(vec![0]);
    let lanes = gather(&s.project, &view, false, KeyFocus::Lanes);
    assert!(
        !enabled(c::DELETE_CLIPS, &lanes),
        "the lanes have the keys: no clip selected"
    );
    let tempo = gather(&s.project, &view, false, KeyFocus::Tempo);
    assert!(enabled(c::DELETE_CLIPS, &tempo), "the tempo lane's point");
    assert!(!enabled(c::COPY_CLIPS, &tempo), "Copy is the clips' only");
    view.select_tempo_points(Vec::new());
    let tempo = gather(&s.project, &view, false, KeyFocus::Tempo);
    assert!(!enabled(c::DELETE_CLIPS, &tempo));
}
