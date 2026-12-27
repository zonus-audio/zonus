//! Commands and shortcuts (`Tests_CommandSearch`, the pinned-id test of the C++ `CommandIDs`, and
//! the keymap kept as its differences from the defaults).

use zonus_app_core::commands::*;
use zonus_app_core::keymap::KeyMap;
use zonus_app_core::keys::{Key, KeyPress, Mods};
use zonus_app_core::snap_grid::SnapGrid;

/// Every id as C++ numbers it: they are persisted, so none may ever move.
const PINNED: &[(CommandId, u32)] = &[
    (NEW_PROJECT, 0x2000),
    (OPEN_PROJECT, 0x2001),
    (SAVE_PROJECT, 0x2002),
    (SAVE_PROJECT_AS_FOLDER, 0x2003),
    (SAVE_PROJECT_AS_ARCHIVE, 0x2004),
    (IMPORT_AUDIO, 0x2005),
    (AUDIO_SETTINGS, 0x2006),
    (UNDO, 0x2007),
    (REDO, 0x2008),
    (SPLIT_CLIPS, 0x2009),
    (DELETE_CLIPS, 0x200a),
    (DUPLICATE_CLIPS, 0x200b),
    (CUT_CLIPS, 0x200c),
    (COPY_CLIPS, 0x200d),
    (PASTE_CLIPS, 0x200e),
    (GLUE_CLIPS, 0x200f),
    (CYCLE_RIPPLE_MODE, 0x2010),
    (ADD_TRACK, 0x2011),
    (ADD_VCA_TRACK, 0x2012),
    (COALESCE_VCA, 0x2013),
    (FLATTEN_COMPS, 0x2014),
    (TRANSPORT_PLAY_STOP, 0x2015),
    (TRANSPORT_RECORD, 0x2016),
    (RETURN_TO_START, 0x2017),
    (PREVIOUS_BAR, 0x2018),
    (NEXT_BAR, 0x2019),
    (PREVIOUS_MARKER, 0x201a),
    (NEXT_MARKER, 0x201b),
    (SHOW_MIXER, 0x201c),
    (SHOW_TEMPO_MAP, 0x201d),
    (SHOW_SEND_MATRIX, 0x201e),
    (SHOW_INSPECTOR, 0x201f),
    (SHOW_BROWSER, 0x2020),
    (SHOW_PIANO_ROLL, 0x2021),
    (SHOW_MIDI_KEYBOARD, 0x2022),
    (ADD_MIDI_CLIP, 0x2023),
    (SHOW_MARKERS, 0x2024),
    (SHOW_AUTOMATION, 0x2025),
    (AUTOMATION_LANES_TALLER, 0x2026),
    (AUTOMATION_LANES_SHORTER, 0x2027),
    (AUTOSCROLL, 0x2028),
    (TOGGLE_SNAP, 0x2029),
    (MONO_WAVEFORM, 0x202a),
    (ZOOM_IN_HORIZONTAL, 0x202b),
    (ZOOM_OUT_HORIZONTAL, 0x202c),
    (ZOOM_IN_VERTICAL, 0x202d),
    (ZOOM_OUT_VERTICAL, 0x202e),
    (ZOOM_RESET, 0x202f),
    (SETTINGS, 0x2030),
    (PROJECT_SETTINGS, 0x2031),
    (SCAN_PLUGINS, 0x2032),
    (PLUGIN_FORMATS, 0x2033),
    (ABOUT, 0x2034),
    (REVERSE_CLIPS, 0x2035),
    (MUTE_CLIPS, 0x2036),
    (LOOP_CLIPS, 0x2037),
    (NORMALIZE_CLIPS, 0x2038),
    (RESET_CLIP_GAIN, 0x2039),
    (REMOVE_FADES, 0x203a),
    (RENAME_CLIP, 0x203b),
    (CONVERT_TO_COMP, 0x203c),
    (QUANTIZE_STARTS, 0x203d),
    (DETECT_TEMPO, 0x203e),
    (DETECT_BARS, 0x203f),
    (DETECT_BEAT_GRID, 0x2040),
    (ALIGN_BARS, 0x2041),
    (RENAME_COMP, 0x2042),
    (DUPLICATE_COMP, 0x2043),
    (DELETE_COMP, 0x2044),
    (UNPACK_TAKES, 0x2045),
    (RENAME_TRACK, 0x2046),
    (DUPLICATE_TRACK, 0x2047),
    (DELETE_TRACK, 0x2048),
    (MOVE_TRACK_UP, 0x2049),
    (MOVE_TRACK_DOWN, 0x204a),
    (TOGGLE_TOOLBAR, 0x204b),
    (TRANSPORT_STOP, 0x204c),
    (TOGGLE_LOOP, 0x204d),
    (TOGGLE_METRONOME, 0x204e),
    (TOGGLE_PUNCH, 0x204f),
    (SET_PUNCH_IN, 0x2050),
    (SET_PUNCH_OUT, 0x2051),
    (CYCLE_COUNT_IN, 0x2052),
    (GO_TO_END, 0x2053),
    (MUTE_SELECTED_TRACK, 0x2054),
    (SOLO_SELECTED_TRACK, 0x2055),
    (SOLO_EXCLUSIVE_TRACK, 0x2056),
    (SOLO_SAFE_TRACK, 0x2057),
    (ARM_SELECTED_TRACK, 0x2058),
    (MONITOR_SELECTED_TRACK, 0x2059),
    (TOGGLE_TRACK_MASTER_SEND, 0x205a),
    (CYCLE_FOLDER_FOLD, 0x205b),
    (RESET_TRACK_HEIGHT, 0x205c),
    (TOGGLE_MONO_MONITOR, 0x205d),
    (TOGGLE_DIM_MONITOR, 0x205e),
    (SNAP_TARGET_GRID, 0x205f),
    (SNAP_TARGET_EVENTS, 0x2060),
    (SNAP_TARGET_MARKERS, 0x2061),
    (SNAP_TARGET_PLAYHEAD, 0x2062),
    (TOGGLE_MAGNETIC_SNAP, 0x2063),
    (CYCLE_SNAP_RESOLUTION, 0x2064),
    (ADD_MARKER_AT_PLAYHEAD, 0x2065),
    (DELETE_MARKERS, 0x2066),
    (SELECT_ALL_CLIPS, 0x2067),
    (DESELECT_ALL, 0x2068),
    (DELETE_TEMPO_POINTS, 0x2069),
    (COPY_FX_BLOCK, 0x206a),
    (PASTE_FX_BLOCK, 0x206b),
    (NUDGE_SPLICE_LEFT, 0x206c),
    (NUDGE_SPLICE_RIGHT, 0x206d),
    (ASSIGN_TAKE1, 0x206e),
    (ASSIGN_TAKE2, 0x206f),
    (ASSIGN_TAKE3, 0x2070),
    (ASSIGN_TAKE4, 0x2071),
    (ASSIGN_TAKE5, 0x2072),
    (ASSIGN_TAKE6, 0x2073),
    (ASSIGN_TAKE7, 0x2074),
    (ASSIGN_TAKE8, 0x2075),
    (ASSIGN_TAKE9, 0x2076),
    (SCROLL_TO_PLAYHEAD, 0x2077),
    (SHOW_FX_PANEL, 0x2078),
    (EXPORT_AUDIO, 0x2079),
    (FREEZE_SELECTED_TRACK, 0x207a),
    (PANIC, 0x207b),
    (TOGGLE_FX_TAILS_AFTER_STOP, 0x207c),
    (ADD_WARP_MARKER, 0x207d),
    (CLEAR_WARP_MARKERS, 0x207e),
    (TOGGLE_FOLLOW_TEMPO, 0x207f),
    (STRETCH_CLIP_TO_LENGTH, 0x2080),
    (STRETCH_CLIP_TO_TEMPO, 0x2081),
    (TRANSPOSE_CLIP, 0x2082),
    (TOGGLE_CLIP_FORMANTS, 0x2083),
    (RESET_CLIP_TIME_AND_PITCH, 0x2084),
    (ADD_MARKER_AT_MOUSE, 0x2085),
    (ADD_REGION_MOUSE_TO_PLAYHEAD, 0x2086),
    (ADD_TEMPO_POINT_AT_MOUSE, 0x2087),
    (ADD_METER_POINT_AT_MOUSE, 0x2088),
    (ADD_WARP_MARKER_AT_MOUSE, 0x2089),
    (SET_CLIP_TEMPO, 0x208a),
    (SHOW_GENERATED_WARP, 0x208b),
    (DELETE_WARP_MARKER, 0x208c),
    (DELETE_WARP_MARKER_AT_MOUSE, 0x208d),
    (IMPORT_REAPER_PROJECT, 0x208e),
    (FILL_CLIP_WITH_CLICK, 0x208f),
    (SHOW_EVENT_LIST, 0x2090),
    (BROWSE_JSFX, 0x2091),
    (GRID_OVER_CLIPS, 0x2092),
    (EXPLODE_CLIP_TO_TRACKS, 0x2093),
    (CREATE_INSTRUMENT_OUTPUT_TRACKS, 0x2094),
    (TOGGLE_MASTER_LANE, 0x2095),
    (SAVE_MIDI_CLIPS, 0x2096),
    (SAVE_TRACK_AS_MIDI, 0x2097),
    (EXPORT_MIDI_FILE, 0x2098),
    (ADD_CLICK_TRACK, 0x2099),
    (WAVEFORM_PLAIN, 0x209a),
    (WAVEFORM_COLOURED, 0x209b),
    (WAVEFORM_SPECTROGRAM, 0x209c),
    (WAVEFORM_COLOURS, 0x209d),
    (BROWSE_PRESETS, 0x209e),
    (SAVE_TRACK_AS_TEMPLATE, 0x209f),
    (EDIT_MACROS, 0x20a0),
    (RECORD_MACRO, 0x20a1),
    (SHOW_PERFORMANCE, 0x20a2),
    (ALWAYS_LIVE_TRACK, 0x20a3),
    (IMPORT_LOGIC_PROJECT, 0x20a4),
];

#[test]
fn every_id_is_where_cpp_put_it_and_every_command_is_described() {
    for (id, want) in PINNED {
        assert_eq!(id.0, *want, "{id:?}");
    }
    assert_eq!(ALL.len(), PINNED.len(), "the app lists every command");
    for id in ALL {
        let i = info(*id).unwrap_or_else(|| panic!("{id:?} has no info"));
        assert!(!i.name.is_empty() && !i.category.is_empty(), "{id:?}");
    }
    let mut sorted: Vec<u32> = ALL.iter().map(|c| c.0).collect();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), ALL.len(), "listed once each");
}

#[test]
fn default_keys_and_names_follow_cpp() {
    let defaults = KeyMap::app_defaults();
    let k = |c: CommandId| defaults.keys_for(c).to_vec();
    assert_eq!(
        k(SAVE_PROJECT),
        vec![KeyPress::new(Key::Char('s'), Mods::COMMAND)]
    );
    assert_eq!(k(PANIC), vec![KeyPress::new(Key::Escape, Mods::SHIFT)]);
    assert_eq!(
        k(ASSIGN_TAKE3),
        vec![KeyPress::new(Key::Char('3'), Mods::NONE)]
    );
    assert_eq!(
        k(PROJECT_SETTINGS),
        vec![KeyPress::new(
            Key::Char(','),
            Mods::COMMAND.with(Mods::SHIFT)
        )]
    );
    assert_eq!(info(EXPORT_AUDIO).unwrap().category, "File");
    assert_eq!(assigned_take(ASSIGN_TAKE9), Some(9));
    assert_eq!(assigned_take(SAVE_PROJECT), None);

    let mut ctx = NameContext::default();
    assert_eq!(display(SPLIT_CLIPS, &ctx).unwrap().0, "Split at Playhead");
    ctx.midi_editor_focus = true;
    assert_eq!(
        display(SPLIT_CLIPS, &ctx).unwrap().0,
        "Split Notes at Cursor"
    );
    ctx.ripple_mode = 2;
    ctx.count_in_bars = 1;
    ctx.snap_grid = SnapGrid::Div16T;
    ctx.selected_track_frozen = true;
    assert_eq!(
        display(CYCLE_RIPPLE_MODE, &ctx).unwrap().0,
        "Ripple Edit: All Tracks"
    );
    assert_eq!(
        display(CYCLE_COUNT_IN, &ctx).unwrap().0,
        "Count-In: 1 bar(s)"
    );
    assert_eq!(
        display(CYCLE_SNAP_RESOLUTION, &ctx).unwrap().0,
        "Snap Resolution: 1/16T"
    );
    assert_eq!(
        display(FREEZE_SELECTED_TRACK, &ctx).unwrap().0,
        "Unfreeze Track"
    );
    assert!(
        display(CYCLE_RIPPLE_MODE, &ctx)
            .unwrap()
            .1
            .contains('\u{2192}'),
        "the arrows survived"
    );

    assert!(!is_allowed_in_macro(UNDO) && !is_allowed_in_macro(RECORD_MACRO));
    assert!(is_allowed_in_macro(SPLIT_CLIPS));
    assert!(is_macro_id(CommandId(0x100000)) && !is_macro_id(RECORD_MACRO));
}

#[test]
fn a_keys_text_reads_back_and_is_written_the_same() {
    let kp = |d| KeyPress::from_description(d).unwrap();
    for (text, key) in [
        ("command + S", KeyPress::new(Key::Char('s'), Mods::COMMAND)),
        ("shift + escape", KeyPress::new(Key::Escape, Mods::SHIFT)),
        (
            "option + command + M",
            KeyPress::new(Key::Char('m'), Mods::COMMAND.with(Mods::ALT)),
        ),
        ("cursor left", KeyPress::new(Key::Left, Mods::NONE)),
        ("shift + spacebar", KeyPress::new(Key::Space, Mods::SHIFT)),
        ("F12", KeyPress::new(Key::F(12), Mods::NONE)),
        ("numpad 7", KeyPress::new(Key::NumPad('7'), Mods::NONE)),
        (
            "shift + option + !",
            KeyPress::new(Key::Char('!'), Mods::SHIFT.with(Mods::ALT)),
        ),
    ] {
        assert_eq!(kp(text), key, "{text}");
        assert_eq!(key.description(), text, "written back the same");
    }
    assert_eq!(
        kp("cmd+shift+z"),
        KeyPress::new(Key::Char('z'), Mods::COMMAND.with(Mods::SHIFT))
    );
    assert_eq!(
        kp("F1"),
        KeyPress::new(Key::F(1), Mods::NONE),
        "F1 is not F15's prefix"
    );
}

#[test]
fn search_finds_by_every_word() {
    let w = search_words("  Norm   CLIP ");
    assert_eq!(w, vec!["norm", "clip"]);
    assert!(search_matches(&w, "Normalize", "Clip", &[]));
    assert!(!search_matches(&w, "Normalize", "Track", &[]));
    assert!(search_matches(
        &search_words("command + s"),
        "Save",
        "File",
        &["command + S".into()]
    ));
    assert!(
        !search_matches(&search_words("vefi"), "Save", "File", &[]),
        "no match across fields"
    );
    assert!(
        search_matches(&search_words(""), "Anything", "x", &[]),
        "nothing typed: everything"
    );
}

#[test]
fn snap_grid_persists_by_position_and_cycles() {
    assert_eq!(SnapGrid::from_int(4), SnapGrid::Div8);
    assert_eq!(
        SnapGrid::from_int(42),
        SnapGrid::Beat,
        "out of range: the default"
    );
    assert_eq!(SnapGrid::Div16T.next(), SnapGrid::Bar, "wraps");
    assert_eq!(SnapGrid::Div8T.to_int(), 7);
    let meter = zonus_model::meter_map::MeterMap::default();
    assert_eq!(SnapGrid::Div8T.step_in_beats(&meter, 0.0), 1.0 / 3.0);
    assert_eq!(
        SnapGrid::Beat.step_in_beats(&meter, 0.0),
        1.0,
        "4/4: a quarter"
    );
}

fn ids_with_macro() -> Vec<CommandId> {
    let mut ids = ALL.to_vec();
    ids.push(CommandId(0x100000));
    ids
}

#[test]
fn the_keymap_is_kept_as_its_differences_from_the_defaults() {
    let stop = KeyPress::new(Key::Space, Mods::SHIFT);
    let macro_key = KeyPress::new(Key::Char('!'), Mods::SHIFT.with(Mods::ALT));
    let save = KeyPress::new(Key::Char('s'), Mods::COMMAND);
    let mut m = KeyMap::with_defaults(&ids_with_macro());
    m.add(TRANSPORT_STOP, stop);
    m.add(CommandId(0x100000), macro_key);
    m.remove(SAVE_PROJECT, &save);
    let mut back = KeyMap::with_defaults(&ids_with_macro());
    back.from_json(&m.to_json());
    assert_eq!(back, m, "keymap.json holds exactly the differences");

    let dir = std::env::temp_dir().join(format!("zonus-keymap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(
        KeyMap::load(&dir, &ids_with_macro()),
        KeyMap::with_defaults(&ids_with_macro()),
        "the defaults where there is no file"
    );
    m.save(&dir).unwrap();
    let kept = KeyMap::load(&dir, &ids_with_macro());
    assert_eq!(kept.command_for(&stop), Some(TRANSPORT_STOP));
    assert_eq!(kept.keys_for(CommandId(0x100000)), &[macro_key]);
    assert_eq!(
        kept.command_for(&save),
        None,
        "a default taken away stays away"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
