//! A key pressed in one of the app's windows, resolved through the stack
//! of contexts, most specific first: a lane gesture in progress (`drag`), then `global`, where the
//! commands are. The first context that binds the key wins; a key bound nowhere is not taken.

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::gestures::Held;
use zonus_app_core::keymap::Resolved;
use zonus_app_core::keymap_defaults::{DRAG, DRAG_CANCEL, GLOBAL, role};
use zonus_app_core::keys::Mods;
use zonus_app_core::shell_model::ShellModel;
use zonus_app_ui::convert::{key_press, shortcut};
use zonus_ui::{ShortcutMap, Ui};

use super::{Host, ZonusApp};

/// Every command's keys, the macros' too, as the toolkit matches them.
pub(crate) fn shortcuts(model: &ShellModel) -> ShortcutMap<CommandId> {
    let mut map = ShortcutMap::new();
    for &id in commands::ALL
        .iter()
        .chain(model.macros.all().iter().map(|m| &m.id))
    {
        for k in model.keymap.keys_for(id) {
            if let Some(s) = shortcut(k) {
                map.bind(s, id);
            }
        }
    }
    map
}

impl ZonusApp {
    /// The modifiers `mods`, held through a gesture, read through the keymap's roles.
    pub(crate) fn held(&self, mods: Mods) -> Held<'_> {
        Held::new(&self.model.keymap, mods)
    }

    /// Whether `mods` free a drag from the snap (`snap.bypass`).
    pub(crate) fn snap_bypass(&self, mods: Mods) -> bool {
        self.held(mods).is(role::SNAP_BYPASS)
    }

    /// The contexts a key is resolved in now, most specific first.
    fn key_contexts(&self, ui: &Ui) -> Vec<&'static str> {
        let mut stack = Vec::new();
        if self.lane_gesture_active() {
            stack.push(DRAG);
        }
        if self.fx_focused(ui).is_some() {
            stack.push(zonus_app_core::keymap_defaults::FX_CHAIN);
        }
        if self.focused_list(ui).is_some() {
            stack.push(zonus_app_core::keymap_defaults::BROWSER_LIST);
        }
        if self.roll_focused(ui) {
            stack.push(zonus_app_core::keymap_defaults::PIANO_ROLL);
        }
        if self.event_list_focused(ui) {
            stack.push(zonus_app_core::keymap_defaults::EVENT_LIST);
        }
        stack.push(GLOBAL);
        stack
    }

    /// A key press: an action of the most specific context that binds it, else the command it is a
    /// shortcut for. False when it means nothing here.
    pub(crate) fn key_event(&mut self, host: &mut dyn Host, event: &zonus_ui::KeyEvent) -> bool {
        if event.is_press()
            && let Some(k) = key_press(event)
            && let Some(Resolved::Action(a)) =
                self.model.keymap.resolve(&self.key_contexts(host.ui()), &k)
            && self.key_action(host.ui(), &a)
        {
            return true;
        }
        let Some(&id) = self.shortcuts.find(event) else {
            return false;
        };
        self.command(host, id);
        true
    }

    /// Carry out action `id`; false when it did nothing (an action this build only keeps).
    fn key_action(&mut self, ui: &mut Ui, id: &str) -> bool {
        match id {
            DRAG_CANCEL => self.cancel_lane_gesture(ui),
            id if id.starts_with("fxChain.") => self.fx_key_action(ui, id),
            id if id.starts_with("browserList.") => self.list_key_action(ui, id),
            id if id.starts_with("pianoRoll.") => self.roll_key_action(ui, id),
            zonus_app_core::keymap_defaults::EL_DELETE => {
                self.event_list_event(ui, zonus_app_ui::event_list_view::EventListEvent::Delete);
                true
            }
            _ => false,
        }
    }
}
