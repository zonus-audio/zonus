//! A key press as a shortcut names it: a key and its modifiers. Its text form is in `key_text.rs`.
//!
//! `COMMAND` is the platform's command key: ⌘ on macOS, Ctrl elsewhere.

use crate::key_text;

/// The modifier keys, as flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mods(u8);

impl Mods {
    pub const NONE: Mods = Mods(0);
    pub const SHIFT: Mods = Mods(1);
    pub const CTRL: Mods = Mods(2);
    pub const ALT: Mods = Mods(4);
    pub const COMMAND: Mods = Mods(8);

    pub const fn with(self, other: Mods) -> Mods {
        Mods(self.0 | other.0)
    }
    pub const fn contains(self, other: Mods) -> bool {
        self.0 & other.0 == other.0 && other.0 != 0
    }
}

impl Mods {
    /// The modifiers as a gesture role names them ("shift + command"); empty for none.
    pub fn description(self) -> String {
        key_text::mods_text(self)
    }

    /// The modifiers a text names; None when it names none, or names anything else.
    pub fn from_description(text: &str) -> Option<Mods> {
        key_text::mods_from_text(text)
    }
}

/// A key: a character (stored upper-case) or a named key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Char(char),
    Space,
    Return,
    Escape,
    Backspace,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Delete,
    Insert,
    Tab,
    Play,
    Stop,
    FastForward,
    Rewind,
    /// F1..F35.
    F(u8),
    /// The number pad: '0'..'9', '+', '-', '*', '/', '.', '=', and 's' (separator), 'd' (delete).
    NumPad(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyPress {
    pub key: Key,
    pub mods: Mods,
}

impl KeyPress {
    pub const fn new(key: Key, mods: Mods) -> Self {
        let key = match key {
            Key::Char(c) => Key::Char(c.to_ascii_uppercase()),
            k => k,
        };
        Self { key, mods }
    }

    /// The press as the settings and the keymap page name it ("shift + command + S").
    pub fn description(&self) -> String {
        key_text::press_text(self)
    }

    /// The press a text names; None for anything else.
    pub fn from_description(text: &str) -> Option<KeyPress> {
        key_text::press_from_text(text)
    }
}

/// Modifiers in the bits of CLAP key-forward and a software view's pointer (`zonus::keys::MOD_*`),
/// read physically: COMMAND is ⌘ on macOS and Control elsewhere, as the keymap names it.
pub fn forwarded_mods(m: Mods) -> u32 {
    use zonus_plugin_api::zonus::keys as k;
    let command = if cfg!(target_os = "macos") {
        k::MOD_META
    } else {
        k::MOD_CTRL
    };
    [
        (Mods::SHIFT, k::MOD_SHIFT),
        (Mods::CTRL, k::MOD_CTRL),
        (Mods::ALT, k::MOD_ALT),
        (Mods::COMMAND, command),
    ]
    .into_iter()
    .filter(|(m2, _)| m.contains(*m2))
    .fold(0, |bits, (_, b)| bits | b)
}

/// A key press in the codes of CLAP key-forward (a software view's keys): a character upper-case,
/// or a named key; `text` what it typed. None for a key that has no code there.
pub fn forwarded_key(
    press: &KeyPress,
    text: Option<char>,
) -> Option<zonus_plugin_api::zonus::ForwardedKey> {
    use zonus_plugin_api::zonus::keys as k;
    let key = match press.key {
        Key::Char(c) => c.to_ascii_uppercase() as u32,
        Key::Space => k::SPACE,
        Key::Return => k::RETURN,
        Key::Escape => k::ESCAPE,
        Key::Backspace => k::BACKSPACE,
        Key::Tab => k::TAB,
        Key::Delete => k::DELETE,
        Key::Insert => k::INSERT,
        Key::Left => k::LEFT,
        Key::Right => k::RIGHT,
        Key::Up => k::UP,
        Key::Down => k::DOWN,
        Key::PageUp => k::PAGE_UP,
        Key::PageDown => k::PAGE_DOWN,
        Key::Home => k::HOME,
        Key::End => k::END,
        Key::Play => k::PLAY,
        Key::Stop => k::STOP,
        Key::FastForward => k::FAST_FORWARD,
        Key::Rewind => k::REWIND,
        Key::F(n) if n >= 1 => k::F1 + u32::from(n - 1),
        Key::F(_) | Key::NumPad(_) => return None,
    };
    Some(zonus_plugin_api::zonus::ForwardedKey {
        key,
        modifiers: forwarded_mods(press.mods),
        text: text.map_or(0, |c| c as u32),
    })
}

/// A key a device's editor left alone and handed back (CLAP key-forward's codes), as the keymap
/// names it: the inverse of `forwarded_key`. None for a code the keymap has no name for.
pub fn key_press_of_forwarded(f: &zonus_plugin_api::zonus::ForwardedKey) -> Option<KeyPress> {
    use zonus_plugin_api::zonus::keys as k;
    let key = match f.key {
        k::SPACE => Key::Space,
        k::RETURN => Key::Return,
        k::ESCAPE => Key::Escape,
        k::BACKSPACE => Key::Backspace,
        k::TAB => Key::Tab,
        k::DELETE => Key::Delete,
        k::INSERT => Key::Insert,
        k::LEFT => Key::Left,
        k::RIGHT => Key::Right,
        k::UP => Key::Up,
        k::DOWN => Key::Down,
        k::PAGE_UP => Key::PageUp,
        k::PAGE_DOWN => Key::PageDown,
        k::HOME => Key::Home,
        k::END => Key::End,
        k::PLAY => Key::Play,
        k::STOP => Key::Stop,
        k::FAST_FORWARD => Key::FastForward,
        k::REWIND => Key::Rewind,
        c if (k::F1..k::F1 + 35).contains(&c) => Key::F((c - k::F1 + 1) as u8),
        c if c < k::NAMED => Key::Char(char::from_u32(c)?.to_ascii_uppercase()),
        _ => return None,
    };
    let command = if cfg!(target_os = "macos") {
        k::MOD_META
    } else {
        k::MOD_CTRL
    };
    let mut mods = Mods::NONE;
    for (bit, m) in [
        (k::MOD_SHIFT, Mods::SHIFT),
        (k::MOD_ALT, Mods::ALT),
        (command, Mods::COMMAND),
    ] {
        if f.modifiers & bit != 0 {
            mods = mods.with(m);
        }
    }
    // The literal Control key, a modifier of its own on macOS only.
    if cfg!(target_os = "macos") && f.modifiers & k::MOD_CTRL != 0 {
        mods = mods.with(Mods::CTRL);
    }
    Some(KeyPress::new(key, mods))
}
