//! Keys between the app and a plug-in (CLAP key-forward's codes): a software view's keys out, a
//! device editor's unhandled keys back, each the other's inverse.

use zonus_app_core::keys::{Key, KeyPress, Mods, forwarded_key, key_press_of_forwarded};

#[test]
fn a_key_handed_to_a_plug_in_comes_back_as_the_same_press() {
    for press in [
        KeyPress::new(Key::Space, Mods::NONE),
        KeyPress::new(Key::Char('a'), Mods::COMMAND),
        KeyPress::new(Key::Left, Mods::SHIFT.with(Mods::ALT)),
        KeyPress::new(Key::F(5), Mods::NONE),
        KeyPress::new(Key::Return, Mods::NONE),
    ] {
        let out = forwarded_key(&press, None).expect("a code for it");
        assert_eq!(
            key_press_of_forwarded(&out),
            Some(press),
            "round trip of {press:?} through {out:?}"
        );
    }
}
