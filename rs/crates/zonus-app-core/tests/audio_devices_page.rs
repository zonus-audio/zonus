//! The Audio Settings window's Devices tab (the C++ `DevicesTableComponent`), driven as its clicks
//! drive it: the headings, the audio rows' In / Out / Main, the MIDI rows' own column, the buffer
//! sizes offered, the latency offsets, the status lines and the format lists.

use zonus_app_core::audio_device_table::{DeviceSelection, RowKind};
use zonus_app_core::audio_devices_page::*;
use zonus_app_core::audio_settings::AudioSettings;

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// An interface with both directions, a USB mic (in only), HDMI (out only); a keyboard and a synth.
fn scan() -> DeviceScan {
    DeviceScan {
        drivers: names(&["CoreAudio"]),
        driver: "CoreAudio".into(),
        inputs: names(&["Interface", "USB Mic"]),
        outputs: names(&["Interface", "HDMI"]),
        midi_inputs: names(&["Keys"]),
        midi_outputs: names(&["Synth"]),
    }
}

fn settings() -> AudioSettings {
    AudioSettings {
        output_device: "Interface".into(),
        input_device: "Interface".into(),
        ..AudioSettings::default()
    }
}

fn row(page: &DevicesPage, name: &str, kind: RowKind) -> usize {
    page.rows
        .iter()
        .position(|r| r.name == name && r.kind == kind)
        .unwrap_or_else(|| panic!("no row {name:?}: {:?}", page.rows))
}

fn table(page: &DevicesPage) -> Vec<String> {
    page.rows
        .iter()
        .map(|r| {
            format!(
                "{:?} {} in={} out={} main={}",
                r.kind, r.name, r.input_enabled, r.output_enabled, r.main
            )
        })
        .collect()
}

#[test]
fn three_headings_even_over_nothing_and_the_rows_from_the_settings() {
    let page = DevicesPage::new(scan(), &settings());
    for line in table(&page) {
        println!("{line}");
    }
    let kinds: Vec<(RowKind, &str)> = page
        .rows
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            (RowKind::Section, "Audio devices"),
            (RowKind::Audio, "Interface"),
            (RowKind::Audio, "HDMI"),
            (RowKind::Audio, "USB Mic"),
            (RowKind::Section, "MIDI inputs"),
            (RowKind::MidiInput, "Keys"),
            (RowKind::Section, "MIDI outputs"),
            (RowKind::MidiOutput, "Synth"),
        ]
    );
    let i = &page.rows[1];
    assert!(i.main && i.input_enabled && i.output_enabled);

    let empty = DevicesPage::new(DeviceScan::default(), &AudioSettings::default());
    assert_eq!(empty.rows.len(), 3, "{:?}", table(&empty));
}

#[test]
fn in_and_out_open_satellites_and_main_moves_the_clock() {
    let mut s = settings();
    let mut page = DevicesPage::new(scan(), &s);

    let mic = row(&page, "USB Mic", RowKind::Audio);
    let change = page.click(mic, Column::In, &mut s);
    println!("{change:?}");
    assert_eq!(
        change,
        DeviceChange::Audio(DeviceSelection {
            input_device: "Interface".into(),
            output_device: "Interface".into(),
            extra_input_devices: names(&["USB Mic"]),
            extra_output_devices: vec![],
        })
    );
    assert_eq!(s.extra_input_devices, ["USB Mic"], "stored");
    assert_eq!(s.device_type, "CoreAudio");

    // HDMI as main: its output on, the clock moves; the interface keeps playing as a satellite.
    let hdmi = row(&page, "HDMI", RowKind::Audio);
    page.click(hdmi, Column::Main, &mut s);
    println!("{:?}", table(&page));
    assert_eq!(s.output_device, "HDMI");
    assert_eq!(s.extra_output_devices, ["Interface"]);
    assert!(page.rows[hdmi].main && page.rows[hdmi].output_enabled);

    // Its output off: no longer the clock, which falls back to the first enabled output.
    page.click(hdmi, Column::Out, &mut s);
    assert_eq!(s.output_device, "Interface");
    assert!(s.extra_output_devices.is_empty());

    // A cell a row cannot have does nothing: HDMI has no input, a heading no boxes.
    assert_eq!(page.click(hdmi, Column::In, &mut s), DeviceChange::None);
    assert_eq!(page.click(0, Column::Out, &mut s), DeviceChange::None);
    assert_eq!(page.click(99, Column::Out, &mut s), DeviceChange::None);
}

#[test]
fn a_midi_port_answers_only_in_its_own_column_and_is_remembered_switched_off() {
    let mut s = settings();
    s.disabled_midi_inputs = names(&["Unplugged"]);
    let mut page = DevicesPage::new(scan(), &s);
    assert_eq!(
        page.midi_ports(&s),
        DeviceChange::Midi {
            inputs: names(&["Keys"]),
            outputs: names(&["Synth"])
        }
    );
    let keys = row(&page, "Keys", RowKind::MidiInput);
    assert_eq!(page.click(keys, Column::Out, &mut s), DeviceChange::None);
    assert_eq!(page.click(keys, Column::Main, &mut s), DeviceChange::None);
    let change = page.click(keys, Column::In, &mut s);
    println!("{change:?} off {:?}", s.disabled_midi_inputs);
    assert_eq!(
        change,
        DeviceChange::Midi {
            inputs: vec![],
            outputs: names(&["Synth"])
        }
    );
    assert_eq!(s.disabled_midi_inputs, ["Keys", "Unplugged"]);
    let synth = row(&page, "Synth", RowKind::MidiOutput);
    page.click(synth, Column::Out, &mut s);
    assert_eq!(s.disabled_midi_outputs, ["Synth"]);
}

#[test]
fn buffer_sizes_are_the_open_devices_else_the_common_ones_with_the_current_first() {
    let mut s = settings();
    let page = DevicesPage::new(scan(), &s);
    let open = OpenDevice {
        name: "Interface".into(),
        sample_rate: 48000.0,
        buffer: 96,
        buffer_sizes: vec![64, 128, 256],
        ..OpenDevice::default()
    };
    let (i, h) = (
        row(&page, "Interface", RowKind::Audio),
        row(&page, "HDMI", RowKind::Audio),
    );
    for (r, want) in [
        (i, (vec![96, 64, 128, 256], Some(0))),
        (h, (COMMON_BUFFERS.to_vec(), Some(0))),
    ] {
        let got = page.buffer_sizes(r, &s, Some(&open)).unwrap();
        println!("{}: {got:?}", page.rows[r].name);
        assert_eq!(got, want);
    }
    s.set_buffer_size_for("HDMI", 512);
    assert_eq!(
        page.buffer_sizes(h, &s, Some(&open)).unwrap().1,
        Some(4),
        "the stored size chosen"
    );
    let keys = row(&page, "Keys", RowKind::MidiInput);
    assert_eq!(page.buffer_sizes(keys, &s, Some(&open)), None);
    assert_eq!(page.buffer_sizes(0, &s, Some(&open)), None);
}

#[test]
fn a_buffer_size_reopens_and_a_latency_offset_only_saves() {
    let mut s = settings();
    let mut page = DevicesPage::new(scan(), &s);
    let i = row(&page, "Interface", RowKind::Audio);
    assert!(matches!(
        page.buffer_chosen(i, 256, &mut s),
        DeviceChange::Audio(_)
    ));
    assert_eq!(s.buffer_size_for("Interface"), 256);

    assert_eq!(page.latency_typed(i, true, 120, &mut s), DeviceChange::Save);
    assert_eq!(page.latency_typed(i, false, -8, &mut s), DeviceChange::Save);
    println!(
        "in {} out {}",
        s.input_latency_offset_for("Interface"),
        s.output_latency_offset_for("Interface")
    );
    assert_eq!(page.latency_offset(i, true, &s), Some(120));
    assert_eq!(page.latency_offset(i, false, &s), Some(-8));
    // HDMI has no input, so no In-lat.
    let h = row(&page, "HDMI", RowKind::Audio);
    assert_eq!(page.latency_offset(h, true, &s), None);
    assert_eq!(page.latency_typed(h, true, 5, &mut s), DeviceChange::None);
}

#[test]
fn the_status_names_the_main_device_its_latency_and_the_satellites() {
    let mut s = settings();
    s.extra_input_devices = names(&["USB Mic"]);
    let page = DevicesPage::new(scan(), &s);
    let open = OpenDevice {
        name: "Interface".into(),
        sample_rate: 48000.0,
        buffer: 512,
        input_latency: 0,
        output_latency: 240,
        ..OpenDevice::default()
    };
    let status = page.status(Some(&open), &s, "");
    println!("{status}");
    assert_eq!(
        status,
        "Main: Interface  @ 48000 Hz, buffer 512 smp  (~10.7 ms)\n\
         Reported latency in 0.0 / out 5.0 ms\n\
         1 satellite device(s), drift-compensated on their own clocks."
    );
    s.set_input_latency_offset_for("Interface", 96);
    assert!(
        page.status(Some(&open), &s, "")
            .contains("  (+offset in 2.0 / out 0.0 ms)")
    );
    assert!(
        page.status(None, &s, "")
            .starts_with("No audio device open.")
    );
    assert!(
        page.status(Some(&open), &s, "busy")
            .starts_with("Error: busy")
    );
    assert!(page.can_measure());

    let none = DevicesPage::new(scan(), &AudioSettings::default());
    assert!(!none.can_measure(), "no main output");
}

#[test]
fn the_format_lists_offer_the_devices_rates_and_three_depths() {
    let open = OpenDevice {
        sample_rates: vec![44100.0, 48000.0, 96000.0],
        ..OpenDevice::default()
    };
    assert_eq!(
        sample_rate_choices(Some(&open), 48000.0),
        (names(&["44100", "48000", "96000"]), 1)
    );
    assert_eq!(sample_rate_choices(None, 44100.0), (names(&["44100"]), 0));
    assert_eq!(bit_depth_choices(24), (names(&["16", "24", "32"]), 1));
}

#[test]
fn the_view_shows_each_rows_own_cells_only() {
    let mut s = settings();
    s.set_input_latency_offset_for("Interface", 12);
    let page = DevicesPage::new(scan(), &s);
    let view = page.view(&s, None);
    for v in &view {
        println!("{v:?}");
    }
    let by = |name: &str| view.iter().find(|v| v.name == name).unwrap();
    let i = by("Interface");
    assert!(i.main);
    assert_eq!(
        (i.input, i.output, i.main_mark),
        (Some(true), Some(true), Some((true, true)))
    );
    assert_eq!(i.input_latency, Some(12));
    assert_eq!(
        i.buffer.as_ref().map(|b| b.0.len()),
        Some(COMMON_BUFFERS.len())
    );
    let h = by("HDMI");
    assert_eq!(
        (h.input, h.output, h.main_mark),
        (None, Some(false), Some((false, false)))
    );
    assert_eq!(h.input_latency, None);
    let mic = by("USB Mic");
    assert_eq!(
        (mic.output, mic.main_mark, mic.output_latency),
        (None, None, None)
    );
    let keys = by("Keys");
    assert_eq!(
        (keys.input, keys.output, keys.main_mark, keys.buffer.clone()),
        (Some(true), None, None, None)
    );
    let heading = by("MIDI outputs");
    assert_eq!(
        (heading.input, heading.output, heading.buffer.clone()),
        (None, None, None)
    );
}

#[test]
fn the_windows_keys_are_written_over_settings_json_as_it_is_now() {
    let dir = std::env::temp_dir().join(format!("zonus-audio-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    // What the C++ app wrote, a key this version does not know among it.
    std::fs::write(
        &file,
        r#"{ "io": { "deviceType": "CoreAudio", "outputDevice": "Interface", "inputBufferSize": 256, "futureKey": 7 } }"#,
    )
    .unwrap();
    let mut mine = settings();
    mine.extra_input_devices = names(&["USB Mic"]);
    mine.input_buffer_size = 999;
    AudioSettings::update_file(&file, |d| d.take_device_keys(&mine)).unwrap();
    let mut back = AudioSettings::default();
    assert!(back.load_from(&file));
    println!("{}", std::fs::read_to_string(&file).unwrap());
    assert_eq!(back.extra_input_devices, ["USB Mic"]);
    assert_eq!(
        back.input_buffer_size, 256,
        "the legacy key is not the window's"
    );
    assert!(
        back.others.iter().any(|(k, _)| k == "futureKey"),
        "{:?}",
        back.others
    );

    std::fs::write(&file, "{ broken").unwrap();
    assert!(AudioSettings::update_file(&file, |d| d.take_device_keys(&mine)).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
    let _ = std::fs::remove_dir_all(&dir);
}
