//! The settings files as the C++ app writes them (`ui.json`, `settings.json`), and the device table
//! (`Tests_AudioSettingsBusses`, `Tests_AudioDevices`'s table folds, the `UiSettings` part of
//! `Tests_BoxGraph`, the click accents of `Tests_MetronomeAccents`).

use zonus_app_core::audio_device_table::*;
use zonus_app_core::audio_settings::{AudioBus, AudioSettings};
use zonus_app_core::metronome_accents::{accent_in, default_accents};
use zonus_app_core::ui_settings::UiSettings;
use zonus_box::json::{self, Spacing};
use zonus_model::click_notes::Accent;

/// The folder whose two files C++ wrote: `ZONUS_SETTINGS_DIR=<a copy of a C++ settings folder>`, else
/// the oracle corpus's `2026-12-07-cpp-settings/` (written by the C++ oracle hook
/// `ZONUS_ORACLE_SETTINGS` before the C++ app was removed; its README says how). Never the person's
/// own folder.
fn cpp_settings_dir() -> Option<std::path::PathBuf> {
    if let Some(dir) = std::env::var_os("ZONUS_SETTINGS_DIR") {
        return Some(dir.into());
    }
    let root = match std::env::var_os("ZONUS_ORACLE_ROOT") {
        Some(root) => std::path::PathBuf::from(root),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .map(|d| d.join("zonus-oracle-corpus-4"))
            .find(|d| d.is_dir())?,
    };
    Some(root.join("2026-12-07-cpp-settings")).filter(|d| d.is_dir())
}

/// Doubles as an earlier release wrote them, rounded to 15 decimals: a level is kept in 32 bits here
/// and written with all the digits it has.
fn to_15_decimals(v: &zonus_box::Value) -> zonus_box::Value {
    use zonus_box::{Object, Value};
    match v {
        Value::Double(d) => format!("{d:.15}").parse::<f64>().unwrap().into(),
        Value::Array(a) => a.iter().map(to_15_decimals).collect(),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| (k, to_15_decimals(v)))
            .collect::<Object>()
            .into(),
        _ => v.clone(),
    }
}

/// Both files are read and written back with every key, value, type and place they had; only the
/// layout of the text is the format's own. What is written reads back to exactly the same.
#[test]
fn files_of_earlier_releases_are_written_back_unchanged() {
    let Some(dir) = cpp_settings_dir() else {
        println!("SKIPPED: no ZONUS_SETTINGS_DIR and no corpus 2026-12-07-cpp-settings/");
        return;
    };
    println!("the C++ settings: {}", dir.display());
    let rewritten =
        |v: &zonus_box::Value| json::parse(&json::to_string(v, Spacing::Pretty)).unwrap();
    let ui_text = std::fs::read_to_string(dir.join("ui.json")).unwrap();
    let mut ui = UiSettings::default();
    assert!(ui.from_value(&json::parse(&ui_text).unwrap()));
    assert!(
        ui.others.is_empty(),
        "every key of the C++ file is known: {:?}",
        ui.others
    );
    assert_eq!(
        to_15_decimals(&rewritten(&ui.to_value())),
        to_15_decimals(&json::parse(&ui_text).unwrap()),
        "ui.json"
    );
    let mut again = UiSettings::default();
    assert!(again.from_value(&rewritten(&ui.to_value())));
    assert_eq!(again.to_value(), ui.to_value());
    if ui.dock_layout.is_object() {
        let dock = zonus_app_core::dock_layout::DockLayout::from_value(&ui.dock_layout);
        assert_eq!(
            json::to_string(&dock.to_value(), Spacing::Compact),
            json::to_string(&ui.dock_layout, Spacing::Compact),
            "the saved dock layout, typed and back"
        );
    }
    let same = |a: &zonus_box::Value, b: &zonus_box::Value, what: &str| {
        assert_eq!(
            json::to_string(a, Spacing::Compact),
            json::to_string(b, Spacing::Compact),
            "{what}, typed and back"
        );
    };
    if ui.toolbars.is_array() {
        let bars = zonus_app_core::command_surface_merge::toolbars_from_value(&ui.toolbars);
        same(
            &zonus_app_core::command_surface_merge::toolbars_to_value(&bars),
            &ui.toolbars,
            "the toolbars",
        );
    }
    if let Some(mb) = zonus_app_core::command_surfaces::MenuBarSpec::from_value(&ui.menubar) {
        same(&mb.to_value(), &ui.menubar, "the menu bar");
    }
    if ui.macros.is_object() {
        same(
            &zonus_app_core::macros::MacroSet::from_value(&ui.macros).to_value(),
            &ui.macros,
            "the macros",
        );
    }

    let st_text = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    let mut st = AudioSettings::default();
    assert!(st.from_value(&json::parse(&st_text).unwrap()));
    assert_eq!(
        to_15_decimals(&rewritten(&st.to_value())),
        to_15_decimals(&json::parse(&st_text).unwrap()),
        "settings.json"
    );
}

#[test]
fn ui_settings_read_what_is_there_clamp_what_a_hand_could_break_and_keep_the_rest() {
    let mut ui = UiSettings::default();
    let v = json::parse(
        r#"{"theme": "light", "mixerInsertSlots": 400, "metronomeCountInBars": -3,
            "streamReadAheadMs": 5, "toolbar": {"id": "main"}, "recentProjects": ["/a", "", "/b"],
            "workspaces": [{"name": "Mix", "dockLayout": {"x": 1}}, {"dockLayout": {}}],
            "aFutureKey": [1, 2], "metronomeBeatHz": 880.0, "metronomeToneMs": 12}"#,
    )
    .unwrap();
    assert!(ui.from_value(&v));
    assert_eq!(
        (
            ui.theme.as_str(),
            ui.mixer_insert_slots,
            ui.metronome_count_in_bars
        ),
        ("light", 12, 0)
    );
    assert_eq!(ui.stream_read_ahead_ms, 100, "clamped on the way in");
    assert_eq!(ui.mixer_skin, "modern", "absent: the default");
    assert_eq!(
        ui.toolbars.as_array().map(|a| a.len()),
        Some(1),
        "the old single toolbar becomes the list"
    );
    assert_eq!(ui.recent_projects, vec!["/a", "/b"]);
    assert_eq!(
        ui.workspaces.len(),
        1,
        "a workspace without a name is dropped"
    );
    assert_eq!(
        ui.others.len(),
        1,
        "a key this version does not know is kept"
    );
    let out = ui.to_value();
    assert!(
        out.has_property("aFutureKey") && !out.has_property("toolbar"),
        "written back; the old key migrated"
    );
    let beat = accent_in(&ui.metronome_accents, Accent::Beat);
    let sub = accent_in(&ui.metronome_accents, Accent::Subdivision);
    assert_eq!(
        (beat.sound.hz, beat.sound.length_ms, sub.sound.hz),
        (880.0, 12, 880.0),
        "the flat keys of an old file"
    );

    let mut back = UiSettings::default();
    assert!(back.from_value(&out));
    assert_eq!(back, ui, "a round trip changes nothing");
    assert!(!UiSettings::default().from_value(&json::parse("[1]").unwrap()));

    ui.note_recent_project("/b");
    for i in 0..20 {
        ui.note_recent_project(&format!("/p{i}"));
    }
    assert_eq!(ui.recent_projects.len(), 12);
    assert_eq!(ui.recent_projects[0], "/p19", "most recent first");
}

#[test]
fn the_click_accents_default_to_the_engine_and_clamp() {
    let a = default_accents();
    assert_eq!(accent_in(&a, Accent::Downbeat).sound.hz, 1600.0);
    assert_eq!(accent_in(&a, Accent::Downbeat).midi_note, 76);
    let v =
        json::parse(r#"{"downbeat": {"hz": 1.0, "midiNote": 300, "sample": "tick.wav"}}"#).unwrap();
    let a = zonus_app_core::metronome_accents::accents_from_value(&v);
    let d = accent_in(&a, Accent::Downbeat);
    assert_eq!(
        (d.sound.hz, d.midi_note, d.sample_file.as_str()),
        (20.0, 127, "tick.wav")
    );
    assert_eq!(
        accent_in(&a, Accent::Beat),
        accent_in(&default_accents(), Accent::Beat),
        "unnamed: default"
    );
}

#[test]
fn busses_keep_their_width_and_read_the_old_pair() {
    let mut s = AudioSettings::default();
    let v = json::parse(
        r#"{"io": {"inputBusses": [{"name": "Old", "channelA": 2, "channelB": 3, "stereo": true},
                                   {"name": "Mics", "channels": [0, 1, 2, 3, 4, 5, 6, 7], "device": "Box"},
                                   {"channels": [1]}],
                   "outputBusses": [{"name": "Phones", "channels": [4, 5], "device": "Box"}],
                   "masterOutputBus": "Phones",
                   "devicePrefs": [{"device": "Box", "bufferSize": 128, "inputLatencyOffset": 7}],
                   "aFutureKey": true}}"#,
    )
    .unwrap();
    assert!(s.from_value(&v));
    assert_eq!(s.input_busses.len(), 2, "a bus without a name is dropped");
    assert_eq!(
        s.input_busses[0].channels,
        vec![2, 3],
        "the pair an older build wrote"
    );
    assert_eq!(s.input_busses[1].menu_label(), "Mics (8 ch)");
    assert_eq!(
        (
            s.buffer_size_for("Box"),
            s.input_latency_offset_for("Box"),
            s.buffer_size_for("Else")
        ),
        (128, 7, 0)
    );
    assert_eq!(
        s.resolve_output_bus_channels("Phones"),
        vec![0, 1],
        "its device is not open: the first two"
    );
    s.available_devices = vec!["Box".into()];
    assert_eq!(s.resolve_output_bus_channels("Phones"), vec![4, 5]);
    assert_eq!(s.resolve_output_bus_pair("Phones"), (4, 5));
    let out = s.to_value();
    let old = out.get("io").get("inputBusses").as_array().unwrap()[1].clone();
    assert_eq!(
        (
            old.get("channelA").to_int(),
            old.get("channelB").to_int(),
            old.get("stereo").to_bool()
        ),
        (0, 1, true)
    );
    assert!(out.get("io").has_property("aFutureKey"));
    let mut back = AudioSettings::default();
    assert!(back.from_value(&out));
    back.available_devices = s.available_devices.clone();
    assert_eq!(back, s);
    assert!(
        !AudioSettings::default().from_value(&json::parse("{}").unwrap()),
        "no io: not settings"
    );

    let mut b = AudioBus::contiguous("B", 0, 8);
    b.set_width(10);
    assert_eq!(
        &b.channels[8..],
        &[8, 9],
        "growing continues from the last channel"
    );
    let mut u = AudioBus::contiguous("U", -1, 2);
    u.set_width(3);
    assert_eq!(u.channels, vec![-1, -1, -1], "unbound stays unbound");
    u.set_width(1);
    assert_eq!(u.width(), 1);
    assert_eq!(
        (
            AudioBus::width_from_text(" 6 "),
            AudioBus::width_from_text("6.5"),
            AudioBus::width_from_text("65")
        ),
        (6, 0, 0)
    );
}

fn row(name: &str, i: bool, o: bool, main: bool) -> DeviceRow {
    DeviceRow {
        name: name.into(),
        can_input: true,
        can_output: true,
        input_enabled: i,
        output_enabled: o,
        main,
        kind: RowKind::Audio,
    }
}

#[test]
fn the_device_table_folds_both_ways() {
    let sel =
        device_selection_from_rows(&[row("A", true, true, true), row("B", true, true, false)]);
    assert_eq!(
        (sel.input_device.as_str(), sel.output_device.as_str()),
        ("A", "A"),
        "combined"
    );
    assert_eq!(
        (
            sel.extra_input_devices.clone(),
            sel.extra_output_devices.clone()
        ),
        (vec!["B".into()], vec!["B".into()])
    );
    let sel = device_selection_from_rows(&[
        row("Mic", true, false, false),
        row("Out", false, true, true),
    ]);
    assert_eq!(
        (sel.input_device.as_str(), sel.output_device.as_str()),
        ("Mic", "Out"),
        "split"
    );
    let sel = device_selection_from_rows(&[row("X", false, true, false)]);
    assert_eq!(
        sel.output_device, "X",
        "no main flagged: the first enabled output"
    );

    let mut s = AudioSettings {
        output_device: "Out".into(),
        input_device: "Mic".into(),
        ..AudioSettings::default()
    };
    let rows = device_rows_from_settings(&["Mic".into(), "Out".into()], &["Out".into()], &s);
    assert_eq!(
        rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        vec!["Out", "Mic"],
        "outputs first, once"
    );
    assert!(rows[0].main && rows[0].output_enabled && rows[1].input_enabled && !rows[1].can_output);

    s.disabled_midi_inputs = vec!["Gone".into(), "Keys".into()];
    let ports = vec!["Keys".into(), "Pads".into()];
    assert_eq!(
        enabled_midi_ports(&ports, &s, RowKind::MidiInput),
        vec!["Pads"]
    );
    let mut midi = midi_port_rows_from_settings(&ports, &s, RowKind::MidiInput);
    assert!(
        !midi[0].input_enabled && midi[1].input_enabled && midi[1].can_input && !midi[1].can_output
    );
    midi[0].input_enabled = true;
    midi[1].input_enabled = false;
    assert_eq!(
        disabled_midi_ports_from_rows(&midi, &s.disabled_midi_inputs, RowKind::MidiInput),
        vec!["Pads", "Gone"],
        "switched on again is forgotten; unplugged keeps its answer"
    );
}

/// A device that does not offer the project's rate opens at the
/// nearest one it does -- the higher of two as near -- and says so; one that offers it, quietly.
#[test]
fn a_device_without_the_projects_rate_opens_at_the_nearest_and_says_so() {
    use zonus_app_core::audio_settings::device_rate_for;
    let rates = [44100, 48000, 96000];
    assert_eq!(device_rate_for(&rates, 48000), Some((48000, None)));
    let (rate, warning) = device_rate_for(&rates, 88200).unwrap();
    assert_eq!(rate, 96000, "88.2 kHz: 96 kHz is nearer than 48");
    assert!(
        warning
            .as_deref()
            .is_some_and(|w| w.contains("88200") && w.contains("96000")),
        "{warning:?}"
    );
    assert_eq!(
        device_rate_for(&[44100, 48000], 46050).unwrap().0,
        48000,
        "a tie: the higher"
    );
    assert_eq!(
        device_rate_for(&[], 48000),
        None,
        "no rates reported: left to the device"
    );
}

#[test]
fn the_lookahead_is_written_only_when_not_the_default() {
    let at_default = AudioSettings::default();
    assert_eq!(at_default.anticipation_ms, 100);
    assert!(
        !at_default
            .to_value()
            .get("io")
            .has_property("anticipationMs"),
        "a file at the default is the one the C++ app writes"
    );
    let off = AudioSettings {
        anticipation_ms: 0,
        ..AudioSettings::default()
    };
    let mut back = AudioSettings::default();
    assert!(back.from_value(&off.to_value()));
    assert_eq!(back.anticipation_ms, 0, "Off comes back as Off");
    let mut absent = AudioSettings {
        anticipation_ms: 500,
        ..AudioSettings::default()
    };
    assert!(absent.from_value(&json::parse(r#"{"io": {}}"#).unwrap()));
    assert_eq!(absent.anticipation_ms, 100, "no key reads as the default");
}

/// The header column's width is this app's own key: absent until it is changed, clamped as read.
#[test]
fn the_track_header_width_is_written_once_changed_and_clamped() {
    use zonus_app_core::header_width::{DEFAULT, MAX};
    let mut ui = UiSettings::default();
    assert!(!ui.to_value().has_property("trackHeaderWidth"));
    ui.track_header_width = 320;
    let mut back = UiSettings::default();
    assert!(back.from_value(&ui.to_value()));
    assert_eq!((back.track_header_width, back.others.len()), (320, 0));
    let mut ui = UiSettings::default();
    assert_eq!(ui.track_header_width, DEFAULT);
    assert!(ui.from_value(&json::parse(r#"{"trackHeaderWidth": 9000}"#).unwrap()));
    assert_eq!(ui.track_header_width, MAX);
}
