//! The Audio Settings window's Channels & Busses tab (the C++ `ChannelBusComponent`): the channel
//! names and pickers in the combined space, the default busses, the edits and what follows a
//! rename, the absent channels' names, and the master's and the click's bus.

use zonus_app_core::audio_settings::{AudioBus, AudioSettings};
use zonus_app_core::channel_busses_page::*;

fn device(name: &str, channels: &[&str]) -> DeviceChannels {
    DeviceChannels {
        device: name.into(),
        names: channels.iter().map(|c| c.to_string()).collect(),
    }
}

/// An interface with two inputs and four outputs, and a USB mic as an input satellite; HDMI as an
/// output satellite.
fn page() -> ChannelBussesPage {
    ChannelBussesPage::new(ChannelLayout {
        inputs: vec![
            device("Interface", &["Mic 1", "Mic 2"]),
            device("USB Mic", &["Mono"]),
        ],
        outputs: vec![
            device("Interface", &["Main L", "Main R", "Phones L", "Phones R"]),
            device("HDMI", &["L", "R"]),
        ],
    })
}

fn settings_with_devices() -> AudioSettings {
    AudioSettings {
        available_devices: vec!["Interface".into(), "USB Mic".into(), "HDMI".into()],
        ..AudioSettings::default()
    }
}

#[test]
fn channels_are_named_by_the_user_else_the_driver_and_absent_ones_are_marked() {
    let p = page();
    let mut s = settings_with_devices();
    s.input_channel_names = vec!["".into(), "Guitar".into()];
    s.input_busses = vec![AudioBus::mono("Far", 5)];
    let names = p.picker_names(&s, false);
    println!("{names:?}");
    assert_eq!(
        names,
        [
            "1: Mic 1",
            "2: Guitar",
            "3: Mono",
            "4: In 4  (absent)",
            "5: In 5  (absent)",
            "6: In 6  (absent)"
        ]
    );
    let rows = p.channel_rows(&s, false);
    println!("{rows:?}");
    assert_eq!(rows.len(), 3, "only the channels open now are edited");
    assert_eq!(rows[1].driver.as_deref(), Some("Mic 2"));
    assert_eq!(
        rows[2].driver.as_deref(),
        Some("Mono"),
        "a satellite's channel named by its own driver, not \"In 3\""
    );
    assert_eq!(rows[2].device.as_deref(), Some("USB Mic"));

    let nothing = ChannelBussesPage::default();
    assert_eq!(
        nothing.picker_names(&AudioSettings::default(), true),
        ["1: Out 1  (absent)", "2: Out 2  (absent)"],
        "two offered with nothing open"
    );
}

#[test]
fn a_bus_binds_to_its_first_channels_device_but_an_output_satellite_stays_unpinned() {
    let p = page();
    for (index, output, want) in [
        (Some(0), false, "Interface"),
        (Some(2), false, "USB Mic"),
        (Some(3), true, "Interface"),
        (Some(4), true, ""),
        (Some(9), true, ""),
        (None, false, ""),
    ] {
        let got = p.device_for_channel(index, output);
        println!("{index:?} output={output} -> {got:?}");
        assert_eq!(got, want);
    }
    assert_eq!(p.device_label_for_channel(4, true).as_deref(), Some("HDMI"));
}

#[test]
fn defaults_are_seeded_per_side_only_when_it_has_none() {
    let p = page();
    let mut s = settings_with_devices();
    s.output_busses = vec![AudioBus::stereo_pair("Mains", 0, 1)];
    assert_eq!(p.seed_default_busses(&mut s), [true, false]);
    let ins: Vec<(String, Vec<i32>, String)> = s
        .input_busses
        .iter()
        .map(|b| (b.name.clone(), b.channels.clone(), b.device.clone()))
        .collect();
    println!("{ins:?}");
    assert_eq!(
        ins,
        [
            ("In 1".into(), vec![0], "Interface".into()),
            ("In 2".into(), vec![1], "Interface".into()),
            ("In 3".into(), vec![2], "USB Mic".into()),
            ("In 1+2".into(), vec![0, 1], "Interface".into()),
        ]
    );
    assert_eq!(s.output_busses.len(), 1, "the output side kept its own");
}

#[test]
fn adding_picking_widening_and_removing_busses() {
    let p = page();
    let mut s = settings_with_devices();
    p.edit(&mut s, false, BusEdit::AddMono);
    p.edit(&mut s, false, BusEdit::AddStereo);
    p.edit(&mut s, false, BusEdit::AddMultichannel(3));
    let rows = p.bus_rows(&s, false);
    for r in &rows {
        println!("{r:?}");
    }
    assert_eq!(
        rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["Mono 1", "Stereo 2", "Multi 3"]
    );
    assert_eq!(rows[2].picks, [Some(0), Some(1), Some(2)]);
    assert_eq!(rows[2].width, 3);

    // The first channel moved to the satellite: the bus moves with it.
    p.edit(
        &mut s,
        false,
        BusEdit::PickChannel {
            bus: 0,
            k: 0,
            channel: Some(2),
        },
    );
    assert_eq!(s.input_busses[0].device, "USB Mic");
    p.edit(
        &mut s,
        false,
        BusEdit::PickChannel {
            bus: 1,
            k: 1,
            channel: None,
        },
    );
    assert_eq!(s.input_busses[1].channels, [0, -1]);
    assert_eq!(p.bus_rows(&s, false)[1].picks, [Some(0), None]);

    p.edit(&mut s, false, BusEdit::SetWidth(1, 4));
    assert_eq!(
        s.input_busses[1].channels,
        [0, -1, -1, -1],
        "grows unbound past an unbound end"
    );
    p.edit(&mut s, false, BusEdit::Remove(0));
    assert_eq!(s.input_busses[0].name, "Stereo 2");
}

#[test]
fn a_renamed_output_bus_keeps_the_master_and_the_click_on_it() {
    let p = page();
    let mut s = settings_with_devices();
    s.output_busses = vec![
        AudioBus::stereo_pair("Mains", 0, 1),
        AudioBus::stereo_pair("Phones", 2, 3),
    ];
    s.master_output_bus = "Mains".into();
    s.metronome_output_bus = "Phones".into();
    let o = p.edit(&mut s, true, BusEdit::RenameBus(0, "House".into()));
    println!("{o:?}");
    assert_eq!(o.output_renamed, Some(("Mains".into(), "House".into())));
    assert_eq!(s.master_output_bus, "House");
    p.edit(&mut s, true, BusEdit::RenameBus(1, "In-ears".into()));
    assert_eq!(s.metronome_output_bus, "In-ears");
    assert_eq!(
        p.edit(&mut s, false, BusEdit::RenameBus(9, "x".into())),
        BusOutcome::default()
    );

    assert_eq!(
        master_bus_choices(&s, "House"),
        (
            vec![
                "(default: out 1/2)".to_string(),
                "House".into(),
                "In-ears".into()
            ],
            1
        )
    );
    assert_eq!(metronome_bus_choices(&s).1, 2);
    assert_eq!(bus_chosen(&s, 0), "");
    assert_eq!(bus_chosen(&s, 2), "In-ears");
}

#[test]
fn an_absent_channels_name_is_forgotten_once_no_bus_points_at_it() {
    let p = page();
    let mut s = settings_with_devices();
    s.input_channel_names = vec![
        "A".into(),
        "B".into(),
        "C".into(),
        "Gone".into(),
        "Kept".into(),
    ];
    s.input_busses = vec![AudioBus::mono("Old", 4)];
    p.edit(&mut s, false, BusEdit::RenameChannel(0, "Vox".into()));
    println!("{:?}", s.input_channel_names);
    assert_eq!(s.input_channel_names, ["Vox", "B", "C", "", "Kept"]);
    p.edit(&mut s, false, BusEdit::Remove(0));
    assert_eq!(s.input_channel_names, ["Vox", "B", "C"]);
}

#[test]
fn only_bound_busses_are_given_to_the_project() {
    let mut s = settings_with_devices();
    let mut away = AudioBus::mono("Away", 0);
    away.device = "Unplugged".into();
    s.input_busses = vec![
        AudioBus::stereo_pair("Mics", 0, 1),
        away,
        AudioBus::contiguous("Later", -1, 2),
    ];
    s.output_busses = vec![AudioBus::stereo_pair("Mains", 2, 3)];
    let b = zonus_app_core::audio_routing::bus_bindings(&s);
    println!("{b:?}");
    assert_eq!(b.inputs, [("Mics".to_string(), vec![0, 1])]);
    assert_eq!(b.outputs, [("Mains".to_string(), vec![2, 3])]);
}
