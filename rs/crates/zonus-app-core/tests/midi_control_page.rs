//! Settings > MIDI Control's model (C++ `ControlSurfacePanel`): Add arms Learn and the next message
//! is the row's address; the monitor names what arrived; the rows and the editor describe a
//! mapping, with only the controls that mean something for its target live.

use zonus_app_core::control_surface_host::DeviceOption;
use zonus_app_core::midi_control_page::*;
use zonus_model::control_surface::{Address, AddressKind, Map, TargetKind, ValueMode};

fn cc(n: i32) -> Address {
    Address {
        kind: AddressKind::Controller,
        channel: 1,
        number: n,
    }
}

#[test]
fn add_arms_learn_and_the_next_message_is_the_address() {
    let mut map = Map::default();
    let mut page = MidiControlPage::default();
    assert_eq!(page.monitor, MONITOR_IDLE);
    page.add(&mut map);
    assert_eq!((page.selected, page.learning), (Some(0), true));
    assert!(page.heard(&mut map, "Desk", &cc(7), 100));
    println!("monitor: {}", page.monitor);
    assert_eq!(page.monitor, "Desk   CC 7 ch1   value 100");
    assert!(!page.learning, "one message ends it");
    assert_eq!(map.mappings[0].address, cc(7));
    assert_eq!(
        map.device, "Desk",
        "the first thing learned names the surface"
    );
    assert!(
        !page.heard(&mut map, "Desk", &cc(8), 0),
        "Learn is off: monitored only"
    );
    assert_eq!(map.mappings[0].address, cc(7));
    assert!(page.remove(&mut map));
    assert!(map.mappings.is_empty());
}

#[test]
fn the_editor_lives_only_where_the_target_means_it() {
    let mut map = Map::default();
    let mut page = MidiControlPage::default();
    page.add(&mut map);
    let options = vec![DeviceOption {
        name: "Pads".into(),
        present: true,
        open: true,
    }];
    let e = editor_for(&map.mappings[0], &options, |_| "Undo".into());
    assert!(e.detail_live && !e.strip_live && !e.value_live && !e.takeover_live && !e.button_live);
    assert_eq!(e.detail, "Undo");

    let gain = TARGETS
        .iter()
        .position(|(k, _)| *k == TargetKind::TrackGain)
        .unwrap();
    assert!(edit_mapping(
        &mut map,
        0,
        &MappingEdit::Target(gain),
        &options
    ));
    assert!(edit_mapping(&mut map, 0, &MappingEdit::Strip(3), &options));
    assert!(edit_mapping(&mut map, 0, &MappingEdit::From(1), &options));
    let e = editor_for(&map.mappings[0], &options, |_| String::new());
    println!("{e:?}");
    assert!(e.strip_live && e.value_live && e.takeover_live && !e.detail_live && !e.button_live);
    assert_eq!((e.strip, e.from), (3, 1));
    assert!(edit_mapping(
        &mut map,
        0,
        &MappingEdit::ValueMode(1),
        &options
    ));
    assert_eq!(map.mappings[0].value_mode, ValueMode::Relative2s);
    assert!(
        !editor_for(&map.mappings[0], &options, |_| String::new()).takeover_live,
        "relative: nothing to pick up"
    );
    assert!(
        !edit_mapping(&mut map, 0, &MappingEdit::ValueMode(1), &options),
        "unchanged"
    );

    let rows = mapping_rows(&map, &|t| {
        describe_target(t, &|_| None, &|s| (s == 2).then(|| "Bass".to_string()))
    });
    println!("{rows:?}");
    assert_eq!(rows[0].target, "Track volume  (strip 3 = Bass)");
    assert_eq!(
        (rows[0].device.as_str(), rows[0].own_device),
        ("Pads", true)
    );
    assert_eq!(rows[0].address, "(not learned)");
}

#[test]
fn addresses_and_targets_are_named_as_cpp_names_them() {
    let note = Address {
        kind: AddressKind::Note,
        channel: 10,
        number: 60,
    };
    assert_eq!(describe_address(&note), "Note C3 ch10");
    let mut map = Map::default();
    let mut page = MidiControlPage::default();
    page.add(&mut map);
    assert!(edit_mapping(&mut map, 0, &MappingEdit::SendCc(74), &[]));
    let t = &map.mappings[0].target;
    assert_eq!(
        describe_target(t, &|_| None, &|_| None),
        "CC 74  (ch 1)  \u{2192}  Control Surface"
    );
    assert_eq!(bank_text(8, 8), "Bank: tracks 9\u{2013}16");
    assert_eq!(device_items("Any device", &[]), ["Any device"]);
}
