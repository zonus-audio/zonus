//! The control surface's pure half (`Tests_ControlSurface`): addresses and their claim keys, what a
//! message means (faders through the mixer's law, pan's exact centre, presses and releases, toggle
//! against direct, the relative encodings, jump against pickup, a remap's pass-through), the
//! configurations and which hardware they listen to, learning, the library, and the file -- both
//! shapes, and this machine's own `midicontrol.json` read and written back unchanged.

use zonus_model::control_surface::*;
use zonus_model::fader_law::{fader_range, fader_top_gain};

fn cc(number: u8, value: u8, channel: u8) -> [u8; 3] {
    [0xb0 | (channel - 1), number, value]
}
fn cc1(number: u8, value: u8) -> [u8; 3] {
    cc(number, value, 1)
}
fn note_on(channel: u8, key: u8, vel: u8) -> [u8; 3] {
    [0x90 | (channel - 1), key, vel]
}
fn note_off(channel: u8, key: u8) -> [u8; 3] {
    [0x80 | (channel - 1), key, 0]
}

fn cc_to(number: i32, kind: TargetKind, strip: i32) -> Mapping {
    Mapping {
        device: "Oxygen 49".into(),
        address: Address {
            kind: AddressKind::Controller,
            channel: 1,
            number,
        },
        target: Target {
            kind,
            strip,
            ..Target::default()
        },
        ..Mapping::default()
    }
}

/// `resolve` with a throwaway state.
fn once(m: &Mapping, msg: &[u8], current: f32) -> Action {
    resolve(m, msg, current, &mut MappingState::default())
}

#[test]
fn addresses_and_their_keys() {
    let on = address_of(&note_on(3, 60, 100));
    assert_eq!((on.kind, on.channel, on.number), (AddressKind::Note, 3, 60));
    assert_eq!(
        address_of(&note_off(3, 60)),
        on,
        "the release shares the press's address"
    );
    let c = address_of(&cc(7, 100, 2));
    assert_eq!(
        (c.kind, c.channel, c.number),
        (AddressKind::Controller, 2, 7)
    );
    assert_eq!(
        address_of(&[0xf8]).kind,
        AddressKind::None,
        "clock is no address"
    );
    assert_eq!(address_of(&[0xe0, 0, 64]).kind, AddressKind::PitchBend);

    let msgs: [&[u8]; 7] = [
        &cc(7, 64, 1),
        &cc(74, 0, 16),
        &note_on(1, 36, 127),
        &note_off(1, 36),
        &[0xe4, 0, 0],
        &[0xc1, 9],
        &[0xda, 40],
    ];
    for m in msgs {
        let k = claim_key_of(m);
        assert!(k >= 0 && k == claim_key(&address_of(m)), "{m:?}: {k}");
    }
    assert_eq!(claim_key_of(&[0xf8]), -1);
    let key = |kind, channel, number| {
        claim_key(&Address {
            kind,
            channel,
            number,
        })
    };
    assert_ne!(
        key(AddressKind::Controller, 1, 7),
        key(AddressKind::Note, 1, 7)
    );
    assert_ne!(
        key(AddressKind::Controller, 1, 7),
        key(AddressKind::Controller, 2, 7)
    );
    assert_eq!(CLAIM_KEYS, 5 * 16 * 128);
}

#[test]
fn a_fader_follows_the_mixers_law_and_a_pan_finds_centre() {
    let m = cc_to(7, TargetKind::TrackGain, 2);
    let top = once(&m, &cc1(7, 127), 0.0);
    assert_eq!((top.kind, top.strip), (TargetKind::TrackGain, 2));
    assert!((top.value - fader_top_gain()).abs() < 1e-4, "{}", top.value);
    assert_eq!(once(&m, &cc1(7, 0), 0.0).value, 0.0);
    let mid = once(&m, &cc1(7, 64), 0.0).value;
    let want = fader_range().convert_from_0to1(64.0 / 127.0);
    assert!(
        (mid - want).abs() < 1e-4,
        "{mid} against the fader's {want}"
    );

    let p = cc_to(10, TargetKind::TrackPan, 0);
    assert_eq!(once(&p, &cc1(10, 64), 0.0).value, 0.0, "64 is dead centre");
    assert_eq!(once(&p, &cc1(10, 0), 0.0).value, -1.0);
    assert_eq!(once(&p, &cc1(10, 127), 0.0).value, 1.0);
    assert!(once(&p, &cc1(10, 32), 0.0).value < 0.0 && once(&p, &cc1(10, 96), 0.0).value > 0.0);
}

#[test]
fn a_press_acts_and_a_release_does_not() {
    let mut play = cc_to(117, TargetKind::Command, 0);
    play.target.command_id = 0x2029;
    assert_eq!(once(&play, &cc1(117, 127), 0.0).kind, TargetKind::Command);
    assert_eq!(once(&play, &cc1(117, 0), 0.0).kind, TargetKind::None);
    assert_eq!(once(&play, &cc1(117, 127), 0.0).command_id, 0x2029);
    let mut pad = play.clone();
    pad.address.kind = AddressKind::Note;
    pad.address.number = 36;
    assert_eq!(
        once(&pad, &note_on(1, 36, 100), 0.0).kind,
        TargetKind::Command
    );
    assert_eq!(once(&pad, &note_off(1, 36), 0.0).kind, TargetKind::None);
    assert_eq!(
        once(&pad, &note_on(1, 36, 0), 0.0).kind,
        TargetKind::None,
        "velocity 0 is an off"
    );

    let mut mute = cc_to(50, TargetKind::TrackMute, 3);
    mute.button_mode = ButtonMode::Toggle;
    let down = once(&mute, &cc1(50, 127), 0.0);
    assert_eq!(
        (down.kind, down.strip, down.bool_op),
        (TargetKind::TrackMute, 3, BoolOp::Toggle)
    );
    assert_eq!(once(&mute, &cc1(50, 0), 0.0).kind, TargetKind::None);
    let mut solo = cc_to(51, TargetKind::TrackSolo, 1);
    solo.button_mode = ButtonMode::Direct;
    assert_eq!(once(&solo, &cc1(51, 127), 0.0).bool_op, BoolOp::SetTrue);
    let off = once(&solo, &cc1(51, 0), 0.0);
    assert_eq!(
        (off.kind, off.bool_op),
        (TargetKind::TrackSolo, BoolOp::SetFalse)
    );

    // The latching button that made the two modes necessary.
    let mut arm = cc_to(52, TargetKind::TrackArm, 0);
    assert!(
        once(&arm, &cc1(52, 127), 0.0).kind == TargetKind::TrackArm
            && once(&arm, &cc1(52, 0), 0.0).kind == TargetKind::None,
        "latching + toggle: every other push is swallowed"
    );
    arm.button_mode = ButtonMode::Direct;
    assert_eq!(once(&arm, &cc1(52, 0), 0.0).bool_op, BoolOp::SetFalse);
    assert_eq!(
        default_button_mode_for(AddressKind::Note),
        ButtonMode::Toggle
    );
    assert_eq!(
        default_button_mode_for(AddressKind::Controller),
        ButtonMode::Direct
    );
}

#[test]
fn relative_encoders_and_takeover() {
    use ValueMode::*;
    let cases = [
        (Relative2s, 1, 1),
        (Relative2s, 127, -1),
        (RelativeSignBit, 1, 1),
        (RelativeSignBit, 65, -1),
        (RelativeOffset, 65, 1),
        (RelativeOffset, 63, -1),
        (Relative2s, 64, 0),
    ];
    for (mode, raw, want) in cases {
        assert_eq!(relative_delta(mode, raw), want, "{mode:?} {raw}");
    }
    let mut knob = cc_to(16, TargetKind::TrackGain, 0);
    knob.value_mode = Relative2s;
    assert!(once(&knob, &cc1(16, 1), 1.0).value > 1.0);
    assert!(once(&knob, &cc1(16, 127), 1.0).value < 1.0);
    assert_eq!(once(&knob, &cc1(16, 64), 1.0).kind, TargetKind::None);
    assert!(once(&knob, &cc1(16, 127), 0.0).value >= 0.0);
    assert!(once(&knob, &cc1(16, 1), fader_top_gain()).value <= fader_top_gain() + 1e-5);

    let jumpy = cc_to(7, TargetKind::TrackGain, 0);
    assert_eq!(
        once(&jumpy, &cc1(7, 127), 0.0).kind,
        TargetKind::TrackGain,
        "jump: next value wins"
    );
    let mut pick = jumpy;
    pick.takeover = Takeover::Pickup;
    let unity_cc = f64::from(to_norm(TargetKind::TrackGain, 1.0) * 127.0).round_ties_even() as u8;
    let mut st = MappingState::default();
    assert_eq!(
        resolve(&pick, &cc1(7, 0), 1.0, &mut st).kind,
        TargetKind::None
    );
    assert_eq!(
        resolve(&pick, &cc1(7, unity_cc / 2), 1.0, &mut st).kind,
        TargetKind::None
    );
    assert_eq!(
        resolve(&pick, &cc1(7, unity_cc + 8), 1.0, &mut st).kind,
        TargetKind::TrackGain,
        "it takes over when it CROSSES"
    );
    assert_eq!(
        resolve(&pick, &cc1(7, 0), 1.0, &mut st).kind,
        TargetKind::TrackGain,
        "and stays"
    );
}

#[test]
fn a_remap_is_a_pass_through_and_portable() {
    let m = Mapping {
        device: "Oxygen 49".into(),
        address: Address {
            kind: AddressKind::Controller,
            channel: 1,
            number: 21,
        },
        target: Target {
            kind: TargetKind::SendCc,
            cc_number: 74,
            cc_channel: 3,
            ..Target::default()
        },
        ..Mapping::default()
    };
    assert!(is_continuous_target(TargetKind::SendCc));
    assert!(to_norm(TargetKind::SendCc, 0.5) == 0.5 && from_norm(TargetKind::SendCc, 0.25) == 0.25);
    assert_ne!(to_norm(TargetKind::TrackGain, 0.5), 0.5);
    let mut st = MappingState::default();
    let top = resolve(&m, &cc1(21, 127), 0.0, &mut st);
    assert_eq!(
        (top.kind, top.cc_number, top.cc_channel),
        (TargetKind::SendCc, 74, 3)
    );
    assert!((top.value - 1.0).abs() < 1e-6);
    let mid = resolve(&m, &cc1(21, 64), 0.0, &mut st).value;
    assert!((mid - 64.0 / 127.0).abs() < 1e-6, "{mid}");
    let mut map = Map {
        name: "Rig".into(),
        ..Map::default()
    };
    map.set(m);
    let back = map_from_value(&map_to_value(&map));
    let t = back.mappings[0].target;
    assert_eq!(
        (t.kind, t.cc_number, t.cc_channel),
        (TargetKind::SendCc, 74, 3)
    );
    // A configuration from before the channel existed reads channel 1, not 0.
    let old = r#"{"mappings":[{"kind":"cc","channel":1,"number":21,"target":"sendCc","cc":74}]}"#;
    let lib = library_from_json(old);
    assert_eq!(lib.active_map().mappings[0].target.cc_channel, 1);
}

#[test]
fn the_file_names_its_kinds_and_drops_what_it_cannot_read() {
    let mut map = Map {
        strip_count: 9,
        ..Map::default()
    };
    map.set(cc_to(7, TargetKind::TrackGain, 0));
    map.set(cc_to(10, TargetKind::TrackPan, 0));
    let mut rec = cc_to(118, TargetKind::Command, 0);
    rec.target.command_id = 0x2029;
    rec.button_mode = ButtonMode::Direct;
    map.set(rec.clone());
    let text = zonus_box::json::to_string(&map_to_value(&map), zonus_box::json::Spacing::Pretty);
    assert!(
        text.contains("\"trackGain\"") && text.contains("\"cc\""),
        "{text}"
    );
    let back = map_from_value(&zonus_box::json::parse_or_void(&text));
    assert_eq!((back.mappings.len(), back.strip_count), (3, 9));
    let b = back.find("Oxygen 49", &rec.address).expect("the button");
    assert_eq!(
        (b.target.command_id, b.button_mode),
        (0x2029, ButtonMode::Direct)
    );

    let momentary = r#"{"mappings":[{"kind":"cc","channel":1,"number":52,"target":"trackArm","button":"momentary"}]}"#;
    assert_eq!(
        library_from_json(momentary).active_map().mappings[0].button_mode,
        ButtonMode::Direct
    );
    let junk =
        r#"{"mappings":[{"kind":"quantumFlux","channel":1,"number":3,"target":"trackGain"}]}"#;
    assert!(
        library_from_json(junk).active_map().mappings.is_empty(),
        "dropped, not defaulted"
    );

    let mut twice = Map::default();
    twice.set(cc_to(7, TargetKind::TrackGain, 0));
    twice.set(cc_to(7, TargetKind::TrackPan, 0));
    assert_eq!(twice.mappings.len(), 1, "learning twice re-binds");
    assert_eq!(twice.mappings[0].target.kind, TargetKind::TrackPan);
}

#[test]
fn which_hardware_a_mapping_listens_to_and_how_learning_decides() {
    let mut map = Map {
        device: "Oxygen 49".into(),
        ..Map::default()
    };
    let mut inherited = cc_to(7, TargetKind::TrackGain, 0);
    inherited.device.clear();
    map.mappings.push(inherited.clone());
    let mut own = cc_to(20, TargetKind::TrackPan, 0);
    own.device = "nanoKONTROL".into();
    map.mappings.push(own);
    assert_eq!(map.device_of(&map.mappings[0]), "Oxygen 49");
    assert_eq!(map.device_of(&map.mappings[1]), "nanoKONTROL");
    assert!(map.has_device_overrides());
    let fader = address_of(&cc1(7, 100));
    assert_eq!(map.find_index("Oxygen 49", &fader), Some(0));
    assert_eq!(
        map.find_index("Launchkey", &fader),
        None,
        "the same CC from another controller"
    );
    let knob = address_of(&cc1(20, 64));
    assert_eq!(map.find_index("nanoKONTROL", &knob), Some(1));
    assert_eq!(map.find_index("Oxygen 49", &knob), None);
    let any = Map {
        mappings: vec![inherited],
        ..Map::default()
    };
    assert_eq!(any.find_index("whatever is plugged in", &fader), Some(0));
    map.fold_device_overrides_in();
    assert!(!map.has_device_overrides() && map.device_of(&map.mappings[1]) == "Oxygen 49");

    let mut fresh = Map::default();
    fresh.mappings.push(Mapping::default());
    learn_into(&mut fresh, 0, "Oxygen 49", &address_of(&cc1(7, 64)));
    assert_eq!(
        fresh.device, "Oxygen 49",
        "the first thing learned names the surface"
    );
    assert!(fresh.mappings[0].device.is_empty());
    assert_eq!(fresh.mappings[0].address.number, 7);
    fresh.mappings.push(Mapping::default());
    learn_into(&mut fresh, 1, "Oxygen 49", &address_of(&cc1(8, 64)));
    assert!(fresh.mappings[1].device.is_empty());
    fresh.mappings.push(Mapping::default());
    learn_into(&mut fresh, 2, "nanoKONTROL", &address_of(&cc1(9, 64)));
    assert_eq!(fresh.mappings[2].device, "nanoKONTROL");
    assert_eq!(fresh.device, "Oxygen 49");
    fresh.mappings.push(Mapping::default());
    learn_into(
        &mut fresh,
        3,
        "Oxygen 49",
        &address_of(&note_on(1, 36, 100)),
    );
    assert_eq!(
        (fresh.mappings[3].button_mode, fresh.mappings[3].value_mode),
        (ButtonMode::Toggle, ValueMode::Absolute)
    );

    let mut any_device = Map::default();
    any_device.mappings.push(Mapping::default());
    learn_into(&mut any_device, 0, "Oxygen 49", &address_of(&cc1(7, 64)));
    any_device.device.clear();
    any_device.mappings[0].device.clear();
    any_device.mappings.push(Mapping::default());
    learn_into(&mut any_device, 1, "Oxygen 49", &address_of(&cc1(8, 64)));
    assert!(any_device.device.is_empty() && any_device.mappings[1].device.is_empty());

    let mut legacy_shape = Map::default();
    legacy_shape.set(cc_to(7, TargetKind::TrackGain, 0));
    legacy_shape.mappings.push(Mapping::default());
    learn_into(&mut legacy_shape, 1, "Oxygen 49", &address_of(&cc1(8, 64)));
    assert_eq!(legacy_shape.mappings[1].device, "Oxygen 49");
}

#[test]
fn the_library_keeps_one_and_names_them_uniquely() {
    let mut lib = Library::default();
    assert!(lib.len() == 1 && lib.active_map().name == "Default");
    assert!(!lib.remove_at(0), "never the last one");
    lib.active_map_mut().device = "Oxygen 49".into();
    lib.active_map_mut().set(cc_to(7, TargetKind::TrackGain, 0));
    let mixing = lib.add(Map {
        name: "Mixing".into(),
        device: "nanoKONTROL".into(),
        ..Map::default()
    });
    assert_eq!(
        (mixing, lib.names().join(",")),
        (1, "Default,Mixing".to_string())
    );
    lib.add(Map {
        name: "Mixing".into(),
        ..Map::default()
    });
    assert_eq!(lib.names()[2], "Mixing 2");
    lib.active = mixing as i32;
    assert!(lib.active_map().name == "Mixing" && lib.active_map().mappings.is_empty());
    assert!(lib.remove_at(mixing));
    assert_eq!(
        (lib.active_index(), lib.active_map().name.as_str()),
        (mixing, "Mixing 2")
    );
    lib.active = lib.len() as i32 - 1;
    assert!(lib.remove_at(lib.len() - 1) && lib.active_index() == lib.len() - 1);

    let mut lib = Library::default();
    lib.active_map_mut().name = "Tracking".into();
    lib.active_map_mut().device = "Oxygen 49".into();
    lib.active_map_mut().set(cc_to(7, TargetKind::TrackGain, 0));
    lib.add(Map {
        name: "Mixing".into(),
        device: "nanoKONTROL".into(),
        ..Map::default()
    });
    lib.active = 1;
    let back = library_from_json(&library_to_json(&lib));
    assert_eq!(back.len(), 2);
    assert_eq!(
        (
            back.names()[0].as_str(),
            back.configurations[0].device.as_str(),
            back.active_index()
        ),
        ("Tracking", "Oxygen 49", 1)
    );

    // The one-map file that came before, every mapping naming one controller: adopted.
    let legacy = r#"{"mappings":[
        {"device":"Oxygen 49","kind":"cc","channel":1,"number":7,"target":"trackGain","strip":0},
        {"device":"Oxygen 49","kind":"cc","channel":1,"number":8,"target":"trackPan","strip":0}]}"#;
    let migrated = library_from_json(legacy);
    let m = migrated.active_map();
    assert!(migrated.len() == 1 && m.name == "Default" && m.device == "Oxygen 49");
    assert!(!m.has_device_overrides());
    let f = address_of(&cc1(7, 100));
    assert!(m.find_index("Oxygen 49", &f) == Some(0) && m.find_index("Launchkey", &f).is_none());

    let mut mixed = Map::default();
    mixed.set(cc_to(7, TargetKind::TrackGain, 0));
    let mut any = cc_to(9, TargetKind::TrackMute, 0);
    any.device.clear();
    mixed.set(any);
    adopt_common_device(&mut mixed);
    assert!(mixed.device.is_empty() && mixed.mappings[0].device == "Oxygen 49");

    let exported = library_from_value(&map_to_value(&lib.configurations[0]));
    assert!(exported.len() == 1 && exported.active_map().name == "Tracking");
}

/// This machine's own `midicontrol.json`, written by the C++ app: read and written back unchanged.
#[test]
fn this_machines_file_reads_and_writes_back_unchanged() {
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let path = std::path::Path::new(&home).join("Library/Zonus/midicontrol.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        println!("SKIPPED: no {}", path.display());
        return;
    };
    let lib = library_from_json(&text);
    let read = |text: &str| zonus_box::json::parse(text).unwrap();
    let mappings: usize = lib.configurations.iter().map(|m| m.mappings.len()).sum();
    println!("{} configuration(s), {mappings} mapping(s)", lib.len());
    // Every value with its type and place; the layout of the text is the format's own.
    assert_eq!(read(&library_to_json(&lib)), read(&text));
}
