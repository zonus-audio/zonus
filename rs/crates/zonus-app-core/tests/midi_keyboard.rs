//! The MIDI keyboard panel's model (C++ `MidiKeyboardPanel`): computer keys and the mouse play the
//! panel's velocity into the virtual source, a held key ends the note it started whatever the
//! octave does, and the labels on the keys come from the keymap.

use zonus_app_core::keymap::KeyMap;
use zonus_app_core::keymap_defaults::{MIDI_KEYBOARD, MK_NOTES};
use zonus_app_core::keys::KeyPress;
use zonus_app_core::midi_keyboard::{KeyMsg, MidiKeyboard, fit, note_action, white_keys};

fn on(note: i32, velocity: i32) -> KeyMsg {
    KeyMsg::On {
        note,
        velocity,
        channel: 1,
    }
}

fn off(note: i32) -> KeyMsg {
    KeyMsg::Off { note, channel: 1 }
}

#[test]
fn the_keys_fit_the_width_within_their_limits_and_their_height_follows() {
    assert_eq!(white_keys(36, 96), 36);
    let (w, h, used) = fit(720.0, 400.0);
    assert_eq!((w, h, used), (20.0, 110.0, 720.0));
    let (w, _, used) = fit(3000.0, 400.0);
    assert_eq!(w, 34.0, "at most 34");
    assert!(used < 3000.0, "the rest is the centring's");
    let (w, h, _) = fit(100.0, 50.0);
    assert_eq!(
        (w, h),
        (14.0, 50.0),
        "at least 14; never taller than there is"
    );
}

#[test]
fn a_computer_key_plays_the_panels_velocity_and_ignores_its_repeats() {
    let mut k = MidiKeyboard::default();
    k.set_velocity(90.4);
    assert_eq!(
        k.key_down(0),
        Some(on(48, 90)),
        "the keys' octave 4 is 48 (12 x octave + offset), not middle C"
    );
    assert_eq!(k.key_down(0), None, "a repeat");
    assert_eq!(k.down(), [48]);
    assert_eq!(k.key_up(0), Some(off(48)));
    assert_eq!(k.key_up(0), None);
    assert_eq!(on(60, 100).bytes(), [0x90, 60, 100]);
    assert_eq!(off(60).bytes(), [0x80, 60, 0]);
}

#[test]
fn a_held_key_ends_its_own_note_after_an_octave_shift() {
    let mut k = MidiKeyboard::default();
    assert_eq!(k.key_down(4), Some(on(52, 100)));
    k.shift_octave(1);
    assert_eq!(k.octave_text(), "Octave 5");
    assert_eq!(k.key_up(4), Some(off(52)), "it ends what it started");
    assert_eq!(
        k.key_down(4),
        Some(on(64, 100)),
        "pressed again: the new octave"
    );
    k.shift_octave(20);
    assert_eq!(k.octave, 9);
    k.shift_octave(-20);
    assert_eq!(k.octave, 0);
}

#[test]
fn the_mouse_glides_and_two_holders_of_one_note_sound_it_once() {
    let mut k = MidiKeyboard::default();
    assert_eq!(k.mouse_on(60), [on(60, 100)]);
    assert!(k.mouse_on(60).is_empty(), "still on it");
    assert_eq!(k.mouse_on(62), [off(60), on(62, 100)], "a glide");
    // C4 from the keys while the mouse holds D4, then the mouse onto C4 too.
    k.shift_octave(1);
    assert_eq!(k.key_down(0), Some(on(60, 100)));
    assert_eq!(k.mouse_on(60), [off(62)], "60 sounds already");
    assert_eq!(k.mouse_off(), None, "the key still holds 60");
    assert_eq!(k.release_all(), [off(60)]);
    assert!(k.down().is_empty());
}

#[test]
fn the_labels_are_the_keymaps_keys_at_the_octave() {
    let mut map = KeyMap::app_defaults();
    let k = MidiKeyboard::default();
    let labels = k.labels(&map);
    assert_eq!(labels.len(), MK_NOTES.len());
    assert!(labels.contains(&(48, "a".into())), "{labels:?}");
    assert!(labels.contains(&(49, "w".into())));
    assert!(labels.contains(&(52 + 12, ";".into())), "the next E");
    // Rebound: the label moves.
    let a = KeyPress::from_description("A").unwrap();
    map.remove_action(MIDI_KEYBOARD, MK_NOTES[0].0, &a);
    map.add_action(
        MIDI_KEYBOARD,
        MK_NOTES[0].0,
        KeyPress::from_description("Q").unwrap(),
    );
    assert!(k.labels(&map).contains(&(48, "q".into())));
    assert_eq!(note_action("midiKeyboard.play16"), Some(16));
    assert_eq!(note_action("midiKeyboard.octaveUp"), None);
}
