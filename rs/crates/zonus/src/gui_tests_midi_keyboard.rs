//! View > MIDI Keyboard (C++ `MidiKeyboardPanel`): the panel shown, a click on a key and a computer
//! key played into the "Virtual Keyboard" source, heard by a track armed and routed to it -- here
//! carried out of a MIDI port, where the note can be read back.

use std::sync::Arc;
use std::time::Instant;

use zonus_app_core::midi_keyboard as mk;
use zonus_io_api::fake::FakeMidiBackend;
use zonus_io_api::{MidiDirection, MidiPortId};

use super::*;
use crate::gui::audio_settings::Io;

/// The notes that left on "Synth" so far, as (status, note) pairs.
fn sent(midi: &FakeMidiBackend) -> Vec<(u8, u8)> {
    (midi.sent().into_iter())
        .filter(|(p, _, _)| *p == MidiPortId("Synth".into()))
        .map(|(_, _, b)| (b[0] & 0xf0, b[1]))
        .collect()
}

#[test]
fn the_keyboard_panel_plays_a_clicked_key_and_a_typed_one_into_an_armed_track() {
    let mut f = Fixture::new();
    let midi = Arc::new(FakeMidiBackend::new(vec![FakeMidiBackend::port(
        "Synth",
        MidiDirection::Output,
    )]));
    f.app.settings_ui.audio.io = Some(Io {
        audio: vec![Arc::new(f.backend.clone())],
        midi: Some(midi.clone()),
    });
    f.app.open_midi_ports(&[], &["Synth".to_string()]);
    f.command(commands::ADD_TRACK);
    let p = &mut f.app.session.project;
    let master = p.master_track();
    let track = (p.tracks().into_iter())
        .find(|t| Some(*t) != master)
        .expect("a track");
    p.set_track_midi_source(track, zonus_engine::live_midi::VIRTUAL_KEYBOARD);
    p.set_track_midi_output(track, "Synth");
    p.set_track_armed(track, true);
    f.with(|a, _| a.adopt_engine()).unwrap();

    f.command(commands::SHOW_MIDI_KEYBOARD);
    f.with(|a, h| a.idle(h.ui(), Instant::now()));
    f.h.frame();
    let keys = (f.app.views[0].1.midi_keyboard.as_ref())
        .expect("the panel is up, not a stand-in")
        .keys();
    assert_eq!(
        f.h.ui.focused(f.h.window),
        Some(keys),
        "the keys take the focus as the panel shows, so typing plays"
    );

    // Middle C (60): 14 white keys above C2 (36), at the width the panel fits them to.
    let r = f.h.ui.rect(keys).unwrap();
    let (key_w, key_h, used) = mk::fit(r.w, r.h);
    let x0 = r.x + (r.w - used).max(0.0) / 2.0;
    let c4 = zonus_ui::Point::new(x0 + 14.5 * key_w, r.y + key_h * 0.85);
    f.h.press(zonus_ui::PointerButton::Primary, c4);
    f.deliver();
    assert_eq!(f.app.keyboard.kb.down(), [60], "middle C is held");
    f.with(|a, h| a.idle(h.ui(), Instant::now()));
    f.h.frame();
    let win = f.h.window;
    super::snapshot_window_into(&mut f, win, "ZONUS_KEYBOARD_SNAPSHOT", "-midi-keyboard");
    f.h.release(zonus_ui::PointerButton::Primary, c4);
    f.deliver();

    // The computer key the keymap binds to the octave's C: octave 4, so 48 + 12 = 60 again.
    let c_key = f
        .app
        .model
        .keymap
        .keys_for_action(
            zonus_app_core::keymap_defaults::MIDI_KEYBOARD,
            zonus_app_core::keymap_defaults::MK_NOTES[0].0,
        )
        .into_iter()
        .next()
        .expect("a key plays C");
    let ch = c_key.description();
    f.h.key_event(zonus_ui::KeyEvent::press(
        zonus_ui::Key::Character(ch.clone()),
        Default::default(),
    ));
    f.deliver();
    assert_eq!(
        f.app.keyboard.kb.down(),
        [f.app.keyboard.kb.octave * 12],
        "{ch} holds its C"
    );
    let mut up = zonus_ui::KeyEvent::press(zonus_ui::Key::Character(ch), Default::default());
    up.state = zonus_ui::KeyState::Released;
    f.h.key_event(up);
    f.deliver();
    assert!(f.app.keyboard.kb.down().is_empty(), "and lets it go");

    let speakers = zonus_io_api::DeviceId("speakers".into());
    let mut got = Vec::new();
    for _ in 0..200 {
        f.backend.pump(&speakers, 1);
        got = sent(&midi);
        if got.len() >= 4 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let c = (f.app.keyboard.kb.octave * 12) as u8;
    assert_eq!(
        got,
        [(0x90, 60), (0x80, 60), (0x90, c), (0x80, c)],
        "the click and the key, on and off, reached the armed track and left on its port"
    );
}

/// The Arpeggiator, a MIDI effect from the bundle, as C++ chains it: a held chord into a track
/// whose chain is the arpeggiator alone comes out of the track's MIDI OUT as a run of single
/// notes -- more note-ons than keys held, walking the chord. Skipped without a built bundle.
#[test]
fn a_held_chord_through_the_arpeggiator_leaves_as_a_run_of_notes() {
    let Some(b) = super::devices::bundle() else {
        println!("SKIPPED: no ZonusDevices.clap");
        return;
    };
    let mut f = Fixture::new();
    f.app.audio.use_device_bundle(&b).expect("the bundle opens");
    let midi = Arc::new(FakeMidiBackend::new(vec![FakeMidiBackend::port(
        "Synth",
        MidiDirection::Output,
    )]));
    f.app.settings_ui.audio.io = Some(Io {
        audio: vec![Arc::new(f.backend.clone())],
        midi: Some(midi.clone()),
    });
    f.app.open_midi_ports(&[], &["Synth".to_string()]);
    f.command(commands::ADD_TRACK);
    let p = &mut f.app.session.project;
    let master = p.master_track();
    let track = (p.tracks().into_iter())
        .find(|t| Some(*t) != master)
        .expect("a track");
    p.set_track_midi_source(track, zonus_engine::live_midi::VIRTUAL_KEYBOARD);
    p.set_track_midi_output(track, "Synth");
    p.set_track_armed(track, true);
    assert!(
        !p.add_effect(track, "arp").is_nil(),
        "the Arpeggiator on it"
    );
    f.with(|a, _| a.adopt_engine()).unwrap();

    let slot = (f.app.audio.handle)
        .virtual_midi_source(zonus_engine::live_midi::VIRTUAL_KEYBOARD)
        .unwrap();
    f.app.audio.transport().play();
    let now = f.app.midi_now_ns();
    for n in [60u8, 64, 67] {
        f.app.audio.handle.inject_midi(slot, now, &[0x90, n, 100]);
    }
    // Two seconds at 120 BPM: four beats, the chord held throughout.
    let speakers = zonus_io_api::DeviceId("speakers".into());
    let block = f.app.audio.config.as_ref().unwrap().max_frames as usize;
    let blocks = (2.0 * f.app.audio.rate()) as usize / block;
    for _ in 0..blocks {
        f.backend.pump(&speakers, 1);
    }
    std::thread::sleep(std::time::Duration::from_millis(50));
    let ons: Vec<u8> = (sent(&midi).into_iter())
        .filter(|(s, _)| *s == 0x90)
        .map(|(_, n)| n)
        .collect();
    let distinct: std::collections::BTreeSet<u8> = ons.iter().copied().collect();
    assert!(
        ons.len() > 3 && distinct.len() >= 2 && ons.windows(2).any(|w| w[0] != w[1]),
        "three keys held, a walk of notes out: {ons:?}"
    );
}

#[test]
fn the_apps_own_midi_sources_are_listed_before_a_key_is_ever_pressed() {
    let mut f = Fixture::new();
    f.app.open_devices_from_settings();
    let names = f.app.audio.handle.midi_source_names().to_vec();
    println!("sources at start: {names:?}");
    for want in [
        zonus_engine::live_midi::VIRTUAL_KEYBOARD,
        zonus_engine::live_midi::CONTROL_SURFACE,
    ] {
        assert!(
            names.iter().any(|n| n == want),
            "{want:?} is a source a track can be routed to, got {names:?}"
        );
    }
}
