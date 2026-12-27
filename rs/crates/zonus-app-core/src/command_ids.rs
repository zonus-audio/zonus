//! The application's commands (the C++ `ui::CommandIDs` and what `getCommandInfo` says about each):
//! one source of truth for the menus, the toolbars and the shortcuts.
//!
//! **The ids are APPEND-ONLY.** They are persisted as numbers: in `keymap.json` and in the
//! toolbar, menu and context-menu specs in `ui.json`. A command added in the middle renumbers every
//! command after it and silently repoints every saved shortcut and button -- it happened three
//! times in C++. `tests/commands.rs` pins every id.
//!
//! The names, descriptions, categories and default keys were taken from the C++ source by a script;
//! the few that depend on the app's state are `display_name`'s. Whether a command is active or
//! ticked is the app's state, so it is asked of the app (`CommandState`), not stored here.

/// A command's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CommandId(pub u32);

/// The first id of the user's macros (C++ `model::kFirstMacroCommandId`); far above every command.
pub const FIRST_MACRO_COMMAND_ID: u32 = 0x100000;

pub const NEW_PROJECT: CommandId = CommandId(0x2000);
pub const OPEN_PROJECT: CommandId = CommandId(0x2001);
pub const SAVE_PROJECT: CommandId = CommandId(0x2002);
pub const SAVE_PROJECT_AS_FOLDER: CommandId = CommandId(0x2003);
pub const SAVE_PROJECT_AS_ARCHIVE: CommandId = CommandId(0x2004);
pub const IMPORT_AUDIO: CommandId = CommandId(0x2005);
pub const AUDIO_SETTINGS: CommandId = CommandId(0x2006);
pub const UNDO: CommandId = CommandId(0x2007);
pub const REDO: CommandId = CommandId(0x2008);
pub const SPLIT_CLIPS: CommandId = CommandId(0x2009);
pub const DELETE_CLIPS: CommandId = CommandId(0x200a);
pub const DUPLICATE_CLIPS: CommandId = CommandId(0x200b);
pub const CUT_CLIPS: CommandId = CommandId(0x200c);
pub const COPY_CLIPS: CommandId = CommandId(0x200d);
pub const PASTE_CLIPS: CommandId = CommandId(0x200e);
pub const GLUE_CLIPS: CommandId = CommandId(0x200f);
pub const CYCLE_RIPPLE_MODE: CommandId = CommandId(0x2010);
pub const ADD_TRACK: CommandId = CommandId(0x2011);
pub const ADD_VCA_TRACK: CommandId = CommandId(0x2012);
pub const COALESCE_VCA: CommandId = CommandId(0x2013);
pub const FLATTEN_COMPS: CommandId = CommandId(0x2014);
pub const TRANSPORT_PLAY_STOP: CommandId = CommandId(0x2015);
pub const TRANSPORT_RECORD: CommandId = CommandId(0x2016);
pub const RETURN_TO_START: CommandId = CommandId(0x2017);
pub const PREVIOUS_BAR: CommandId = CommandId(0x2018);
pub const NEXT_BAR: CommandId = CommandId(0x2019);
pub const PREVIOUS_MARKER: CommandId = CommandId(0x201a);
pub const NEXT_MARKER: CommandId = CommandId(0x201b);
pub const SHOW_MIXER: CommandId = CommandId(0x201c);
pub const SHOW_TEMPO_MAP: CommandId = CommandId(0x201d);
pub const SHOW_SEND_MATRIX: CommandId = CommandId(0x201e);
pub const SHOW_INSPECTOR: CommandId = CommandId(0x201f);
pub const SHOW_BROWSER: CommandId = CommandId(0x2020);
pub const SHOW_PIANO_ROLL: CommandId = CommandId(0x2021);
pub const SHOW_MIDI_KEYBOARD: CommandId = CommandId(0x2022);
pub const ADD_MIDI_CLIP: CommandId = CommandId(0x2023);
pub const SHOW_MARKERS: CommandId = CommandId(0x2024);
pub const SHOW_AUTOMATION: CommandId = CommandId(0x2025);
pub const AUTOMATION_LANES_TALLER: CommandId = CommandId(0x2026);
pub const AUTOMATION_LANES_SHORTER: CommandId = CommandId(0x2027);
pub const AUTOSCROLL: CommandId = CommandId(0x2028);
pub const TOGGLE_SNAP: CommandId = CommandId(0x2029);
pub const MONO_WAVEFORM: CommandId = CommandId(0x202a);
pub const ZOOM_IN_HORIZONTAL: CommandId = CommandId(0x202b);
pub const ZOOM_OUT_HORIZONTAL: CommandId = CommandId(0x202c);
pub const ZOOM_IN_VERTICAL: CommandId = CommandId(0x202d);
pub const ZOOM_OUT_VERTICAL: CommandId = CommandId(0x202e);
pub const ZOOM_RESET: CommandId = CommandId(0x202f);
pub const SETTINGS: CommandId = CommandId(0x2030);
pub const PROJECT_SETTINGS: CommandId = CommandId(0x2031);
pub const SCAN_PLUGINS: CommandId = CommandId(0x2032);
pub const PLUGIN_FORMATS: CommandId = CommandId(0x2033);
pub const ABOUT: CommandId = CommandId(0x2034);
pub const REVERSE_CLIPS: CommandId = CommandId(0x2035);
pub const MUTE_CLIPS: CommandId = CommandId(0x2036);
pub const LOOP_CLIPS: CommandId = CommandId(0x2037);
pub const NORMALIZE_CLIPS: CommandId = CommandId(0x2038);
pub const RESET_CLIP_GAIN: CommandId = CommandId(0x2039);
pub const REMOVE_FADES: CommandId = CommandId(0x203a);
pub const RENAME_CLIP: CommandId = CommandId(0x203b);
pub const CONVERT_TO_COMP: CommandId = CommandId(0x203c);
pub const QUANTIZE_STARTS: CommandId = CommandId(0x203d);
pub const DETECT_TEMPO: CommandId = CommandId(0x203e);
pub const DETECT_BARS: CommandId = CommandId(0x203f);
pub const DETECT_BEAT_GRID: CommandId = CommandId(0x2040);
pub const ALIGN_BARS: CommandId = CommandId(0x2041);
pub const RENAME_COMP: CommandId = CommandId(0x2042);
pub const DUPLICATE_COMP: CommandId = CommandId(0x2043);
pub const DELETE_COMP: CommandId = CommandId(0x2044);
pub const UNPACK_TAKES: CommandId = CommandId(0x2045);
pub const RENAME_TRACK: CommandId = CommandId(0x2046);
pub const DUPLICATE_TRACK: CommandId = CommandId(0x2047);
pub const DELETE_TRACK: CommandId = CommandId(0x2048);
pub const MOVE_TRACK_UP: CommandId = CommandId(0x2049);
pub const MOVE_TRACK_DOWN: CommandId = CommandId(0x204a);
pub const TOGGLE_TOOLBAR: CommandId = CommandId(0x204b);
pub const TRANSPORT_STOP: CommandId = CommandId(0x204c);
pub const TOGGLE_LOOP: CommandId = CommandId(0x204d);
pub const TOGGLE_METRONOME: CommandId = CommandId(0x204e);
pub const TOGGLE_PUNCH: CommandId = CommandId(0x204f);
pub const SET_PUNCH_IN: CommandId = CommandId(0x2050);
pub const SET_PUNCH_OUT: CommandId = CommandId(0x2051);
pub const CYCLE_COUNT_IN: CommandId = CommandId(0x2052);
pub const GO_TO_END: CommandId = CommandId(0x2053);
pub const MUTE_SELECTED_TRACK: CommandId = CommandId(0x2054);
pub const SOLO_SELECTED_TRACK: CommandId = CommandId(0x2055);
pub const SOLO_EXCLUSIVE_TRACK: CommandId = CommandId(0x2056);
pub const SOLO_SAFE_TRACK: CommandId = CommandId(0x2057);
pub const ARM_SELECTED_TRACK: CommandId = CommandId(0x2058);
pub const MONITOR_SELECTED_TRACK: CommandId = CommandId(0x2059);
pub const TOGGLE_TRACK_MASTER_SEND: CommandId = CommandId(0x205a);
pub const CYCLE_FOLDER_FOLD: CommandId = CommandId(0x205b);
pub const RESET_TRACK_HEIGHT: CommandId = CommandId(0x205c);
pub const TOGGLE_MONO_MONITOR: CommandId = CommandId(0x205d);
pub const TOGGLE_DIM_MONITOR: CommandId = CommandId(0x205e);
pub const SNAP_TARGET_GRID: CommandId = CommandId(0x205f);
pub const SNAP_TARGET_EVENTS: CommandId = CommandId(0x2060);
pub const SNAP_TARGET_MARKERS: CommandId = CommandId(0x2061);
pub const SNAP_TARGET_PLAYHEAD: CommandId = CommandId(0x2062);
pub const TOGGLE_MAGNETIC_SNAP: CommandId = CommandId(0x2063);
pub const CYCLE_SNAP_RESOLUTION: CommandId = CommandId(0x2064);
pub const ADD_MARKER_AT_PLAYHEAD: CommandId = CommandId(0x2065);
pub const DELETE_MARKERS: CommandId = CommandId(0x2066);
pub const SELECT_ALL_CLIPS: CommandId = CommandId(0x2067);
pub const DESELECT_ALL: CommandId = CommandId(0x2068);
pub const DELETE_TEMPO_POINTS: CommandId = CommandId(0x2069);
pub const COPY_FX_BLOCK: CommandId = CommandId(0x206a);
pub const PASTE_FX_BLOCK: CommandId = CommandId(0x206b);
pub const NUDGE_SPLICE_LEFT: CommandId = CommandId(0x206c);
pub const NUDGE_SPLICE_RIGHT: CommandId = CommandId(0x206d);
pub const ASSIGN_TAKE1: CommandId = CommandId(0x206e);
pub const ASSIGN_TAKE2: CommandId = CommandId(0x206f);
pub const ASSIGN_TAKE3: CommandId = CommandId(0x2070);
pub const ASSIGN_TAKE4: CommandId = CommandId(0x2071);
pub const ASSIGN_TAKE5: CommandId = CommandId(0x2072);
pub const ASSIGN_TAKE6: CommandId = CommandId(0x2073);
pub const ASSIGN_TAKE7: CommandId = CommandId(0x2074);
pub const ASSIGN_TAKE8: CommandId = CommandId(0x2075);
pub const ASSIGN_TAKE9: CommandId = CommandId(0x2076);
pub const SCROLL_TO_PLAYHEAD: CommandId = CommandId(0x2077);
pub const SHOW_FX_PANEL: CommandId = CommandId(0x2078);
pub const EXPORT_AUDIO: CommandId = CommandId(0x2079);
pub const FREEZE_SELECTED_TRACK: CommandId = CommandId(0x207a);
pub const PANIC: CommandId = CommandId(0x207b);
pub const TOGGLE_FX_TAILS_AFTER_STOP: CommandId = CommandId(0x207c);
pub const ADD_WARP_MARKER: CommandId = CommandId(0x207d);
pub const CLEAR_WARP_MARKERS: CommandId = CommandId(0x207e);
pub const TOGGLE_FOLLOW_TEMPO: CommandId = CommandId(0x207f);
pub const STRETCH_CLIP_TO_LENGTH: CommandId = CommandId(0x2080);
pub const STRETCH_CLIP_TO_TEMPO: CommandId = CommandId(0x2081);
pub const TRANSPOSE_CLIP: CommandId = CommandId(0x2082);
pub const TOGGLE_CLIP_FORMANTS: CommandId = CommandId(0x2083);
pub const RESET_CLIP_TIME_AND_PITCH: CommandId = CommandId(0x2084);
pub const ADD_MARKER_AT_MOUSE: CommandId = CommandId(0x2085);
pub const ADD_REGION_MOUSE_TO_PLAYHEAD: CommandId = CommandId(0x2086);
pub const ADD_TEMPO_POINT_AT_MOUSE: CommandId = CommandId(0x2087);
pub const ADD_METER_POINT_AT_MOUSE: CommandId = CommandId(0x2088);
pub const ADD_WARP_MARKER_AT_MOUSE: CommandId = CommandId(0x2089);
pub const SET_CLIP_TEMPO: CommandId = CommandId(0x208a);
pub const SHOW_GENERATED_WARP: CommandId = CommandId(0x208b);
pub const DELETE_WARP_MARKER: CommandId = CommandId(0x208c);
pub const DELETE_WARP_MARKER_AT_MOUSE: CommandId = CommandId(0x208d);
pub const IMPORT_REAPER_PROJECT: CommandId = CommandId(0x208e);
pub const FILL_CLIP_WITH_CLICK: CommandId = CommandId(0x208f);
pub const SHOW_EVENT_LIST: CommandId = CommandId(0x2090);
pub const BROWSE_JSFX: CommandId = CommandId(0x2091);
pub const GRID_OVER_CLIPS: CommandId = CommandId(0x2092);
pub const EXPLODE_CLIP_TO_TRACKS: CommandId = CommandId(0x2093);
pub const CREATE_INSTRUMENT_OUTPUT_TRACKS: CommandId = CommandId(0x2094);
pub const TOGGLE_MASTER_LANE: CommandId = CommandId(0x2095);
pub const SAVE_MIDI_CLIPS: CommandId = CommandId(0x2096);
pub const SAVE_TRACK_AS_MIDI: CommandId = CommandId(0x2097);
pub const EXPORT_MIDI_FILE: CommandId = CommandId(0x2098);
pub const ADD_CLICK_TRACK: CommandId = CommandId(0x2099);
pub const WAVEFORM_PLAIN: CommandId = CommandId(0x209a);
pub const WAVEFORM_COLOURED: CommandId = CommandId(0x209b);
pub const WAVEFORM_SPECTROGRAM: CommandId = CommandId(0x209c);
pub const WAVEFORM_COLOURS: CommandId = CommandId(0x209d);
pub const BROWSE_PRESETS: CommandId = CommandId(0x209e);
pub const SAVE_TRACK_AS_TEMPLATE: CommandId = CommandId(0x209f);
pub const EDIT_MACROS: CommandId = CommandId(0x20a0);
pub const RECORD_MACRO: CommandId = CommandId(0x20a1);
/// The first command the C++ app does not have: its `Commands.h` ends at `recordMacro`, and an id
/// it adds later must skip these.
pub const SHOW_PERFORMANCE: CommandId = CommandId(0x20a2);
/// The selected track never rendered ahead.
pub const ALWAYS_LIVE_TRACK: CommandId = CommandId(0x20a3);
/// A Logic Pro project imported as a new one; C++ imports REAPER's only.
pub const IMPORT_LOGIC_PROJECT: CommandId = CommandId(0x20a4);

/// What a command says about itself in its default state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CommandInfo {
    pub id: CommandId,
    pub name: &'static str,
    pub description: &'static str,
    pub category: &'static str,
}

const fn info(
    id: CommandId,
    name: &'static str,
    description: &'static str,
    category: &'static str,
) -> CommandInfo {
    CommandInfo {
        id,
        name,
        description,
        category,
    }
}

/// Every command but the nine take assignments, in id order; the state-dependent names are their
/// default state's.
#[rustfmt::skip]
pub(crate) static TABLE: &[CommandInfo] = &[
    info(NEW_PROJECT, "New Project", "Start a new empty project", "File"),
    info(OPEN_PROJECT, "Open...", "Open a project", "File"),
    info(SAVE_PROJECT, "Save", "Save the project to its current file", "File"),
    info(SAVE_PROJECT_AS_FOLDER, "Save As...", "Save the project as a folder bundle", "File"),
    info(SAVE_PROJECT_AS_ARCHIVE, "Save As Archive (.zonus)...", "Save the project as a single .zonus archive file", "File"),
    info(IMPORT_AUDIO, "Import Audio or MIDI...", "Import audio or MIDI files (several at once ask where to land)", "File"),
    info(AUDIO_SETTINGS, "Audio Settings...", "Configure audio devices", "File"),
    info(UNDO, "Undo", "Undo the last edit", "Edit"),
    info(REDO, "Redo", "Redo the last undone edit", "Edit"),
    info(DELETE_CLIPS, "Delete Clips", "Delete the selected clips", "Edit"),
    info(DUPLICATE_CLIPS, "Duplicate Clips", "Duplicate the selected clips", "Edit"),
    info(CUT_CLIPS, "Cut Clips", "Cut the selected clips to the clipboard", "Edit"),
    info(COPY_CLIPS, "Copy Clips", "Copy the selected clips to the clipboard", "Edit"),
    info(PASTE_CLIPS, "Paste Clips", "Paste clips at the playhead", "Edit"),
    info(GLUE_CLIPS, "Glue Clips", "Consolidate the selected clips into one", "Edit"),
    info(ADD_TRACK, "Add Track", "Add a new track", "Track"),
    info(ADD_VCA_TRACK, "Add VCA Group", "Add a VCA master that rides the faders of its members", "Track"),
    info(COALESCE_VCA, "Coalesce VCA Gain", "Bake this group's fader into its members and return it to unity", "Track"),
    info(FLATTEN_COMPS, "Flatten Comps on Selected Track", "Bake comp groups to a clip", "Track"),
    info(TRANSPORT_PLAY_STOP, "Play / Pause", "Play, or pause playback", "Transport"),
    info(TRANSPORT_RECORD, "Record", "Start / stop recording", "Transport"),
    info(RETURN_TO_START, "Return to Start", "Move the playhead to the timeline start", "Transport"),
    info(PREVIOUS_BAR, "Previous Bar", "Move the playhead to the previous bar line", "Transport"),
    info(NEXT_BAR, "Next Bar", "Move the playhead to the next bar line", "Transport"),
    info(PREVIOUS_MARKER, "Previous Marker", "Move the playhead to the previous marker", "Transport"),
    info(NEXT_MARKER, "Next Marker", "Move the playhead to the next marker", "Transport"),
    info(SHOW_MIXER, "Show Mixer", "Show / hide the mixer", "View"),
    info(SHOW_TEMPO_MAP, "Tempo Map Editor...", "Edit all tempo changes in a table", "View"),
    info(SHOW_SEND_MATRIX, "Routing Matrix", "Show / hide the routing matrix: every send, parent feed and hardware output", "View"),
    info(SHOW_INSPECTOR, "Inspector", "Show / hide the selection Inspector panel", "View"),
    info(SHOW_BROWSER, "Browser", "Show / hide the media browser panel", "View"),
    info(SHOW_PIANO_ROLL, "MIDI Editor", "Show / hide the piano roll", "View"),
    info(SHOW_MIDI_KEYBOARD, "MIDI Keyboard", "Show / hide the on-screen keyboard", "View"),
    info(SHOW_MARKERS, "Markers", "Show / hide the marker lane under the ruler", "View"),
    info(SHOW_AUTOMATION, "Automation", "Show / hide the automation envelope strip under the ruler. Pick which envelope it shows from the label beside it", "View"),
    info(AUTOMATION_LANES_TALLER, "Taller Envelope Lanes", "Make the selected tracks' envelope lanes one step taller (every track, with nothing selected)", "View"),
    info(AUTOMATION_LANES_SHORTER, "Shorter Envelope Lanes", "Make the selected tracks' envelope lanes one step shorter — press it down to the minimum to get them out of the way without hiding them (every track, with nothing selected)", "View"),
    info(AUTOSCROLL, "Auto-scroll", "Follow the playhead during playback", "View"),
    info(TOGGLE_SNAP, "Snap to Grid", "Snap dragged clips and tempo points to the bar/beat grid", "View"),
    info(MONO_WAVEFORM, "Mono Waveforms", "Draw clip waveforms folded to mono (off = one lane per source channel)", "View"),
    info(ZOOM_IN_HORIZONTAL, "Zoom In (Horizontal)", "Zoom the timeline in", "View"),
    info(ZOOM_OUT_HORIZONTAL, "Zoom Out (Horizontal)", "Zoom the timeline out", "View"),
    info(ZOOM_IN_VERTICAL, "Zoom In (Vertical)", "Make track lanes taller", "View"),
    info(ZOOM_OUT_VERTICAL, "Zoom Out (Vertical)", "Make track lanes shorter", "View"),
    info(ZOOM_RESET, "Reset Zoom", "Reset horizontal + vertical zoom to 100%", "View"),
    info(SETTINGS, "Settings...", "Open the settings window", "File"),
    info(PROJECT_SETTINGS, "Project Settings...", "Settings stored in this project's own file", "File"),
    info(SCAN_PLUGINS, "Scan for Plug-ins...", "Scan installed VST3 / LV2 / CLAP plug-ins", "Plug-in"),
    info(PLUGIN_FORMATS, "Plug-in Formats...", "Show hosted plug-in formats", "Help"),
    info(ABOUT, "About Zonus...", "About this application", "Help"),
    info(REVERSE_CLIPS, "Reverse Clip", "Reverse the selected clip", "Clip"),
    info(MUTE_CLIPS, "Mute Clip", "Mute / unmute the selected clip", "Clip"),
    info(LOOP_CLIPS, "Loop Clip", "Loop the selected clip to fill its window", "Clip"),
    info(NORMALIZE_CLIPS, "Normalize Clip", "Set the selected clip's gain so it peaks at 0 dBFS", "Clip"),
    info(RESET_CLIP_GAIN, "Reset Clip Gain", "Reset the selected clip's gain to 0 dB", "Clip"),
    info(REMOVE_FADES, "Remove Fades", "Clear both fades on the selected clip", "Clip"),
    info(RENAME_CLIP, "Rename Clip", "Type a new name over the selected clip's name", "Clip"),
    info(CONVERT_TO_COMP, "Convert to Comp", "Turn the selected clip(s) into a comp", "Clip"),
    info(DETECT_TEMPO, "Detect Tempo from Clip", "Estimate the tempo map from the selected clip", "Analyze"),
    info(DETECT_BARS, "Detect Bars (auto downbeats)", "Detect downbeats + a per-bar tempo map from the selected clip", "Analyze"),
    info(DETECT_BEAT_GRID, "Detect Beat Grid (follow tempo)", "A tempo point per beat so the grid follows the selected clip", "Analyze"),
    info(ALIGN_BARS, "Align Bars to Playhead", "Slide the grid so the nearest bar line lands on the playhead", "Analyze"),
    info(RENAME_COMP, "Rename Comp", "Type a new name over the selected comp's active chip", "Comp"),
    info(DUPLICATE_COMP, "Duplicate Comp", "Duplicate the selected comp's active comp", "Comp"),
    info(DELETE_COMP, "Delete Comp", "Delete the selected comp's active comp (keeps at least one)", "Comp"),
    info(UNPACK_TAKES, "Unpack Takes to Tracks", "Move each take of the selected comp to its own track", "Comp"),
    info(RENAME_TRACK, "Rename Track", "Type a new name over the selected track's name", "Track"),
    info(DUPLICATE_TRACK, "Duplicate Track", "Duplicate the selected track", "Track"),
    info(DELETE_TRACK, "Delete Track", "Delete the selected track(s)", "Track"),
    info(TOGGLE_TOOLBAR, "Toolbar", "Show / hide the command toolbar", "View"),
    info(TRANSPORT_STOP, "Stop", "Stop playback and finalize any recording", "Transport"),
    info(TOGGLE_LOOP, "Loop / Cycle", "Toggle cycle (loop) playback", "Transport"),
    info(TOGGLE_METRONOME, "Metronome", "Toggle the metronome click", "Transport"),
    info(TOGGLE_PUNCH, "Punch In/Out", "Toggle punch in/out recording over the punch region", "Transport"),
    info(SET_PUNCH_IN, "Set Punch-In at Playhead", "Set the punch-in point to the playhead position", "Transport"),
    info(SET_PUNCH_OUT, "Set Punch-Out at Playhead", "Set the punch-out point to the playhead position", "Transport"),
    info(GO_TO_END, "Go to End", "Move the playhead to the end of the last clip", "Transport"),
    info(MUTE_SELECTED_TRACK, "Mute Track", "Mute / unmute the selected track", "Track"),
    info(SOLO_SELECTED_TRACK, "Solo Track", "Solo / unsolo the selected track", "Track"),
    info(SOLO_EXCLUSIVE_TRACK, "Solo Track (Exclusive)", "Solo only the selected track; run again to clear all solos", "Track"),
    info(SOLO_SAFE_TRACK, "Solo-Safe Track", "Toggle solo-safe (never silenced by another track's solo)", "Track"),
    info(ALWAYS_LIVE_TRACK, "Always Live Track", "Never render the selected track's FX ahead, so what is turned on its devices is heard at once", "Track"),
    info(ARM_SELECTED_TRACK, "Arm Track for Recording", "Toggle record-arm on the selected track", "Track"),
    info(MONITOR_SELECTED_TRACK, "Input-Monitor Track", "Toggle input monitoring on the selected track", "Track"),
    info(TOGGLE_TRACK_MASTER_SEND, "Toggle Master Send", "Toggle the selected track's master / parent send", "Track"),
    info(CYCLE_FOLDER_FOLD, "Cycle Folder Fold", "Cycle the selected folder's fold state (expanded / small / collapsed)", "Track"),
    info(RESET_TRACK_HEIGHT, "Reset Track Height", "Reset the selected track's lane height to the default", "Track"),
    info(TOGGLE_MONO_MONITOR, "Mono Monitor", "Sum the master output to mono for mono-compatibility checks", "Monitor"),
    info(TOGGLE_DIM_MONITOR, "Dim Monitor", "Dim the master monitor level", "Monitor"),
    info(SNAP_TARGET_GRID, "Snap to Grid", "Snap dragged clips / points to the bar-beat grid lines", "View"),
    info(SNAP_TARGET_EVENTS, "Snap to Clip Edges", "Snap to other clips' start / end edges", "View"),
    info(SNAP_TARGET_MARKERS, "Snap to Markers", "Snap to marker / region positions", "View"),
    info(SNAP_TARGET_PLAYHEAD, "Snap to Playhead", "Snap to the playhead position", "View"),
    info(TOGGLE_MAGNETIC_SNAP, "Magnetic Snap", "Snap only when the drag comes close to a target", "View"),
    info(ADD_MARKER_AT_PLAYHEAD, "Add Marker at Playhead", "Add a marker at the current playhead position", "Marker"),
    info(DELETE_MARKERS, "Delete Marker(s)", "Delete the selected marker(s)", "Marker"),
    info(SELECT_ALL_CLIPS, "Select All", "Select every clip and comp in the project", "Edit"),
    info(DESELECT_ALL, "Deselect All", "Clear the clip / comp selection", "Edit"),
    info(DELETE_TEMPO_POINTS, "Delete Tempo Points", "Delete the selected tempo-map points", "Tempo"),
    info(COPY_FX_BLOCK, "Copy FX Block", "Copy the selected effect block (plug-in + settings)", "Plug-in"),
    info(PASTE_FX_BLOCK, "Paste FX Block", "Paste the copied effect block after the selection", "Plug-in"),
    info(NUDGE_SPLICE_LEFT, "Nudge Comp Splice Left", "Move the splice nearest the playhead ~10 ms earlier", "Comp"),
    info(NUDGE_SPLICE_RIGHT, "Nudge Comp Splice Right", "Move the splice nearest the playhead ~10 ms later", "Comp"),
    info(SCROLL_TO_PLAYHEAD, "Scroll to Playhead", "Centre the arrangement view on the playhead", "View"),
    info(SHOW_FX_PANEL, "FX", "Show / hide the FX panel that follows the selected track", "View"),
    info(EXPORT_AUDIO, "Export Audio...", "Render the project (or the loop region) to a WAV file", "File"),
    info(PANIC, "Panic (Silence)", "Stop, and put every filter, delay and reverb tail back to silence", "Transport"),
    info(TOGGLE_FX_TAILS_AFTER_STOP, "Let FX Tails Ring After Stop", "On: stopping leaves the reverb and delay tails to decay, as a desk does. Off: stop means stop.", "Transport"),
    info(ADD_WARP_MARKER, "Add Warp Marker at Playhead", "Pin the audio under the playhead, so dragging a marker stretches either side of it", "Time & Pitch"),
    info(CLEAR_WARP_MARKERS, "Clear Warp Markers", "Drop the markers you placed - the generated ones stay, they follow the tempo", "Time & Pitch"),
    info(TOGGLE_FOLLOW_TEMPO, "Follow Project Tempo", "Keep the clip or comp the same number of beats long however the tempo changes", "Time & Pitch"),
    info(STRETCH_CLIP_TO_LENGTH, "Stretch to Length", "Stretch the selected clip to a length in seconds", "Time & Pitch"),
    info(STRETCH_CLIP_TO_TEMPO, "Stretch to Tempo", "Stretch the selected clip from its own tempo to another", "Time & Pitch"),
    info(TRANSPOSE_CLIP, "Transpose", "Shift the selected clip's pitch without changing its length", "Time & Pitch"),
    info(TOGGLE_CLIP_FORMANTS, "Preserve Formants", "Hold the formants still while the pitch moves", "Time & Pitch"),
    info(RESET_CLIP_TIME_AND_PITCH, "Reset Time & Pitch", "Put the clip back to its own length and pitch, in one step", "Time & Pitch"),
    info(ADD_MARKER_AT_MOUSE, "Add Marker at Mouse Cursor", "Add a marker where the mouse is, not where the playhead is", "Marker"),
    info(ADD_REGION_MOUSE_TO_PLAYHEAD, "Add Region from Mouse to Playhead", "A named region spanning the two cursors", "Marker"),
    info(ADD_TEMPO_POINT_AT_MOUSE, "Add Tempo Point at Mouse Cursor", "A tempo point on the beat under the mouse, at the tempo already in effect there", "Marker"),
    info(ADD_METER_POINT_AT_MOUSE, "Add Time Signature at Mouse Cursor", "A meter change on the bar under the mouse, in the signature already in effect there", "Marker"),
    info(ADD_WARP_MARKER_AT_MOUSE, "Add Warp Marker at Mouse Cursor", "Pin the audio under the mouse, in the clip under the mouse", "Marker"),
    info(SET_CLIP_TEMPO, "Clip Tempo", "How fast this clip's own audio runs: what following the project tempo is measured against", "Time & Pitch"),
    info(SHOW_GENERATED_WARP, "Generated Warp Markers", "Show the warp markers follow-tempo places. Off by default: they restate the tempo lane and there is one per beat across a ramp. Hidden, they still work; they just cannot be seen or dragged", "View"),
    info(DELETE_WARP_MARKER, "Delete Warp Marker at Playhead", "Take out the marker under the playhead - the tempo takes its span back", "Time & Pitch"),
    info(DELETE_WARP_MARKER_AT_MOUSE, "Delete Warp Marker at Mouse Cursor", "Take out the warp marker under the mouse", "Marker"),
    info(IMPORT_REAPER_PROJECT, "Import REAPER Project...", "Open a REAPER .RPP project as a new Zonus project", "File"),
    info(IMPORT_LOGIC_PROJECT, "Import Logic Pro Project...", "Open a Logic Pro .logicx project as a new Zonus project", "File"),
    info(FILL_CLIP_WITH_CLICK, "Fill with Click", "Write a click into the selected MIDI clip(s), from the project's tempo and meter", "Edit"),
    info(SHOW_EVENT_LIST, "MIDI Events", "Show / hide the event list: every note and event in the selected clip, in editable columns", "View"),
    info(BROWSE_JSFX, "Get JSFX Effects...", "Install JSFX effects from the community repositories", "Plug-in"),
    info(GRID_OVER_CLIPS, "Grid Over Clips", "Draw the bar/beat grid faintly over the clips as well as behind them", "View"),
    info(EXPLODE_CLIP_TO_TRACKS, "Explode to Tracks", "One new track per channel of the selected multichannel clip(s), sharing its media", "Edit"),
    info(CREATE_INSTRUMENT_OUTPUT_TRACKS, "Create Tracks for Instrument Outputs", "Use every output of the selected track's instrument: a folder around the track, and a track per extra output fed by a send of its channels", "Track"),
    info(TOGGLE_MASTER_LANE, "Show Master Track", "Show the master bus as the top lane of the arrangement, where its fader and its plug-ins can be automated", "View"),
    info(SAVE_MIDI_CLIPS, "Save as MIDI File...", "Save what the selected MIDI clip(s) play as a Standard MIDI File", "Edit"),
    info(SAVE_TRACK_AS_MIDI, "Save Track as MIDI File...", "Save what the selected track's MIDI clips play as a Standard MIDI File", "Track"),
    info(EXPORT_MIDI_FILE, "Export MIDI File...", "Save what every track's MIDI clips play as one Standard MIDI File, a track each", "File"),
    info(ADD_CLICK_TRACK, "Add Click Track", "Add a track that plays a click for in-ear monitoring: the Metronome device and a click clip over the song, from its tempo and meter", "Track"),
    info(WAVEFORM_PLAIN, "Plain Waveforms", "Draw waveforms in their clip's colour -- a clip given a mode of its own keeps it", "View"),
    info(WAVEFORM_COLOURED, "Waveforms Coloured by Frequency", "Colour each waveform column by where its sound sits, low to high, in the colours Waveform Colours chooses. A clip given a mode of its own keeps it", "View"),
    info(WAVEFORM_SPECTROGRAM, "Spectrograms", "Draw each clip as time against frequency, its loudness as brightness -- for finding a hum, a click or a breath. A clip given a mode of its own keeps it", "View"),
    info(WAVEFORM_COLOURS, "Waveform Colours...", "Choose the colours waveforms coloured by frequency are drawn in, for the whole project -- a track or a clip may still have its own", "View"),
    info(BROWSE_PRESETS, "Browse Presets", "Every preset of every device, and your FX chains, in the Browser", "View"),
    info(SAVE_TRACK_AS_TEMPLATE, "Save Track as Template...", "Save the selected tracks -- a folder with everything in it -- as a template for the Browser's Presets tab", "Track"),
    info(EDIT_MACROS, "Edit Macros...", "Compose your own commands out of existing ones", "Macros"),
    info(RECORD_MACRO, "Record Macro", "Record the commands you run into a new macro; again to stop", "Macros"),
    info(SHOW_PERFORMANCE, "Performance", "Show / hide the performance panel: the audio deadline, the threads, and each track's and plug-in's share of a block", "View"),
    info(SPLIT_CLIPS, "Split at Playhead", "Split the selected clips at the playhead", "Edit"),
    info(CYCLE_RIPPLE_MODE, "Ripple Edit: Off", "Cycle ripple edit: off \u{2192} per-track \u{2192} all tracks", "Edit"),
    info(ADD_MIDI_CLIP, "Add MIDI Clip", "Create an empty MIDI clip at the cursor on the selected track and open it (hold \u{2318} for the playhead)", "Track"),
    info(QUANTIZE_STARTS, "Quantize Starts to Grid", "Snap the selected clip / comp starts to the grid", "Clip"),
    info(MOVE_TRACK_UP, "Move Track Up", "Move the selected track up", "Track"),
    info(MOVE_TRACK_DOWN, "Move Track Down", "Move the selected track down", "Track"),
    info(CYCLE_COUNT_IN, "Count-In: 0 bar(s)", "Cycle the count-in length (0 / 1 / 2 bars) before recording", "Transport"),
    info(CYCLE_SNAP_RESOLUTION, "Snap Resolution: Beat", "Step the snap resolution to the next value", "View"),
    info(FREEZE_SELECTED_TRACK, "Freeze Track", "Render this track's output, play that instead of its clips and FX chain, and lock it against edits", "Track"),
    info(ASSIGN_TAKE1, "Assign Take 1 at Playhead", "Assign take 1 to the comp part under the playhead", "Comp"),
    info(ASSIGN_TAKE2, "Assign Take 2 at Playhead", "Assign take 2 to the comp part under the playhead", "Comp"),
    info(ASSIGN_TAKE3, "Assign Take 3 at Playhead", "Assign take 3 to the comp part under the playhead", "Comp"),
    info(ASSIGN_TAKE4, "Assign Take 4 at Playhead", "Assign take 4 to the comp part under the playhead", "Comp"),
    info(ASSIGN_TAKE5, "Assign Take 5 at Playhead", "Assign take 5 to the comp part under the playhead", "Comp"),
    info(ASSIGN_TAKE6, "Assign Take 6 at Playhead", "Assign take 6 to the comp part under the playhead", "Comp"),
    info(ASSIGN_TAKE7, "Assign Take 7 at Playhead", "Assign take 7 to the comp part under the playhead", "Comp"),
    info(ASSIGN_TAKE8, "Assign Take 8 at Playhead", "Assign take 8 to the comp part under the playhead", "Comp"),
    info(ASSIGN_TAKE9, "Assign Take 9 at Playhead", "Assign take 9 to the comp part under the playhead", "Comp"),
];

/// Every command in the order the app lists them (C++ `getAllCommands`): the Shortcuts table and
/// the command pickers show them in this order.
#[rustfmt::skip]
pub static ALL: &[CommandId] = &[
    NEW_PROJECT, OPEN_PROJECT, SAVE_PROJECT, SAVE_PROJECT_AS_FOLDER,
    SAVE_PROJECT_AS_ARCHIVE, IMPORT_AUDIO, IMPORT_REAPER_PROJECT, IMPORT_LOGIC_PROJECT, EXPORT_AUDIO,
    AUDIO_SETTINGS, SAVE_MIDI_CLIPS, SAVE_TRACK_AS_MIDI, EXPORT_MIDI_FILE,
    FILL_CLIP_WITH_CLICK, EXPLODE_CLIP_TO_TRACKS, CREATE_INSTRUMENT_OUTPUT_TRACKS, UNDO,
    REDO, SPLIT_CLIPS, DELETE_CLIPS, DUPLICATE_CLIPS,
    CUT_CLIPS, COPY_CLIPS, PASTE_CLIPS, GLUE_CLIPS,
    CYCLE_RIPPLE_MODE, ADD_TRACK, ADD_VCA_TRACK, ADD_CLICK_TRACK,
    COALESCE_VCA, FLATTEN_COMPS, TRANSPORT_PLAY_STOP, TRANSPORT_RECORD,
    RETURN_TO_START, PREVIOUS_BAR, NEXT_BAR, PREVIOUS_MARKER,
    NEXT_MARKER, SHOW_MIXER, SHOW_FX_PANEL, SHOW_INSPECTOR,
    SHOW_BROWSER, BROWSE_PRESETS, SHOW_PIANO_ROLL, SHOW_EVENT_LIST,
    SHOW_MIDI_KEYBOARD, ADD_MIDI_CLIP, SHOW_TEMPO_MAP, SHOW_SEND_MATRIX,
    SHOW_MARKERS, AUTOSCROLL, TOGGLE_SNAP, SHOW_AUTOMATION,
    AUTOMATION_LANES_TALLER, AUTOMATION_LANES_SHORTER, MONO_WAVEFORM, GRID_OVER_CLIPS,
    TOGGLE_MASTER_LANE, WAVEFORM_PLAIN, WAVEFORM_COLOURED, WAVEFORM_SPECTROGRAM,
    WAVEFORM_COLOURS, ZOOM_IN_HORIZONTAL, ZOOM_OUT_HORIZONTAL, ZOOM_IN_VERTICAL,
    ZOOM_OUT_VERTICAL, ZOOM_RESET, SETTINGS, PROJECT_SETTINGS,
    SCAN_PLUGINS, BROWSE_JSFX, PLUGIN_FORMATS, ABOUT,
    REVERSE_CLIPS, MUTE_CLIPS, LOOP_CLIPS, NORMALIZE_CLIPS,
    RESET_CLIP_GAIN, REMOVE_FADES, RENAME_CLIP, CONVERT_TO_COMP,
    QUANTIZE_STARTS, DETECT_TEMPO, DETECT_BARS, DETECT_BEAT_GRID,
    ALIGN_BARS, ADD_WARP_MARKER, DELETE_WARP_MARKER, CLEAR_WARP_MARKERS,
    TOGGLE_FOLLOW_TEMPO, STRETCH_CLIP_TO_LENGTH, STRETCH_CLIP_TO_TEMPO, TRANSPOSE_CLIP,
    TOGGLE_CLIP_FORMANTS, RESET_CLIP_TIME_AND_PITCH, RENAME_COMP, DUPLICATE_COMP,
    DELETE_COMP, UNPACK_TAKES, RENAME_TRACK, DUPLICATE_TRACK,
    SAVE_TRACK_AS_TEMPLATE, DELETE_TRACK, MOVE_TRACK_UP, MOVE_TRACK_DOWN,
    TOGGLE_TOOLBAR, TRANSPORT_STOP, TOGGLE_LOOP, TOGGLE_METRONOME,
    TOGGLE_PUNCH, SET_PUNCH_IN, SET_PUNCH_OUT, CYCLE_COUNT_IN,
    GO_TO_END, FREEZE_SELECTED_TRACK, PANIC, TOGGLE_FX_TAILS_AFTER_STOP,
    MUTE_SELECTED_TRACK, SOLO_SELECTED_TRACK, SOLO_EXCLUSIVE_TRACK, SOLO_SAFE_TRACK,
    ALWAYS_LIVE_TRACK,
    ARM_SELECTED_TRACK, MONITOR_SELECTED_TRACK, TOGGLE_TRACK_MASTER_SEND, CYCLE_FOLDER_FOLD,
    RESET_TRACK_HEIGHT, TOGGLE_MONO_MONITOR, TOGGLE_DIM_MONITOR, SNAP_TARGET_GRID,
    SNAP_TARGET_EVENTS, SNAP_TARGET_MARKERS, SNAP_TARGET_PLAYHEAD, TOGGLE_MAGNETIC_SNAP,
    CYCLE_SNAP_RESOLUTION, ADD_MARKER_AT_PLAYHEAD, DELETE_MARKERS, SELECT_ALL_CLIPS,
    DESELECT_ALL, ADD_MARKER_AT_MOUSE, ADD_REGION_MOUSE_TO_PLAYHEAD, ADD_TEMPO_POINT_AT_MOUSE,
    ADD_METER_POINT_AT_MOUSE, ADD_WARP_MARKER_AT_MOUSE, DELETE_WARP_MARKER_AT_MOUSE, SET_CLIP_TEMPO,
    SHOW_GENERATED_WARP, DELETE_TEMPO_POINTS, COPY_FX_BLOCK, PASTE_FX_BLOCK,
    NUDGE_SPLICE_LEFT, NUDGE_SPLICE_RIGHT, ASSIGN_TAKE1, ASSIGN_TAKE2,
    ASSIGN_TAKE3, ASSIGN_TAKE4, ASSIGN_TAKE5, ASSIGN_TAKE6,
    ASSIGN_TAKE7, ASSIGN_TAKE8, ASSIGN_TAKE9, SCROLL_TO_PLAYHEAD,
    EDIT_MACROS, RECORD_MACRO, SHOW_PERFORMANCE,
];
