//! A keyboard shortcut as text in a settings file, such as `command + shift + S`.

use crate::keys::{Key, KeyPress, Mods};

/// The modifiers in writing order: the written name, then the other names accepted.
const MODS: [(Mods, &[&str]); 4] = [
    (Mods::CTRL, &["ctrl", "control", "ctl"]),
    (Mods::SHIFT, &["shift", "shft"]),
    (Mods::ALT, &["option", "alt"]),
    (Mods::COMMAND, &["command", "cmd"]),
];

const NAMED: [(Key, &str); 19] = [
    (Key::Space, "spacebar"),
    (Key::Return, "return"),
    (Key::Escape, "escape"),
    (Key::Backspace, "backspace"),
    (Key::Left, "cursor left"),
    (Key::Right, "cursor right"),
    (Key::Up, "cursor up"),
    (Key::Down, "cursor down"),
    (Key::PageUp, "page up"),
    (Key::PageDown, "page down"),
    (Key::Home, "home"),
    (Key::End, "end"),
    (Key::Delete, "delete"),
    (Key::Insert, "insert"),
    (Key::Tab, "tab"),
    (Key::Play, "play"),
    (Key::Stop, "stop"),
    (Key::FastForward, "fast forward"),
    (Key::Rewind, "rewind"),
];

const LAST_FUNCTION_KEY: u8 = 35;

/// The modifiers that are set, as `ctrl + shift + option + command`; empty for none.
pub fn mods_text(m: Mods) -> String {
    let set: Vec<&str> = MODS
        .iter()
        .filter(|(flag, _)| m.contains(*flag))
        .map(|(_, names)| names[0])
        .collect();
    set.join(" + ")
}

/// Reads modifiers in any order; `None` when the text names none or anything else.
pub fn mods_from_text(text: &str) -> Option<Mods> {
    text.split('+').try_fold(Mods::NONE, |mods, part| {
        let part = trim(part);
        MODS.iter()
            .find(|(_, names)| names.iter().any(|n| n.eq_ignore_ascii_case(part)))
            .map(|(flag, _)| mods.with(*flag))
    })
}

pub fn press_text(p: &KeyPress) -> String {
    let key = key_text(p.key);
    if p.mods == Mods::NONE {
        key
    } else {
        format!("{} + {key}", mods_text(p.mods))
    }
}

/// Reads what [`press_text`] writes, and the looser spellings of older files.
pub fn press_from_text(text: &str) -> Option<KeyPress> {
    let (mods, key) = split_key(trim(text))?;
    let mods = match mods {
        Some(mods) => mods_from_text(mods)?,
        None => Mods::NONE,
    };
    Some(KeyPress::new(key_from_text(key)?, mods))
}

/// Only the space itself: other white space, such as a no-break space, can be a key.
fn trim(text: &str) -> &str {
    text.trim_matches(' ')
}

/// Splits trimmed text into the modifiers, if any, and the key. A `+` at the end belongs to the key,
/// as the key itself or as the one of the number pad.
fn split_key(text: &str) -> Option<(Option<&str>, &str)> {
    let Some(before) = text.strip_suffix('+') else {
        return Some(match text.rsplit_once('+') {
            Some((mods, key)) => (Some(mods), trim(key)),
            None => (None, text),
        });
    };
    let before = trim(before);
    if before.is_empty() {
        return Some((None, "+"));
    }
    if let Some(mods) = before.strip_suffix('+') {
        return Some((Some(mods), "+"));
    }
    let (mods, last) = match before.rsplit_once('+') {
        Some((mods, last)) => (Some(mods), trim(last)),
        None => (None, before),
    };
    last.eq_ignore_ascii_case("numpad")
        .then_some((mods, "numpad +"))
}

fn key_text(key: Key) -> String {
    match key {
        Key::Char(' ') => key_text(Key::Space),
        // The same upper case as `KeyPress::new`, so that reading gives the same key back.
        Key::Char(c) => c.to_ascii_uppercase().to_string(),
        Key::F(n) => format!("F{n}"),
        Key::NumPad('s') => "numpad separator".into(),
        Key::NumPad('d') => "numpad delete".into(),
        Key::NumPad(c) => format!("numpad {c}"),
        named => NAMED
            .iter()
            .find(|(key, _)| *key == named)
            .map(|(_, name)| (*name).to_string())
            .unwrap_or_default(),
    }
}

fn key_from_text(text: &str) -> Option<Key> {
    if let Some(c) = single_char(text) {
        return Some(Key::Char(c));
    }
    let text = text.to_ascii_lowercase();
    if let Some((key, _)) = NAMED.iter().find(|(_, name)| *name == text) {
        return Some(*key);
    }
    if let Some(key) = text.strip_prefix("numpad ") {
        return numpad_from_text(trim(key));
    }
    let digits = text.strip_prefix('f')?;
    (1..=LAST_FUNCTION_KEY)
        .find(|n| n.to_string() == digits)
        .map(Key::F)
}

fn numpad_from_text(text: &str) -> Option<Key> {
    match text {
        "separator" => Some(Key::NumPad('s')),
        "delete" => Some(Key::NumPad('d')),
        _ => single_char(text)
            .filter(|c| c.is_ascii_digit() || "+-*/.=".contains(*c))
            .map(Key::NumPad),
    }
}

fn single_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: Mods = Mods::COMMAND;

    fn all_mods() -> Vec<Mods> {
        (0..16)
            .map(|bits| {
                MODS.iter()
                    .enumerate()
                    .filter(|(i, _)| bits & (1 << i) != 0)
                    .fold(Mods::NONE, |m, (_, (flag, _))| m.with(*flag))
            })
            .collect()
    }

    #[test]
    fn writes_modifiers_in_order() {
        let all = CMD.with(Mods::ALT).with(Mods::SHIFT).with(Mods::CTRL);
        assert_eq!(mods_text(all), "ctrl + shift + option + command");
        assert_eq!(mods_text(CMD.with(Mods::SHIFT)), "shift + command");
        assert_eq!(mods_text(Mods::NONE), "");
    }

    #[test]
    fn reads_modifiers() {
        for m in all_mods().into_iter().filter(|m| *m != Mods::NONE) {
            assert_eq!(mods_from_text(&mods_text(m)), Some(m));
        }
        for (text, m) in [
            ("control", Mods::CTRL),
            ("ctl", Mods::CTRL),
            ("shft", Mods::SHIFT),
            ("ALT", Mods::ALT),
            (" Cmd+shift ", CMD.with(Mods::SHIFT)),
        ] {
            assert_eq!(mods_from_text(text), Some(m), "{text}");
        }
        for text in ["", " ", "+", "command +", "S", "command + S", "ctrl shift"] {
            assert_eq!(mods_from_text(text), None, "{text}");
        }
    }

    #[test]
    fn reads_and_writes_the_known_spellings() {
        let none = Mods::NONE;
        for (text, key, mods) in [
            ("shift + command + S", Key::Char('S'), CMD.with(Mods::SHIFT)),
            ("shift + command + ,", Key::Char(','), CMD.with(Mods::SHIFT)),
            ("command + -", Key::Char('-'), CMD),
            ("command + =", Key::Char('='), CMD),
            ("command + +", Key::Char('+'), CMD),
            ("+", Key::Char('+'), none),
            ("/", Key::Char('/'), none),
            (
                "ctrl + option + F12",
                Key::F(12),
                Mods::CTRL.with(Mods::ALT),
            ),
            ("option + cursor left", Key::Left, Mods::ALT),
            ("cursor right", Key::Right, none),
            ("cursor up", Key::Up, none),
            ("cursor down", Key::Down, none),
            ("spacebar", Key::Space, none),
            ("return", Key::Return, none),
            ("escape", Key::Escape, none),
            ("backspace", Key::Backspace, none),
            ("page up", Key::PageUp, none),
            ("page down", Key::PageDown, none),
            ("home", Key::Home, none),
            ("end", Key::End, none),
            ("delete", Key::Delete, none),
            ("insert", Key::Insert, none),
            ("tab", Key::Tab, none),
            ("play", Key::Play, none),
            ("stop", Key::Stop, none),
            ("fast forward", Key::FastForward, none),
            ("rewind", Key::Rewind, none),
            ("F1", Key::F(1), none),
            ("F35", Key::F(35), none),
            ("numpad 0", Key::NumPad('0'), none),
            ("numpad +", Key::NumPad('+'), none),
            ("command + numpad +", Key::NumPad('+'), CMD),
            ("numpad separator", Key::NumPad('s'), none),
            ("numpad delete", Key::NumPad('d'), none),
        ] {
            let press = KeyPress::new(key, mods);
            assert_eq!(press_from_text(text), Some(press), "{text}");
            assert_eq!(press_text(&press), text);
        }
    }

    #[test]
    fn reads_loosely() {
        let press = |key, mods| Some(KeyPress::new(key, mods));
        let shift_cmd = CMD.with(Mods::SHIFT);
        for (text, expected) in [
            ("command + shift + S", press(Key::Char('S'), shift_cmd)),
            ("  CMD+shft+s ", press(Key::Char('S'), shift_cmd)),
            ("cmd++", press(Key::Char('+'), CMD)),
            ("Command + Page Up", press(Key::PageUp, CMD)),
            ("alt + f5", press(Key::F(5), Mods::ALT)),
            (
                "Control + NUMPAD Delete",
                press(Key::NumPad('d'), Mods::CTRL),
            ),
        ] {
            assert_eq!(press_from_text(text), expected, "{text}");
        }
    }

    #[test]
    fn refuses_what_is_no_shortcut() {
        for text in [
            "",
            "  ",
            "command",
            "command +",
            "+ S",
            "++",
            "S + command",
            "A + B",
            "hyper + S",
            "command + + S",
            "F0",
            "F36",
            "F05",
            "FF",
            "F256",
            "numpad",
            "numpad x",
            "numpad 10",
            "numpad s",
            "numpad + 1",
            "numpad + +",
            "cursor",
            "cursorleft",
            "command S",
            "SS",
        ] {
            assert_eq!(press_from_text(text), None, "{text}");
        }
    }

    #[test]
    fn every_press_survives() {
        let mut keys: Vec<Key> = NAMED.iter().map(|(key, _)| *key).collect();
        keys.extend((1..=LAST_FUNCTION_KEY).map(Key::F));
        keys.extend("0123456789+-*/.=sd".chars().map(Key::NumPad));
        keys.extend(('!'..='\u{5ff}').map(Key::Char));
        keys.extend(['\t', '\n', '漢', '🎹'].map(Key::Char));
        for mods in all_mods() {
            for key in &keys {
                let press = KeyPress::new(*key, mods);
                let text = press_text(&press);
                assert_eq!(press_from_text(&text), Some(press), "{text}");
            }
        }
    }

    #[test]
    fn a_space_character_is_the_spacebar() {
        let press = KeyPress::new(Key::Char(' '), Mods::NONE);
        assert_eq!(press_text(&press), "spacebar");
    }
}
