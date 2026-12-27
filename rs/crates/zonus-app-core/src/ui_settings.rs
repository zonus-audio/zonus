//! The per-user UI preferences (the C++ `model::UiSettings`), in `ui.json` beside `settings.json`.
//! Read **as the C++ app writes it**, and written the same way, key for key and in its order, so
//! the two apps share one file while both are in use. A key this version does not know is kept and
//! written back, so neither app loses the other's.
//!
//! The command surfaces, the dock layout and the macros are held as values here and given their
//! types where they are used, as in C++.

use std::path::{Path, PathBuf};

use zonus_box::json::{self, Spacing};
use zonus_box::{Object, Value};
use zonus_model::click_notes::PatternTable;
use zonus_model::metronome_patterns::{patterns_from_value, patterns_to_value};

use crate::metronome_accents::{
    MetronomeAccents, accents_from_legacy, accents_from_value, accents_to_value, default_accents,
};
use crate::mixer_send_layout;

/// The file, in the settings folder.
pub const UI_FILE: &str = "ui.json";
/// How many recent projects are remembered.
pub const MAX_RECENT_PROJECTS: usize = 12;

/// The settings folder: the user's application-data folder plus `Zonus` -- `~/Library/Zonus` on
/// macOS, `~/.config/Zonus` on Linux, `%APPDATA%\Zonus` on Windows.
pub fn settings_dir() -> Option<PathBuf> {
    zonus_agent_protocol::default_settings_dir()
}

/// A named layout preset (View > Workspaces): the whole dock layout.
#[derive(Clone, Debug)]
pub struct NamedWorkspace {
    pub name: String,
    pub dock_layout: Value,
}

impl PartialEq for UiSettings {
    fn eq(&self, other: &Self) -> bool {
        json::to_string(&self.to_value(), Spacing::Compact)
            == json::to_string(&other.to_value(), Spacing::Compact)
    }
}

/// The theme while following the OS's appearance: whether it follows, and the theme worn when the
/// OS is dark and when it is light (ids as `theme` holds them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeFollow {
    pub follows_system: bool,
    pub dark: String,
    pub light: String,
}

impl Default for ThemeFollow {
    fn default() -> Self {
        Self {
            follows_system: false,
            dark: "dark".into(),
            light: "light".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct UiSettings {
    pub theme: String,
    /// Following the OS's appearance (P6 step 8, `theme_settings`): new keys, absent from what
    /// C++ writes, so None until the theme page sets them and a C++ file is written back as read.
    pub theme_follow: Option<ThemeFollow>,
    pub metronome_enabled: bool,
    pub metronome_count_in_bars: i32,
    pub metronome_during_playback: bool,
    pub metronome_during_recording: bool,
    pub metronome_subdivision: i32,
    pub metronome_stride: i32,
    pub metronome_accents: MetronomeAccents,
    pub metronome_patterns: PatternTable,
    pub metronome_midi_channel: i32,
    pub mixer_skin: String,
    pub mixer_show_pan: bool,
    pub mixer_show_inserts: bool,
    pub mixer_show_insert_previews: bool,
    pub mixer_insert_slots: i32,
    pub mixer_show_sends: bool,
    pub mixer_send_slots: i32,
    pub mixer_show_buttons: bool,
    pub mixer_show_readouts: bool,
    pub mixer_show_width: bool,
    pub mixer_show_routing: bool,
    pub show_hidden_arrangement: bool,
    pub show_hidden_mixer: bool,
    pub mixer_master_on_left: bool,
    pub mixer_meter_style: i32,
    pub mixer_meter_scale: i32,
    pub mixer_meter_mode: i32,
    pub mixer_meter_tap: i32,
    pub ui_scale: f64,
    pub autoscroll: bool,
    pub autoscroll_mode: i32,
    pub post_stop_mode: i32,
    pub fx_tails_after_stop: bool,
    pub snap_enabled: bool,
    pub snap_grid: i32,
    pub snap_to_grid: bool,
    pub snap_to_events: bool,
    pub snap_to_markers: bool,
    pub snap_to_playhead: bool,
    pub magnetic_snap: bool,
    pub split_selection: i32,
    pub ripple_mode: i32,
    pub record_comp_mode: i32,
    pub import_destination: i32,
    pub export_bit_depth: i32,
    pub export_tail_seconds: f64,
    pub export_range: i32,
    /// Most recent first, at most `MAX_RECENT_PROJECTS`.
    pub recent_projects: Vec<String>,
    pub browser_last_folder: String,
    pub browser_favorites: Vec<String>,
    /// "name|url" pairs the user added; the built-in ones are code, not stored.
    pub jsfx_repositories: Vec<String>,
    pub stream_read_ahead_ms: i32,
    pub grid_over_clips: bool,
    pub mixer_height: i32,
    pub fx_width: i32,
    pub tempo_lane_height: i32,
    pub marker_lane_height: i32,
    pub marker_lane_visible: bool,
    pub automation_lane_visible: bool,
    pub take_row_height: i32,
    /// The arrangement's header column (`header_width`).
    pub track_header_width: i32,
    pub mixer_collapsed: bool,
    pub fx_collapsed: bool,
    pub mixer_visible: bool,
    pub mixer_floating: bool,
    pub mixer_win: [i32; 4],
    pub fx_floating: bool,
    pub fx_win: [i32; 4],
    pub main_window_state: String,
    pub dock_layout: Value,
    pub toolbars: Value,
    pub known_toolbar_ids: Vec<String>,
    pub menubar: Value,
    pub context_menus: Value,
    pub command_icons: Value,
    pub macros: Value,
    pub tempo_table_visible: bool,
    pub tempo_table_floating: bool,
    pub workspaces: Vec<NamedWorkspace>,
    /// Keys this version does not know, written back as they were.
    pub others: Vec<(String, Value)>,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            theme_follow: None,
            metronome_enabled: false,
            metronome_count_in_bars: 0,
            metronome_during_playback: true,
            metronome_during_recording: true,
            metronome_subdivision: 1,
            metronome_stride: 1,
            metronome_accents: default_accents(),
            metronome_patterns: PatternTable::default(),
            metronome_midi_channel: 10,
            mixer_skin: "modern".into(),
            mixer_show_pan: true,
            mixer_show_inserts: true,
            mixer_show_insert_previews: true,
            mixer_insert_slots: 4,
            mixer_show_sends: true,
            mixer_send_slots: mixer_send_layout::DEFAULT_SLOTS,
            mixer_show_buttons: true,
            mixer_show_readouts: true,
            mixer_show_width: false,
            mixer_show_routing: true,
            show_hidden_arrangement: false,
            show_hidden_mixer: false,
            mixer_master_on_left: false,
            mixer_meter_style: 0,
            mixer_meter_scale: 0,
            mixer_meter_mode: 0,
            mixer_meter_tap: 0,
            ui_scale: 1.0,
            autoscroll: false,
            autoscroll_mode: 0,
            post_stop_mode: 0,
            fx_tails_after_stop: true,
            snap_enabled: true,
            snap_grid: 1,
            snap_to_grid: true,
            snap_to_events: true,
            snap_to_markers: true,
            snap_to_playhead: true,
            magnetic_snap: false,
            split_selection: 1,
            ripple_mode: 0,
            record_comp_mode: 2,
            import_destination: 0,
            export_bit_depth: 24,
            export_tail_seconds: 2.0,
            export_range: 0,
            recent_projects: Vec::new(),
            browser_last_folder: String::new(),
            browser_favorites: Vec::new(),
            jsfx_repositories: Vec::new(),
            stream_read_ahead_ms: 1000,
            grid_over_clips: true,
            mixer_height: 210,
            fx_width: 240,
            tempo_lane_height: 38,
            marker_lane_height: 30,
            marker_lane_visible: true,
            automation_lane_visible: true,
            take_row_height: 54,
            track_header_width: crate::header_width::DEFAULT,
            mixer_collapsed: false,
            fx_collapsed: false,
            mixer_visible: true,
            mixer_floating: false,
            mixer_win: [0; 4],
            fx_floating: false,
            fx_win: [0; 4],
            main_window_state: String::new(),
            dock_layout: Value::Void,
            toolbars: Value::Void,
            known_toolbar_ids: Vec::new(),
            menubar: Value::Void,
            context_menus: Value::Void,
            command_icons: Value::Void,
            macros: Value::Void,
            tempo_table_visible: false,
            tempo_table_floating: true,
            workspaces: Vec::new(),
            others: Vec::new(),
        }
    }
}

fn strings(v: &[String]) -> Value {
    v.iter()
        .map(|s| Value::from(s.as_str()))
        .collect::<Vec<_>>()
        .into()
}

fn read_strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(Value::to_text).collect())
        .unwrap_or_default()
}

/// Every key `to_value` writes, and the old ones `from_value` reads: what is not here is kept.
const KNOWN: &[&str] = &[
    "theme",
    "themeFollowsSystem",
    "themeDark",
    "themeLight",
    "metronomeEnabled",
    "metronomeCountInBars",
    "metronomeDuringPlayback",
    "metronomeDuringRecording",
    "metronomeSubdivision",
    "metronomeStride",
    "metronomeAccents",
    "metronomePatterns",
    "metronomeMidiChannel",
    "mixerSkin",
    "mixerShowPan",
    "mixerShowInserts",
    "mixerShowInsertPreviews",
    "mixerInsertSlots",
    "mixerShowSends",
    "mixerSendSlots",
    "mixerShowButtons",
    "mixerShowReadouts",
    "mixerShowWidth",
    "mixerShowRouting",
    "showHiddenArrangement",
    "showHiddenMixer",
    "mixerMasterOnLeft",
    "mixerMeterStyle",
    "mixerMeterScale",
    "mixerMeterMode",
    "mixerMeterTap",
    "uiScale",
    "autoscroll",
    "autoscrollMode",
    "postStopMode",
    "fxTailsAfterStop",
    "snapEnabled",
    "snapGrid",
    "snapToGrid",
    "snapToEvents",
    "snapToMarkers",
    "snapToPlayhead",
    "magneticSnap",
    "splitSelection",
    "rippleMode",
    "recordCompMode",
    "importDestination",
    "exportBitDepth",
    "exportTailSeconds",
    "exportRange",
    "recentProjects",
    "browserLastFolder",
    "browserFavorites",
    "jsfxRepositories",
    "streamReadAheadMs",
    "gridOverClips",
    "mixerHeight",
    "fxWidth",
    "tempoLaneHeight",
    "markerLaneHeight",
    "markerLaneVisible",
    "automationLaneVisible",
    "takeRowHeight",
    "trackHeaderWidth",
    "mixerCollapsed",
    "fxCollapsed",
    "mixerVisible",
    "mixerFloating",
    "mixerWinX",
    "mixerWinY",
    "mixerWinW",
    "mixerWinH",
    "fxFloating",
    "fxWinX",
    "fxWinY",
    "fxWinW",
    "fxWinH",
    "mainWindowState",
    "dockLayout",
    "toolbars",
    "knownToolbarIds",
    "menubar",
    "contextMenus",
    "commandIcons",
    "macros",
    "tempoTableVisible",
    "tempoTableFloating",
    "workspaces",
    // read, migrated, never written again:
    "toolbar",
    "metronomeDownbeatLevel",
    "metronomeBeatLevel",
    "metronomeDownbeatHz",
    "metronomeBeatHz",
    "metronomeToneMs",
    "metronomeMidiDownbeatNote",
    "metronomeMidiBeatNote",
    "metronomeMidiDownbeatVel",
    "metronomeMidiBeatVel",
];

impl UiSettings {
    /// As C++ writes it, key for key and in its order, then the keys it did not know.
    pub fn to_value(&self) -> Value {
        let s = self;
        let mut o = Object::new().with("theme", s.theme.as_str());
        if let Some(f) = &s.theme_follow {
            o = o
                .with("themeFollowsSystem", f.follows_system)
                .with("themeDark", f.dark.as_str())
                .with("themeLight", f.light.as_str());
        }
        let mut o = o
            .with("metronomeEnabled", s.metronome_enabled)
            .with("metronomeCountInBars", s.metronome_count_in_bars)
            .with("metronomeDuringPlayback", s.metronome_during_playback)
            .with("metronomeDuringRecording", s.metronome_during_recording)
            .with("metronomeSubdivision", s.metronome_subdivision)
            .with("metronomeStride", s.metronome_stride)
            .with("metronomeAccents", accents_to_value(&s.metronome_accents))
            .with(
                "metronomePatterns",
                patterns_to_value(&s.metronome_patterns),
            )
            .with("metronomeMidiChannel", s.metronome_midi_channel)
            .with("mixerSkin", s.mixer_skin.as_str())
            .with("mixerShowPan", s.mixer_show_pan)
            .with("mixerShowInserts", s.mixer_show_inserts)
            .with("mixerShowInsertPreviews", s.mixer_show_insert_previews)
            .with("mixerInsertSlots", s.mixer_insert_slots)
            .with("mixerShowSends", s.mixer_show_sends)
            .with("mixerSendSlots", s.mixer_send_slots)
            .with("mixerShowButtons", s.mixer_show_buttons)
            .with("mixerShowReadouts", s.mixer_show_readouts)
            .with("mixerShowWidth", s.mixer_show_width)
            .with("mixerShowRouting", s.mixer_show_routing)
            .with("showHiddenArrangement", s.show_hidden_arrangement)
            .with("showHiddenMixer", s.show_hidden_mixer)
            .with("mixerMasterOnLeft", s.mixer_master_on_left)
            .with("mixerMeterStyle", s.mixer_meter_style)
            .with("mixerMeterScale", s.mixer_meter_scale)
            .with("mixerMeterMode", s.mixer_meter_mode)
            .with("mixerMeterTap", s.mixer_meter_tap)
            .with("uiScale", s.ui_scale)
            .with("autoscroll", s.autoscroll)
            .with("autoscrollMode", s.autoscroll_mode)
            .with("postStopMode", s.post_stop_mode)
            .with("fxTailsAfterStop", s.fx_tails_after_stop)
            .with("snapEnabled", s.snap_enabled)
            .with("snapGrid", s.snap_grid)
            .with("snapToGrid", s.snap_to_grid)
            .with("snapToEvents", s.snap_to_events)
            .with("snapToMarkers", s.snap_to_markers)
            .with("snapToPlayhead", s.snap_to_playhead)
            .with("magneticSnap", s.magnetic_snap)
            .with("splitSelection", s.split_selection)
            .with("rippleMode", s.ripple_mode)
            .with("recordCompMode", s.record_comp_mode)
            .with("importDestination", s.import_destination)
            .with("exportBitDepth", s.export_bit_depth)
            .with("exportTailSeconds", s.export_tail_seconds)
            .with("exportRange", s.export_range)
            .with("recentProjects", strings(&s.recent_projects))
            .with("browserLastFolder", s.browser_last_folder.as_str())
            .with("browserFavorites", strings(&s.browser_favorites))
            .with("jsfxRepositories", strings(&s.jsfx_repositories))
            .with("streamReadAheadMs", s.stream_read_ahead_ms)
            .with("gridOverClips", s.grid_over_clips)
            .with("mixerHeight", s.mixer_height)
            .with("fxWidth", s.fx_width)
            .with("tempoLaneHeight", s.tempo_lane_height)
            .with("markerLaneHeight", s.marker_lane_height)
            .with("markerLaneVisible", s.marker_lane_visible)
            .with("automationLaneVisible", s.automation_lane_visible)
            .with("takeRowHeight", s.take_row_height)
            .with("mixerCollapsed", s.mixer_collapsed)
            .with("fxCollapsed", s.fx_collapsed)
            .with("mixerVisible", s.mixer_visible)
            .with("mixerFloating", s.mixer_floating)
            .with("mixerWinX", s.mixer_win[0])
            .with("mixerWinY", s.mixer_win[1])
            .with("mixerWinW", s.mixer_win[2])
            .with("mixerWinH", s.mixer_win[3])
            .with("fxFloating", s.fx_floating)
            .with("fxWinX", s.fx_win[0])
            .with("fxWinY", s.fx_win[1])
            .with("fxWinW", s.fx_win[2])
            .with("fxWinH", s.fx_win[3])
            .with("mainWindowState", s.main_window_state.as_str())
            .with("dockLayout", s.dock_layout.clone())
            .with("toolbars", s.toolbars.clone())
            .with("knownToolbarIds", strings(&s.known_toolbar_ids))
            .with("menubar", s.menubar.clone())
            .with("contextMenus", s.context_menus.clone())
            .with("commandIcons", s.command_icons.clone())
            .with("macros", s.macros.clone())
            .with("tempoTableVisible", s.tempo_table_visible)
            .with("tempoTableFloating", s.tempo_table_floating);
        let ws: Vec<Value> = s
            .workspaces
            .iter()
            .map(|w| {
                Object::new()
                    .with("dockLayout", w.dock_layout.clone())
                    .with("name", w.name.as_str())
                    .into()
            })
            .collect();
        o = o.with("workspaces", ws);
        // Not a key of the C++ app's: written only once the person has changed it.
        if s.track_header_width != crate::header_width::DEFAULT {
            o = o.with("trackHeaderWidth", s.track_header_width);
        }
        for (k, v) in &s.others {
            o = o.with(k.as_str(), v.clone());
        }
        o.into()
    }

    /// Read what C++ wrote: a key that is absent keeps its default, the numbers a hand could break
    /// are clamped on the way in. False when it is not an object.
    pub fn from_value(&mut self, v: &Value) -> bool {
        let Some(obj) = v.as_object() else {
            return false;
        };
        let has = |k: &str| v.has_property(k);
        let b = |k: &str, d: &mut bool| {
            if has(k) {
                *d = v.get(k).to_bool();
            }
        };
        let i = |k: &str, d: &mut i32| {
            if has(k) {
                *d = v.get(k).to_int();
            }
        };
        let st = |k: &str, d: &mut String| {
            if has(k) {
                *d = v.get(k).to_text();
            }
        };
        let clamp = |k: &str, d: &mut i32, lo: i32, hi: i32| {
            if has(k) {
                *d = v.get(k).to_int().clamp(lo, hi);
            }
        };
        st("theme", &mut self.theme);
        if ["themeFollowsSystem", "themeDark", "themeLight"]
            .iter()
            .any(|k| has(k))
        {
            let mut f = ThemeFollow::default();
            b("themeFollowsSystem", &mut f.follows_system);
            st("themeDark", &mut f.dark);
            st("themeLight", &mut f.light);
            self.theme_follow = Some(f);
        }
        // Clamped as the mixer values below are: a hand-edited file must not hand the audio
        // thread a 0 Hz click.
        b("metronomeEnabled", &mut self.metronome_enabled);
        clamp(
            "metronomeCountInBars",
            &mut self.metronome_count_in_bars,
            0,
            4,
        );
        b(
            "metronomeDuringPlayback",
            &mut self.metronome_during_playback,
        );
        b(
            "metronomeDuringRecording",
            &mut self.metronome_during_recording,
        );
        clamp(
            "metronomeSubdivision",
            &mut self.metronome_subdivision,
            1,
            8,
        );
        clamp("metronomeStride", &mut self.metronome_stride, 1, 8);
        self.metronome_accents = if has("metronomeAccents") {
            accents_from_value(v.get("metronomeAccents"))
        } else {
            accents_from_legacy(v)
        };
        if has("metronomePatterns") {
            self.metronome_patterns = patterns_from_value(v.get("metronomePatterns"));
        }
        clamp(
            "metronomeMidiChannel",
            &mut self.metronome_midi_channel,
            1,
            16,
        );
        st("mixerSkin", &mut self.mixer_skin);
        b("mixerShowPan", &mut self.mixer_show_pan);
        b("mixerShowButtons", &mut self.mixer_show_buttons);
        b("mixerShowReadouts", &mut self.mixer_show_readouts);
        b("mixerShowWidth", &mut self.mixer_show_width);
        b("mixerShowRouting", &mut self.mixer_show_routing);
        b("mixerShowInserts", &mut self.mixer_show_inserts);
        b(
            "mixerShowInsertPreviews",
            &mut self.mixer_show_insert_previews,
        );
        clamp("mixerInsertSlots", &mut self.mixer_insert_slots, 1, 12);
        b("mixerShowSends", &mut self.mixer_show_sends);
        clamp(
            "mixerSendSlots",
            &mut self.mixer_send_slots,
            1,
            mixer_send_layout::MAX_SLOTS,
        );
        b("showHiddenArrangement", &mut self.show_hidden_arrangement);
        b("showHiddenMixer", &mut self.show_hidden_mixer);
        b("mixerMasterOnLeft", &mut self.mixer_master_on_left);
        i("mixerMeterStyle", &mut self.mixer_meter_style);
        i("mixerMeterScale", &mut self.mixer_meter_scale);
        i("mixerMeterMode", &mut self.mixer_meter_mode);
        i("mixerMeterTap", &mut self.mixer_meter_tap);
        if has("uiScale") {
            self.ui_scale = v.get("uiScale").to_double();
        }
        b("autoscroll", &mut self.autoscroll);
        i("autoscrollMode", &mut self.autoscroll_mode);
        i("postStopMode", &mut self.post_stop_mode);
        b("fxTailsAfterStop", &mut self.fx_tails_after_stop);
        b("snapEnabled", &mut self.snap_enabled);
        i("snapGrid", &mut self.snap_grid);
        b("snapToGrid", &mut self.snap_to_grid);
        b("snapToEvents", &mut self.snap_to_events);
        b("snapToMarkers", &mut self.snap_to_markers);
        b("snapToPlayhead", &mut self.snap_to_playhead);
        b("magneticSnap", &mut self.magnetic_snap);
        i("splitSelection", &mut self.split_selection);
        i("rippleMode", &mut self.ripple_mode);
        i("recordCompMode", &mut self.record_comp_mode);
        i("importDestination", &mut self.import_destination);
        i("exportBitDepth", &mut self.export_bit_depth);
        if has("exportTailSeconds") {
            self.export_tail_seconds = v.get("exportTailSeconds").to_double();
        }
        i("exportRange", &mut self.export_range);
        self.recent_projects = read_strings(v.get("recentProjects"))
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect();
        st("browserLastFolder", &mut self.browser_last_folder);
        if has("browserFavorites") {
            self.browser_favorites = read_strings(v.get("browserFavorites"));
        }
        self.jsfx_repositories = read_strings(v.get("jsfxRepositories"));
        clamp(
            "streamReadAheadMs",
            &mut self.stream_read_ahead_ms,
            100,
            8000,
        );
        b("gridOverClips", &mut self.grid_over_clips);
        i("mixerHeight", &mut self.mixer_height);
        i("fxWidth", &mut self.fx_width);
        i("tempoLaneHeight", &mut self.tempo_lane_height);
        i("markerLaneHeight", &mut self.marker_lane_height);
        b("markerLaneVisible", &mut self.marker_lane_visible);
        b("automationLaneVisible", &mut self.automation_lane_visible);
        i("takeRowHeight", &mut self.take_row_height);
        clamp(
            "trackHeaderWidth",
            &mut self.track_header_width,
            crate::header_width::MIN,
            crate::header_width::MAX,
        );
        b("mixerCollapsed", &mut self.mixer_collapsed);
        b("fxCollapsed", &mut self.fx_collapsed);
        b("mixerVisible", &mut self.mixer_visible);
        b("mixerFloating", &mut self.mixer_floating);
        for (k, n) in ["mixerWinX", "mixerWinY", "mixerWinW", "mixerWinH"]
            .iter()
            .zip(0..)
        {
            i(k, &mut self.mixer_win[n]);
        }
        b("fxFloating", &mut self.fx_floating);
        for (k, n) in ["fxWinX", "fxWinY", "fxWinW", "fxWinH"].iter().zip(0..) {
            i(k, &mut self.fx_win[n]);
        }
        st("mainWindowState", &mut self.main_window_state);
        if has("dockLayout") {
            self.dock_layout = v.get("dockLayout").clone();
        }
        self.known_toolbar_ids = read_strings(v.get("knownToolbarIds"));
        if has("toolbars") {
            self.toolbars = v.get("toolbars").clone();
        } else if has("toolbar") {
            // Before 2026-08-27 there was one toolbar: kept as the one-element list, or everybody's
            // customised toolbar would vanish the first time a build could hold more than one.
            self.toolbars = vec![v.get("toolbar").clone()].into();
        }
        for (k, d) in [
            ("menubar", &mut self.menubar),
            ("contextMenus", &mut self.context_menus),
            ("commandIcons", &mut self.command_icons),
            ("macros", &mut self.macros),
        ] {
            if has(k) {
                *d = v.get(k).clone();
            }
        }
        b("tempoTableVisible", &mut self.tempo_table_visible);
        b("tempoTableFloating", &mut self.tempo_table_floating);
        self.workspaces = v
            .get("workspaces")
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|w| {
                        let name = w.get("name").to_text();
                        (!name.is_empty()).then(|| NamedWorkspace {
                            name,
                            dock_layout: if w.is_object() {
                                w.get("dockLayout").clone()
                            } else {
                                Value::Void
                            },
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.others = obj
            .iter()
            .filter(|(k, _)| !KNOWN.contains(k))
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        true
    }

    /// Put `path` first in the recent projects, once, keeping at most the maximum.
    pub fn note_recent_project(&mut self, path: &str) {
        self.recent_projects.retain(|p| p != path);
        self.recent_projects.insert(0, path.to_string());
        self.recent_projects.truncate(MAX_RECENT_PROJECTS);
    }

    /// From `dir/ui.json`; the defaults (and false) when there is none.
    pub fn load(dir: &Path) -> (Self, bool) {
        let mut s = Self::default();
        let ok = std::fs::read_to_string(dir.join(UI_FILE))
            .ok()
            .and_then(|t| json::parse(&t).ok())
            .is_some_and(|v| s.from_value(&v));
        (s, ok)
    }

    /// `change` applied to `dir/ui.json` as it is there NOW, and written: a key another program
    /// (the C++ app) wrote meanwhile is kept. A file that is there but cannot be read is left
    /// alone, because writing the defaults over it would lose every setting in it.
    pub fn update_file(dir: &Path, change: impl FnOnce(&mut Self)) -> std::io::Result<()> {
        let (mut on_disk, read) = Self::load(dir);
        if !read && dir.join(UI_FILE).exists() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{} cannot be read", dir.join(UI_FILE).display()),
            ));
        }
        change(&mut on_disk);
        on_disk.save(dir)
    }

    /// To `dir/ui.json`, the folder made if needed.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(
            dir.join(UI_FILE),
            json::to_string(&self.to_value(), Spacing::Pretty),
        )
    }
}
