//! Settings > MIDI Control and the control surface behind it (lane I): a mapping learned from a
//! controller, pointed at a track's volume, and the fader then moving the track live and becoming
//! one undo step after its pause.

use std::sync::Arc;
use std::time::{Duration, Instant};

use zonus_io_api::fake::FakeMidiBackend;
use zonus_io_api::{MidiDirection, MidiPortId};
use zonus_model::control_surface::{AddressKind, TargetKind};

use super::*;
use crate::gui::audio_settings::Io;

fn desk() -> (Fixture, Arc<FakeMidiBackend>) {
    let mut f = Fixture::new();
    let midi = Arc::new(FakeMidiBackend::new(vec![FakeMidiBackend::port(
        "Desk",
        MidiDirection::Input,
    )]));
    f.app.settings_ui.audio.io = Some(Io {
        audio: vec![Arc::new(f.backend.clone())],
        midi: Some(midi.clone()),
    });
    f.app.open_midi_ports(&["Desk".to_string()], &[]);
    (f, midi)
}

/// What the desk sent reaches the app (the shell drains the queue when the loop wakes).
fn send(f: &mut Fixture, midi: &FakeMidiBackend, bytes: &[u8], now: Instant) {
    midi.inject(&MidiPortId("Desk".into()), 0, bytes);
    f.with(|a, h| a.pump_control_surface(h, now));
    f.h.frame();
}

fn click_shown(f: &mut Fixture, win: WindowKey, role: Role, label: &str) {
    let node =
        f.h.access()
            .all(role)
            .into_iter()
            .filter(|n| n.label() == Some(label))
            .find(|n| f.h.ui.hit_test(win, n.centre()) == Some(n.widget()))
            .unwrap_or_else(|| panic!("no {role:?} {label:?} shown"));
    f.h.click(node.centre());
    f.deliver();
}

#[test]
fn a_learned_fader_moves_a_track_live_and_commits_once() {
    let (mut f, midi) = desk();
    f.command(commands::ADD_TRACK);
    let master = f.app.session.project.master_track();
    let track = f
        .app
        .session
        .project
        .tracks()
        .into_iter()
        .find(|t| Some(*t) != master)
        .expect("a track");

    assert!(f.key("Cmd+,"));
    let win = f.app.settings_ui.window().expect("Settings");
    f.h.set_window(win);
    f.h.frame();
    f.h.click_on(Role::Tab, Some("MIDI Control"));
    f.deliver();
    f.h.frame();
    click_shown(&mut f, win, Role::Button, "Add");

    let t0 = Instant::now();
    send(&mut f, &midi, &[0xB0, 7, 64], t0);
    let map = f.app.settings_ui.surface.host.map().clone();
    println!("learned {:?} on {:?}", map.mappings, map.device);
    assert_eq!(map.mappings.len(), 1);
    assert_eq!(map.mappings[0].address.kind, AddressKind::Controller);
    assert_eq!(map.mappings[0].address.number, 7);
    assert_eq!(
        map.device, "Desk",
        "the first thing learned names the surface"
    );

    click_shown(&mut f, win, Role::ComboBox, "Target");
    f.h.click_on(Role::MenuItemCheckBox, Some("Track volume"));
    f.deliver();
    assert_eq!(
        f.app.settings_ui.surface.host.map().mappings[0].target.kind,
        TargetKind::TrackGain
    );
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-midi-control");

    let before = f.app.session.project.track_gain(track);
    send(&mut f, &midi, &[0xB0, 7, 20], t0);
    send(
        &mut f,
        &midi,
        &[0xB0, 7, 30],
        t0 + Duration::from_millis(50),
    );
    let live = f.app.audio.handle.track_params(track).unwrap().gain();
    println!("gain before {before}, live {live}");
    assert!(live < before, "the fader moves the track at once");
    assert_eq!(
        f.app.session.project.track_gain(track),
        before,
        "not committed while it moves"
    );

    f.with(|a, h| a.pump_control_surface(h, t0 + Duration::from_millis(500)));
    let committed = f.app.session.project.track_gain(track);
    println!("committed {committed}");
    assert!(
        (committed - live).abs() < 1e-6,
        "one undo step with the last value"
    );
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.track_gain(track),
        before,
        "one undo takes the sweep back"
    );

    // A fader still on its pause when the app quits is written first (C++ flushes it as the host
    // goes), not lost.
    send(&mut f, &midi, &[0xB0, 7, 40], t0 + Duration::from_secs(2));
    let moved = f.app.audio.handle.track_params(track).unwrap().gain();
    assert_eq!(
        f.app.session.project.track_gain(track),
        before,
        "still on its pause"
    );
    f.s.answers.push_back(Some(1)); // the unsaved-changes question: Don't Save
    f.with(|a, h| a.quit(h));
    println!(
        "written at quit {}",
        f.app.session.project.track_gain(track)
    );
    assert!((f.app.session.project.track_gain(track) - moved).abs() < 1e-6);
    assert!(f.s.exited);

    let row =
        f.h.access()
            .all(Role::ListBoxOption)
            .into_iter()
            .find(|n| n.label().is_some_and(|l| l.contains("CC 7")))
            .expect("the row");
    f.h.click(row.centre());
    f.deliver();
    click_shown(&mut f, win, Role::Button, "Remove");
    assert!(f.app.settings_ui.surface.host.map().mappings.is_empty());
}

/// C++ "a lane written by a hardware knob" (the 0.9 answer to CC -> a device parameter): the
/// envelope's menu says which controller writes it, and armed to Touch, a turn of that knob while
/// the transport rolls is recorded by the frame's pump and committed by the stop.
#[test]
fn an_envelope_written_by_a_knob_records_its_turn() {
    use zonus_app_core::header_menu as hm;
    use zonus_model::schema::key;
    let (mut f, midi) = desk();
    f.command(commands::ADD_TRACK);
    let p = &mut f.app.session.project;
    let master = p.master_track();
    let track = (p.tracks().into_iter())
        .find(|t| Some(*t) != master)
        .expect("a track");
    p.set_track_midi_source(track, "Desk");
    let lane = p.add_automation_lane(track, key::PAN);
    f.with(|a, _| a.adopt_engine()).unwrap();

    let choose = |f: &mut Fixture, id: u32| {
        f.app.header_menu_target = Some(super::header_menus::HeaderMenuTarget::Envelope(lane));
        f.with(|a, h| a.header_menu(h.ui(), id));
    };
    let menu = hm::envelope_menu(&f.app.session.project, lane);
    assert!(
        menu.iter().any(
            |r| matches!(r, zonus_app_core::menu_rows::MenuRow::Submenu { title, .. }
            if title == "Written by MIDI CC")
        ),
        "the menu offers a controller to write it"
    );
    choose(&mut f, hm::LANE_SOURCE_CC + 74);
    choose(&mut f, hm::LANE_MODE + 1);
    let p = &f.app.session.project;
    assert_eq!(
        (p.automation_source_cc(lane), p.automation_mode(lane).name()),
        (74, "Touch"),
        "written by CC 74, armed to Touch"
    );

    let speakers = zonus_io_api::DeviceId("speakers".into());
    f.app.audio.transport().play();
    let now = Instant::now();
    // A frame's pump after each block, as the app's loop runs it.
    let roll = |f: &mut Fixture, blocks: usize| {
        for _ in 0..blocks {
            f.backend.pump(&speakers, 1);
            f.with(|a, h| a.pump_automation_writes(h.ui()));
        }
    };
    roll(&mut f, 4);
    assert!(
        !f.app.session.project.is_writing_automation(lane),
        "nothing written while the knob is still"
    );
    send(&mut f, &midi, &[0xb0, 74, 127], now);
    roll(&mut f, 4);
    assert!(
        f.app.session.project.is_writing_automation(lane),
        "a turn of the knob opened a pass"
    );
    f.app.audio.transport().stop();
    roll(&mut f, 1);
    let points = f.app.session.project.automation_points(lane);
    assert!(
        f.app.session.project.open_write_lanes().is_empty() && !points.is_empty(),
        "the stop committed it: {} points",
        points.len()
    );
    // Touch lets go back to the curve as it was, so the turn is a peak, not the last point.
    let peak = points.iter().map(|p| p.value).fold(f64::MIN, f64::max);
    assert!(peak > 0.9, "hard right, as the knob was turned: {peak}");
}

/// CC -> a device parameter, through the app: the Envelopes menu offers the running device's own
/// parameters, the envelope made there is the DEVICE's, and a knob named as its writer records
/// into it. Skipped without a built bundle.
#[test]
fn a_knob_writes_a_running_devices_parameter_envelope() {
    use zonus_app_core::header_menu as hm;
    let Some(b) = super::devices::bundle() else {
        println!("SKIPPED: no ZonusDevices.clap");
        return;
    };
    let (mut f, midi) = desk();
    f.app.audio.use_device_bundle(&b).expect("the bundle opens");
    f.command(commands::ADD_TRACK);
    let p = &mut f.app.session.project;
    let master = p.master_track();
    let track = (p.tracks().into_iter())
        .find(|t| Some(*t) != master)
        .expect("a track");
    p.set_track_midi_source(track, "Desk");
    let gain = p.add_effect(track, "gain");
    assert!(!gain.is_nil(), "a Gain on it");
    f.with(|a, _| a.adopt_engine()).unwrap();

    let devices = f.app.device_envelopes(track);
    let dev = devices
        .iter()
        .find(|d| d.device == gain)
        .expect("the device offered");
    let k = (dev.params.iter())
        .position(|(_, name)| name == "Gain")
        .unwrap_or_else(|| panic!("its Gain parameter offered: {:?}", dev.params));
    let param = dev.params[k].0.clone();
    f.app.header_menu_target = Some(super::header_menus::HeaderMenuTarget::Track(track));
    f.with(|a, h| a.header_menu(h.ui(), hm::ENVELOPE_DEVICE + 1 + k as u32));
    let key = zonus_model::schema::param_key(&param);
    let lane = f.app.session.project.find_automation_lane(gain, &key);
    assert!(
        !lane.is_nil(),
        "the envelope is the device's, keyed on {key}"
    );
    let seed = f.app.session.project.automation_points(lane)[0].value;

    for id in [hm::LANE_SOURCE_CC + 7, hm::LANE_MODE + 1] {
        f.app.header_menu_target = Some(super::header_menus::HeaderMenuTarget::Envelope(lane));
        f.with(|a, h| a.header_menu(h.ui(), id));
    }
    assert_eq!(f.app.session.project.automation_source_cc(lane), 7);

    let speakers = zonus_io_api::DeviceId("speakers".into());
    let roll = |f: &mut Fixture, blocks: usize| {
        for _ in 0..blocks {
            f.backend.pump(&speakers, 1);
            f.with(|a, h| a.pump_automation_writes(h.ui()));
        }
    };
    f.app.audio.transport().play();
    roll(&mut f, 4);
    send(&mut f, &midi, &[0xb0, 7, 0], Instant::now());
    roll(&mut f, 4);
    f.app.audio.transport().stop();
    roll(&mut f, 1);
    let points = f.app.session.project.automation_points(lane);
    let low = points.iter().map(|p| p.value).fold(f64::MAX, f64::min);
    assert!(
        points.len() > 1 && low < seed,
        "the knob at its bottom written into the parameter's envelope: from {seed}, {} points, \
         lowest {low}",
        points.len()
    );
}

/// What an envelope's header block says of the controller lane `lane`.
fn lane_word(f: &Fixture, lane: zonus_box::Uuid) -> String {
    let (_, blocks) = f
        .app
        .arrangement
        .envelopes(&f.app.session.project, &f.app.view);
    let name = zonus_app_core::arrangement_envelopes::display_name(&f.app.session.project, lane);
    blocks
        .iter()
        .find(|h| h.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no block {name:?} among {:?}",
                blocks.iter().map(|h| &h.name).collect::<Vec<_>>()
            )
        })
        .mode
        .clone()
}

#[test]
fn a_controller_lane_says_no_midi_out_for_a_port_that_is_not_open_here_until_it_appears() {
    let mut f = Fixture::new();
    let midi = Arc::new(FakeMidiBackend::new(Vec::new()));
    f.app.settings_ui.audio.io = Some(Io {
        audio: vec![Arc::new(f.backend.clone())],
        midi: Some(midi.clone()),
    });
    f.app.open_midi_ports(&[], &[]);
    f.command(commands::ADD_TRACK);
    let p = &mut f.app.session.project;
    let master = p.master_track();
    let track = (p.tracks().into_iter())
        .find(|t| Some(*t) != master)
        .expect("a track");
    let lane = p.add_automation_lane(track, &zonus_model::automation_target::cc_key(74));
    f.with(|a, _| a.adopt_engine()).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();

    let word = |f: &Fixture| lane_word(f, lane);
    assert_eq!(word(&f), "NO MIDI OUT", "no port named");

    // Named, but not plugged in: the project says it, the lane keeps saying so.
    f.app.session.project.set_track_midi_output(track, "Synth");
    f.with(|a, _| a.adopt_engine()).unwrap();
    assert_eq!(
        (word(&f), f.app.session.project.open_midi_outputs()),
        ("NO MIDI OUT".to_string(), Vec::<String>::new()),
        "Synth named, no port open"
    );

    // Plugged in and opened, as a rescan then does: the destination resolves.
    midi.plug(FakeMidiBackend::port("Synth", MidiDirection::Output));
    f.app.open_midi_ports(&[], &["Synth".to_string()]);
    assert_eq!(
        (word(&f), f.app.session.project.open_midi_outputs()),
        (String::new(), vec!["Synth".to_string()]),
        "Synth plugged in and open"
    );

    // Unplugged: a rescan lists the ports still there (none), and opens those -- it is gone.
    midi.unplug(&MidiPortId("Synth".into()));
    f.app.open_midi_ports(&[], &[]);
    assert_eq!(
        (word(&f), f.app.session.project.open_midi_outputs()),
        ("NO MIDI OUT".to_string(), Vec::<String>::new()),
        "Synth unplugged"
    );
}
