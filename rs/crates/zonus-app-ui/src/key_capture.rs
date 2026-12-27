//! A key combination pressed for the Shortcuts tab: a box that takes the
//! focus and reports the next key pressed with its modifiers; a modifier alone waits for the key,
//! and Escape alone gives up. For a gesture role it reports the modifiers held when a key is
//! pressed instead (the key itself is not kept). Its text is a child label, laid out by taffy.

use zonus_app_core::keys::{KeyPress, Mods};
use zonus_ui::{EventCtx, Key, KeyEvent, NamedKey, Widget};

use crate::convert::{key_press, mods};

/// What the capture reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureAction {
    Pressed(KeyPress),
    /// The modifiers held when a key was pressed (a gesture role's).
    Modifiers(Mods),
    Cancelled,
}

#[derive(Default)]
pub struct KeyCapture {
    /// Modifiers only: a key pressed takes the ones held.
    modifiers: bool,
}

impl KeyCapture {
    /// A capture of the modifiers held when a key is pressed.
    pub fn modifiers() -> Self {
        Self { modifiers: true }
    }
}

impl Widget for KeyCapture {
    fn layout_with_taffy(&self) -> bool {
        true
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn on_key(&mut self, ctx: &mut EventCtx, e: &KeyEvent) {
        if !e.is_press() {
            return;
        }
        ctx.set_handled();
        let m = e.modifiers;
        let plain = !(m.shift || m.ctrl || m.alt || m.meta);
        if plain && e.key == Key::Named(NamedKey::Escape) {
            ctx.submit(CaptureAction::Cancelled);
            return;
        }
        if self.modifiers {
            // A modifier alone names no key: the set is taken with the next key that does.
            if key_press(e).is_some() {
                ctx.submit(CaptureAction::Modifiers(mods(&m)));
            }
            return;
        }
        if let Some(k) = key_press(e) {
            ctx.submit(CaptureAction::Pressed(k));
        }
    }

    fn accessibility_role(&self) -> zonus_ui::accesskit::Role {
        zonus_ui::accesskit::Role::Group
    }
}
