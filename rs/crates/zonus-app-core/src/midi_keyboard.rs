//! The MIDI keyboard panel without its keys' drawing (C++ `src/app/MidiKeyboardPanel.cpp`): the
//! velocity and the channel it plays at, the octave the computer keys start from, which notes are
//! held and by what, and the messages it sends into the engine's "Virtual Keyboard" source -- a
//! source like any other, heard by a track that is armed and routed to it.
//!
//! The computer keys are the keymap's (`keymap_defaults::MK_NOTES`): an action names an offset from
//! the octave's C. A key keeps the note it started, so an octave shift while it is held still ends
//! the note that sounds.

use std::collections::BTreeMap;

use crate::keymap::KeyMap;
use crate::keymap_defaults::{MIDI_KEYBOARD, MK_NOTES};

/// The range shown, C2..C7: three octaves either side of middle C (C4 = 60).
pub const LOWEST: i32 = 36;
pub const HIGHEST: i32 = 96;
/// A white key fills the width within these; below, the labels stop fitting, above, a wide panel
/// gives a few enormous keys.
pub const MIN_KEY_W: f32 = 14.0;
pub const MAX_KEY_W: f32 = 34.0;
/// A key's length to its width, a real piano's.
pub const KEY_ASPECT: f32 = 5.5;
/// How long the lamp stays lit after a send, the track indicator's hold.
pub const LAMP_HOLD_MS: u64 = 200;

pub const VELOCITY_LABEL: &str = "Velocity";
pub const HINT: &str =
    "Plays into the \"Virtual Keyboard\" source - a track must be ARMED to hear it";
pub const OCTAVE_DOWN_LABEL: &str = "Z  -";
pub const OCTAVE_UP_LABEL: &str = "X  +";

pub fn is_black(note: i32) -> bool {
    matches!(note.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

/// The white keys in `lo..=hi`.
pub fn white_keys(lo: i32, hi: i32) -> usize {
    (lo..=hi).filter(|&n| !is_black(n)).count()
}

/// The keys' width and height for an area: the width fitted within the limits, the height following
/// from it (never more than there is), and the width they take.
pub fn fit(width: f32, height: f32) -> (f32, f32, f32) {
    let whites = white_keys(LOWEST, HIGHEST) as f32;
    let key_w = (width / whites).clamp(MIN_KEY_W, MAX_KEY_W);
    let h = (key_w * KEY_ASPECT).round().min(height.max(0.0));
    (key_w, h, (key_w * whites).ceil())
}

/// A message for the virtual source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyMsg {
    On {
        note: i32,
        velocity: i32,
        channel: i32,
    },
    Off {
        note: i32,
        channel: i32,
    },
}

impl KeyMsg {
    /// The MIDI bytes: a note-off is 0x80 at velocity 0.
    pub fn bytes(&self) -> [u8; 3] {
        let ch = |c: i32| (c.clamp(1, 16) - 1) as u8;
        match *self {
            KeyMsg::On {
                note,
                velocity,
                channel,
            } => [0x90 | ch(channel), note as u8, velocity.clamp(1, 127) as u8],
            KeyMsg::Off { note, channel } => [0x80 | ch(channel), note as u8, 0],
        }
    }
}

/// What holds a note.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Holder {
    Mouse,
    /// A computer key, by its offset.
    Key(i32),
}

#[derive(Clone, Debug)]
pub struct MidiKeyboard {
    /// The panel's own velocity: a click has none that means anything.
    pub velocity: i32,
    pub channel: i32,
    /// The octave the computer keys' C is in, 0..=9.
    pub octave: i32,
    held: BTreeMap<Holder, i32>,
}

impl Default for MidiKeyboard {
    fn default() -> Self {
        Self {
            velocity: 100,
            channel: 1,
            octave: 4,
            held: BTreeMap::new(),
        }
    }
}

impl MidiKeyboard {
    /// The note-on for `note`, unless something holds it already (a second holder adds nothing).
    fn hold(&mut self, by: Holder, note: i32) -> Option<KeyMsg> {
        if !(0..=127).contains(&note) || self.held.contains_key(&by) {
            return None;
        }
        let sounding = self.held.values().any(|&n| n == note);
        self.held.insert(by, note);
        (!sounding).then_some(KeyMsg::On {
            note,
            velocity: self.velocity.clamp(1, 127),
            channel: self.channel,
        })
    }

    /// The note-off for what `by` held, once nothing else holds it.
    fn let_go(&mut self, by: Holder) -> Option<KeyMsg> {
        let note = self.held.remove(&by)?;
        let still = self.held.values().any(|&n| n == note);
        (!still).then_some(KeyMsg::Off {
            note,
            channel: self.channel,
        })
    }

    /// Computer key `offset` pressed; None for its repeats.
    pub fn key_down(&mut self, offset: i32) -> Option<KeyMsg> {
        self.hold(Holder::Key(offset), self.octave * 12 + offset)
    }

    pub fn key_up(&mut self, offset: i32) -> Option<KeyMsg> {
        self.let_go(Holder::Key(offset))
    }

    /// The mouse on `note` (a press, or a glide onto it): what it held let go first.
    pub fn mouse_on(&mut self, note: i32) -> Vec<KeyMsg> {
        if self.held.get(&Holder::Mouse) == Some(&note) {
            return Vec::new();
        }
        let mut out: Vec<KeyMsg> = self.let_go(Holder::Mouse).into_iter().collect();
        out.extend(self.hold(Holder::Mouse, note));
        out
    }

    pub fn mouse_off(&mut self) -> Option<KeyMsg> {
        self.let_go(Holder::Mouse)
    }

    /// Everything let go: the panel hidden, or its focus lost with keys down.
    pub fn release_all(&mut self) -> Vec<KeyMsg> {
        let holders: Vec<Holder> = self.held.keys().copied().collect();
        holders.into_iter().filter_map(|h| self.let_go(h)).collect()
    }

    /// The notes drawn down.
    pub fn down(&self) -> Vec<i32> {
        let mut v: Vec<i32> = self.held.values().copied().collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Moves the computer keys' octave; the held notes keep sounding until their keys come up.
    pub fn shift_octave(&mut self, delta: i32) {
        self.octave = (self.octave + delta).clamp(0, 9);
    }

    pub fn octave_text(&self) -> String {
        format!("Octave {}", self.octave)
    }

    pub fn set_velocity(&mut self, v: f64) {
        self.velocity = (v.round() as i32).clamp(1, 127);
    }

    /// The character printed on each key the computer keyboard plays, from the keymap (a key
    /// rebound is a label moved), at the octave now.
    pub fn labels(&self, keymap: &KeyMap) -> Vec<(i32, String)> {
        MK_NOTES
            .iter()
            .filter_map(|&(id, offset)| {
                let k = keymap
                    .keys_for_action(MIDI_KEYBOARD, id)
                    .into_iter()
                    .next()?;
                let label = k.description().to_lowercase();
                Some((self.octave * 12 + offset, label))
            })
            .filter(|(n, _)| (LOWEST..=HIGHEST).contains(n))
            .collect()
    }
}

/// The offset a note action plays, or None for another action.
pub fn note_action(id: &str) -> Option<i32> {
    MK_NOTES.iter().find(|(a, _)| *a == id).map(|&(_, o)| o)
}
