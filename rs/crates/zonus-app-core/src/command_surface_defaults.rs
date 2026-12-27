//! What a fresh installation gets (the C++ `app/CommandSurfaceDefaults`): the transport and main
//! toolbars, the menu bar, and empty context-menu sections. Saved only when customised -- a saved
//! copy of the defaults would freeze a layout that a later build adds to.

use crate::command_surfaces::CommandItem as I;
use crate::command_surfaces::*;
use crate::commands::*;

/// The toolbar that replaces the old fixed transport strip.
pub const TRANSPORT_TOOLBAR_ID: &str = "transport";
/// Every toolbar is this tall: one kind of toolbar, one number.
pub const TOOLBAR_HEIGHT: i32 = 28;

fn c(id: CommandId) -> I {
    I::Command(id.0 as i32)
}
fn w(id: &str) -> I {
    I::Widget(id.into())
}
fn ph(key: &str) -> I {
    I::Placeholder(key.into())
}
fn menu(title: &str, items: Vec<I>) -> I {
    I::Submenu {
        title: title.into(),
        items,
    }
}

/// The transport as an ordinary toolbar: every button a command, every readout a widget. Snap and
/// autoscroll are not here: they are view toggles, on Main.
#[rustfmt::skip]
pub fn default_transport_toolbar() -> ToolbarSpec {
    ToolbarSpec {
        id: TRANSPORT_TOOLBAR_ID.into(),
        name: "Transport".into(),
        visible: true,
        height: TOOLBAR_HEIGHT,
        display_mode: DisplayMode::Icon,
        items: vec![
            c(RETURN_TO_START), c(PREVIOUS_BAR), c(TRANSPORT_PLAY_STOP), c(TRANSPORT_STOP),
            c(TRANSPORT_RECORD), c(NEXT_BAR), I::Separator,
            c(TOGGLE_PUNCH), c(SET_PUNCH_IN), c(SET_PUNCH_OUT), c(TOGGLE_LOOP), I::Separator,
            c(TOGGLE_METRONOME), c(CYCLE_COUNT_IN), w("transport.beat"), I::Separator,
            w("transport.position"), I::Spacer, w("transport.tempo"),
            w("transport.meterIn"), w("transport.meterOut"), w("transport.latency"), w("transport.cpu"),
        ],
        known_defaults: Vec::new(),
    }
}

/// Editing and view verbs; no transport -- but Panic, alone at the far right, because a button you
/// reach for when something is screaming has to be visible.
#[rustfmt::skip]
pub fn default_toolbar() -> ToolbarSpec {
    ToolbarSpec {
        id: MAIN_TOOLBAR_ID.into(),
        name: "Main".into(),
        visible: true,
        height: TOOLBAR_HEIGHT,
        display_mode: DisplayMode::IconAndText,
        items: vec![
            c(UNDO), c(REDO), I::Separator,
            c(CUT_CLIPS), c(COPY_CLIPS), c(PASTE_CLIPS), c(DUPLICATE_CLIPS), I::Separator,
            c(SPLIT_CLIPS), c(GLUE_CLIPS), c(DELETE_CLIPS), I::Separator,
            c(ADD_TRACK), I::Separator,
            c(TOGGLE_SNAP), c(AUTOSCROLL), c(SHOW_MIXER), I::Spacer,
            c(ZOOM_OUT_HORIZONTAL), c(ZOOM_IN_HORIZONTAL), c(ZOOM_RESET), I::Separator,
            c(AUTOMATION_LANES_SHORTER), c(AUTOMATION_LANES_TALLER), I::Separator,
            c(PANIC),
        ],
        known_defaults: Vec::new(),
    }
}

/// What a toolbar resets TO; None for one this build ships no default for (resetting the user's own
/// toolbar to nothing would wipe their work).
pub fn default_toolbar_items_for(id: &str) -> Option<Vec<I>> {
    match id {
        MAIN_TOOLBAR_ID => Some(default_toolbar().items),
        TRANSPORT_TOOLBAR_ID => Some(default_transport_toolbar().items),
        _ => None,
    }
}

/// The menu bar; the sections made at render time are placeholders.
#[rustfmt::skip]
pub fn default_menu_bar() -> MenuBarSpec {
    let file = MenuSpec::new("File", vec![
        c(NEW_PROJECT), c(OPEN_PROJECT), ph(PH_RECENT), c(SAVE_PROJECT),
        c(SAVE_PROJECT_AS_FOLDER), c(SAVE_PROJECT_AS_ARCHIVE), I::Separator,
        c(IMPORT_AUDIO), c(IMPORT_REAPER_PROJECT), c(IMPORT_LOGIC_PROJECT), c(EXPORT_AUDIO),
        c(EXPORT_MIDI_FILE), I::Separator,
        c(AUDIO_SETTINGS), c(SETTINGS), c(PROJECT_SETTINGS), I::Separator,
        ph(PH_QUIT),
    ]);
    let edit = MenuSpec::new("Edit", vec![
        c(UNDO), c(REDO), I::Separator,
        c(CUT_CLIPS), c(COPY_CLIPS), c(PASTE_CLIPS), c(DUPLICATE_CLIPS), I::Separator,
        c(SPLIT_CLIPS), c(GLUE_CLIPS), c(DELETE_CLIPS), I::Separator,
        c(CYCLE_RIPPLE_MODE), I::Separator,
        c(QUANTIZE_STARTS), c(CONVERT_TO_COMP),
        menu("Clip", vec![
            c(REVERSE_CLIPS), c(MUTE_CLIPS), c(LOOP_CLIPS), c(NORMALIZE_CLIPS), c(RESET_CLIP_GAIN),
            c(REMOVE_FADES), c(RENAME_CLIP), c(FILL_CLIP_WITH_CLICK), c(EXPLODE_CLIP_TO_TRACKS),
            c(SAVE_MIDI_CLIPS),
        ]),
        menu("Comp", vec![c(RENAME_COMP), c(DUPLICATE_COMP), c(DELETE_COMP), c(UNPACK_TAKES)]),
        menu("Analyze", vec![c(DETECT_TEMPO), c(DETECT_BARS), c(DETECT_BEAT_GRID), c(ALIGN_BARS)]),
        I::Separator,
        menu("Macros", vec![c(RECORD_MACRO), c(EDIT_MACROS), I::Separator, ph(PH_MACROS)]),
    ]);
    let track = MenuSpec::new("Track", vec![
        c(ADD_TRACK), c(ADD_VCA_TRACK), ph(PH_INSTRUMENT_ON_NEW_TRACK), ph(PH_TRACK_FROM_TEMPLATE),
        c(ADD_CLICK_TRACK), I::Separator,
        c(RENAME_TRACK), c(DUPLICATE_TRACK), c(SAVE_TRACK_AS_TEMPLATE), c(DELETE_TRACK),
        c(MOVE_TRACK_UP), c(MOVE_TRACK_DOWN), I::Separator,
        c(ADD_MIDI_CLIP), c(SAVE_TRACK_AS_MIDI), c(CREATE_INSTRUMENT_OUTPUT_TRACKS), I::Separator,
        c(FREEZE_SELECTED_TRACK), I::Separator,
        c(FLATTEN_COMPS),
    ]);
    // "Plug-in" in the UI: the word "Device" is left to mean the audio hardware.
    let device = MenuSpec::new("Plug-in", vec![
        ph(PH_DEVICE_LIST), I::Separator, ph(PH_PLUGIN_LIST), c(SCAN_PLUGINS), c(BROWSE_JSFX),
    ]);
    // For the verbs a button is the wrong shape for: Panic, and what stopping does to the tails.
    let transport = MenuSpec::new("Transport", vec![
        c(TRANSPORT_PLAY_STOP), c(TRANSPORT_STOP), c(TRANSPORT_RECORD), I::Separator,
        c(RETURN_TO_START), c(GO_TO_END), I::Separator,
        c(TOGGLE_LOOP), c(TOGGLE_METRONOME), c(TOGGLE_PUNCH), c(CYCLE_COUNT_IN), I::Separator,
        c(PANIC), c(TOGGLE_FX_TAILS_AFTER_STOP),
    ]);
    let view = MenuSpec::new("View", vec![
        c(SHOW_MIXER), c(SHOW_FX_PANEL), c(SHOW_INSPECTOR), c(SHOW_BROWSER), c(BROWSE_PRESETS),
        c(SHOW_PIANO_ROLL), c(SHOW_EVENT_LIST), c(SHOW_MIDI_KEYBOARD),
        c(SHOW_MARKERS), c(SHOW_AUTOMATION), c(AUTOMATION_LANES_SHORTER), c(AUTOMATION_LANES_TALLER),
        c(SHOW_TEMPO_MAP), c(SHOW_SEND_MATRIX), c(SHOW_PERFORMANCE), c(AUTOSCROLL), c(SCROLL_TO_PLAYHEAD),
        c(TOGGLE_SNAP), c(MONO_WAVEFORM),
        menu("Waveforms", vec![
            c(WAVEFORM_PLAIN), c(WAVEFORM_COLOURED), c(WAVEFORM_SPECTROGRAM), I::Separator,
            c(WAVEFORM_COLOURS),
        ]),
        c(GRID_OVER_CLIPS), c(TOGGLE_MASTER_LANE), c(SHOW_GENERATED_WARP), c(TOGGLE_TOOLBAR), I::Separator,
        menu("Zoom", vec![
            c(ZOOM_IN_HORIZONTAL), c(ZOOM_OUT_HORIZONTAL), c(ZOOM_IN_VERTICAL), c(ZOOM_OUT_VERTICAL),
            c(ZOOM_RESET),
        ]),
        I::Separator,
        ph(PH_WORKSPACES),
    ]);
    let help = MenuSpec::new("Help", vec![c(PLUGIN_FORMATS), c(ABOUT)]);
    MenuBarSpec {
        menus: vec![file, edit, track, device, transport, view, help],
        known_defaults: Vec::new(),
    }
}

/// Empty: context menus behave as before until the user adds commands.
pub fn default_context_menus() -> ContextMenus {
    ContextMenus::default()
}
