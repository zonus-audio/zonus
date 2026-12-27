//! The app's types in the toolkit's terms and back: the dock tree, a key press as a shortcut.

use zonus_app_core::dock_layout::{DockNode, Orientation};
use zonus_app_core::dock_manager::DropZone;
use zonus_app_core::keys::{Key as AppKey, KeyPress, Mods};
use zonus_ui::{Axis, Key, NamedKey, Shortcut};

pub fn ui_tree(node: &DockNode) -> zonus_ui::DockNode {
    match node {
        DockNode::Split {
            orientation,
            children,
            ratios,
        } => zonus_ui::DockNode::Split {
            axis: match orientation {
                Orientation::Horizontal => Axis::Horizontal,
                Orientation::Vertical => Axis::Vertical,
            },
            children: children.iter().map(ui_tree).collect(),
            ratios: ratios.iter().map(|r| *r as f32).collect(),
        },
        DockNode::Tabs { panels, active } => zonus_ui::DockNode::Tabs {
            panels: panels.clone(),
            active: (*active).max(0) as usize,
        },
    }
}

pub fn drop_zone(z: zonus_ui::DropZone) -> DropZone {
    match z {
        zonus_ui::DropZone::Centre => DropZone::Centre,
        zonus_ui::DropZone::Left => DropZone::Left,
        zonus_ui::DropZone::Right => DropZone::Right,
        zonus_ui::DropZone::Top => DropZone::Top,
        zonus_ui::DropZone::Bottom => DropZone::Bottom,
    }
}

/// A key press as the user reads it, the platform's way ("Ctrl+Shift+Z", "⇧⌘Z"); a key the toolkit
/// has no name for (the media keys) as `keymap.json` writes it.
pub fn key_text(k: &KeyPress) -> String {
    shortcut(k).map_or_else(|| k.description(), |s| s.to_string())
}

/// A key press as the toolkit's shortcut; None for a key it has no name for (the media keys).
/// The app's COMMAND is the platform's command key, its CTRL the literal Control key.
pub fn shortcut(k: &KeyPress) -> Option<Shortcut> {
    let key = match k.key {
        AppKey::Char(c) => Key::Character(c.to_lowercase().to_string()),
        AppKey::NumPad(c) if c.is_ascii_digit() || "+-*/.=".contains(c) => {
            Key::Character(c.to_string())
        }
        AppKey::Space => Key::Named(NamedKey::Space),
        AppKey::Return => Key::Named(NamedKey::Enter),
        AppKey::Escape => Key::Named(NamedKey::Escape),
        AppKey::Backspace => Key::Named(NamedKey::Backspace),
        AppKey::Left => Key::Named(NamedKey::ArrowLeft),
        AppKey::Right => Key::Named(NamedKey::ArrowRight),
        AppKey::Up => Key::Named(NamedKey::ArrowUp),
        AppKey::Down => Key::Named(NamedKey::ArrowDown),
        AppKey::PageUp => Key::Named(NamedKey::PageUp),
        AppKey::PageDown => Key::Named(NamedKey::PageDown),
        AppKey::Home => Key::Named(NamedKey::Home),
        AppKey::End => Key::Named(NamedKey::End),
        AppKey::Delete => Key::Named(NamedKey::Delete),
        AppKey::Insert => Key::Named(NamedKey::Insert),
        AppKey::Tab => Key::Named(NamedKey::Tab),
        AppKey::F(n) if n <= 24 => Key::Named(NamedKey::F(n)),
        _ => return None,
    };
    let mut s = Shortcut::new(key);
    s.command = k.mods.contains(Mods::COMMAND);
    s.control = k.mods.contains(Mods::CTRL);
    s.shift = k.mods.contains(Mods::SHIFT);
    s.alt = k.mods.contains(Mods::ALT);
    if !cfg!(target_os = "macos") && s.control {
        // Off macOS Ctrl IS the command key.
        s.command = true;
        s.control = false;
    }
    Some(s)
}

/// A key press as the keymap names it (the Shortcuts tab's capture), the inverse of `shortcut`;
/// None for a modifier alone or a key the keymap has no name for.
pub fn key_press(e: &zonus_ui::KeyEvent) -> Option<KeyPress> {
    let key = match &e.key {
        Key::Character(c) => {
            let mut chars = c.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                return None;
            };
            if c == ' ' {
                AppKey::Space
            } else {
                AppKey::Char(c)
            }
        }
        Key::Named(n) => match n {
            NamedKey::Space => AppKey::Space,
            NamedKey::Enter => AppKey::Return,
            NamedKey::Escape => AppKey::Escape,
            NamedKey::Backspace => AppKey::Backspace,
            NamedKey::ArrowLeft => AppKey::Left,
            NamedKey::ArrowRight => AppKey::Right,
            NamedKey::ArrowUp => AppKey::Up,
            NamedKey::ArrowDown => AppKey::Down,
            NamedKey::PageUp => AppKey::PageUp,
            NamedKey::PageDown => AppKey::PageDown,
            NamedKey::Home => AppKey::Home,
            NamedKey::End => AppKey::End,
            NamedKey::Delete => AppKey::Delete,
            NamedKey::Insert => AppKey::Insert,
            NamedKey::Tab => AppKey::Tab,
            NamedKey::F(n) => AppKey::F(*n),
            _ => return None,
        },
    };
    Some(KeyPress::new(key, mods(&e.modifiers)))
}

/// Modifiers as the platform writes them ("⇧⌘"), for the Shortcuts tab's gesture roles; "(none)"
/// for none.
pub fn mods_symbols(m: Mods) -> String {
    if m == Mods::NONE {
        return "(none)".into();
    }
    shortcut(&KeyPress::new(AppKey::Char('X'), m))
        .map(|s| s.to_string().trim_end_matches(['X', 'x']).to_string())
        .unwrap_or_else(|| m.description())
}

/// Whether a press asks for the context menu: the secondary button, or a
/// click with the literal Control key on macOS, where Control is a modifier of its own.
pub fn context_press(button: zonus_ui::PointerButton, m: &zonus_ui::Modifiers) -> bool {
    button == zonus_ui::PointerButton::Secondary || (cfg!(target_os = "macos") && m.ctrl)
}

/// The toolkit's modifiers as the keymap names them: what a key press carries, and what a gesture
/// hands the app to read its roles from (`gestures::Held`).
pub fn mods(m: &zonus_ui::Modifiers) -> Mods {
    let mut mods = Mods::NONE;
    if m.command() {
        mods = mods.with(Mods::COMMAND);
    }
    // The literal Control key is a modifier of its own on macOS only (elsewhere it is `command`).
    if cfg!(target_os = "macos") && m.ctrl {
        mods = mods.with(Mods::CTRL);
    }
    if m.shift {
        mods = mods.with(Mods::SHIFT);
    }
    if m.alt {
        mods = mods.with(Mods::ALT);
    }
    mods
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key reads as the platform writes keys, not as `keymap.json` stores them: a toolbar
    /// tooltip said "Undo (command + Z)" on Windows (the user, 2026-12-20).
    #[test]
    fn a_key_reads_the_platforms_way() {
        let undo = KeyPress::new(AppKey::Char('Z'), Mods::COMMAND);
        let redo = KeyPress::new(AppKey::Char('Z'), Mods::COMMAND.with(Mods::SHIFT));
        if cfg!(target_os = "macos") {
            assert_eq!(key_text(&undo), "⌘Z");
            assert_eq!(key_text(&redo), "⇧⌘Z");
        } else {
            assert_eq!(key_text(&undo), "Ctrl+Z");
            assert_eq!(key_text(&redo), "Ctrl+Shift+Z");
        }
        let play = KeyPress::new(AppKey::Play, Mods::NONE);
        assert_eq!(
            key_text(&play),
            play.description(),
            "a key the toolkit cannot name"
        );
    }

    /// A key press made into a shortcut, pressed, and captured is the key press again.
    #[test]
    fn a_captured_key_is_the_key_its_shortcut_presses() {
        let cases = [
            KeyPress::new(AppKey::Char('Z'), Mods::COMMAND),
            KeyPress::new(AppKey::Char('S'), Mods::COMMAND.with(Mods::SHIFT)),
            KeyPress::new(AppKey::Space, Mods::NONE),
            KeyPress::new(AppKey::Left, Mods::ALT),
            KeyPress::new(AppKey::F(5), Mods::NONE),
            KeyPress::new(AppKey::Delete, Mods::COMMAND),
        ];
        for k in cases {
            let s = shortcut(&k).expect("a shortcut");
            let back = key_press(&s.press());
            println!(
                "{} -> {s} -> {:?}",
                k.description(),
                back.map(|b| b.description())
            );
            assert_eq!(back, Some(k));
        }
        let shift_alone = zonus_ui::KeyEvent::press(
            Key::Named(NamedKey::Shift),
            zonus_ui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        assert_eq!(key_press(&shift_alone), None, "a modifier alone is no key");
    }
}
