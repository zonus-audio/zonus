//! The MIDI Keyboard panel, wired (C++ `MidiKeyboardPanel` in `MainComponent`): the mouse and the
//! computer keys play into the engine's "Virtual Keyboard" source -- a source like any other, heard
//! by a track that is armed and routed to it -- at the panel's own velocity, and its lamp lights for
//! a moment on every send. The model is `zonus-app-core`'s `midi_keyboard`.

use std::time::{Duration, Instant};

use zonus_app_core::keymap_defaults::{MIDI_KEYBOARD, MK_NOTES, MK_OCTAVE_DOWN, MK_OCTAVE_UP};
use zonus_app_core::midi_keyboard::{KeyMsg, LAMP_HOLD_MS, MidiKeyboard};
use zonus_app_ui::midi_keyboard_view::{KeyRole, KeyboardAction, MidiKeyboardPanel};
use zonus_engine::live_midi::VIRTUAL_KEYBOARD;
use zonus_ui::{Ui, WidgetId};

use super::ZonusApp;

/// The panel's state: what it plays at and holds, when its lamp goes out, and the keys it last
/// set up (a panel built again -- docked elsewhere, floated -- is set up again).
#[derive(Default)]
pub struct KeyboardState {
    pub(crate) kb: MidiKeyboard,
    lamp_until: Option<Instant>,
    set_up: Option<WidgetId>,
}

impl ZonusApp {
    fn keyboard_panel(&self) -> Option<&MidiKeyboardPanel> {
        self.main_view()
            .and_then(|i| self.views[i].1.midi_keyboard.as_ref())
    }

    /// Now on the MIDI backend's clock, what a message injected into a virtual source is stamped
    /// with (0 without a backend: the next block).
    pub(crate) fn midi_now_ns(&self) -> u64 {
        (self.settings_ui.audio.io.as_ref())
            .and_then(|io| io.midi.as_ref())
            .map_or(0, |m| m.host_time_ns())
    }

    /// What the panel reported.
    pub(crate) fn midi_keyboard_event(&mut self, ui: &mut Ui, a: KeyboardAction) {
        let kb = &mut self.keyboard.kb;
        let msgs: Vec<KeyMsg> = match a {
            KeyboardAction::MouseOn(n) => kb.mouse_on(n),
            KeyboardAction::MouseOff => kb.mouse_off().into_iter().collect(),
            KeyboardAction::Key {
                role: KeyRole::Note(offset),
                down,
            } => if down {
                kb.key_down(offset)
            } else {
                kb.key_up(offset)
            }
            .into_iter()
            .collect(),
            KeyboardAction::Key {
                role: KeyRole::OctaveDown,
                down: true,
            }
            | KeyboardAction::Octave(-1) => {
                kb.shift_octave(-1);
                Vec::new()
            }
            KeyboardAction::Key {
                role: KeyRole::OctaveUp,
                down: true,
            }
            | KeyboardAction::Octave(1) => {
                kb.shift_octave(1);
                Vec::new()
            }
            KeyboardAction::Velocity(v) => {
                kb.set_velocity(v);
                Vec::new()
            }
            KeyboardAction::FocusLost => kb.release_all(),
            _ => Vec::new(),
        };
        self.send_keyboard(&msgs);
        self.show_midi_keyboard(ui);
    }

    /// The messages into the virtual source, stamped now; the lamp lit.
    fn send_keyboard(&mut self, msgs: &[KeyMsg]) {
        if msgs.is_empty() {
            return;
        }
        let Ok(slot) = self.audio.handle.virtual_midi_source(VIRTUAL_KEYBOARD) else {
            return;
        };
        let now = self.midi_now_ns();
        for m in msgs {
            self.audio.handle.inject_midi(slot, now, &m.bytes());
        }
        self.keyboard.lamp_until = Some(Instant::now() + Duration::from_millis(LAMP_HOLD_MS));
    }

    /// The keys drawn down, the labels at the octave now, the octave and the velocity.
    fn show_midi_keyboard(&mut self, ui: &mut Ui) {
        let labels = self.keyboard.kb.labels(&self.model.keymap);
        if let Some(p) = self.keyboard_panel() {
            p.show(ui, &self.keyboard.kb, &labels);
        }
    }

    /// Once a loop turn: a panel just built is told its keys and takes the focus (C++
    /// `visibilityChanged`: open the panel and type), and the lamp goes out when its time is up.
    /// When to come back for the lamp.
    pub(crate) fn follow_midi_keyboard(&mut self, ui: &mut Ui, now: Instant) -> Option<Instant> {
        let keys = self.keyboard_panel()?.keys();
        if self.keyboard.set_up != Some(keys) {
            self.keyboard.set_up = Some(keys);
            let bindings = self.keyboard_bindings();
            if let Some(p) = self.keyboard_panel() {
                p.set_keys(ui, bindings);
                p.focus(ui);
            }
            self.show_midi_keyboard(ui);
        }
        let lit = self.keyboard.lamp_until.is_some_and(|t| t > now);
        if let Some(p) = self.keyboard_panel() {
            p.set_lamp(ui, lit);
        }
        if !lit {
            self.keyboard.lamp_until = None;
        }
        self.keyboard.lamp_until
    }

    /// The computer keys the keymap binds on the keyboard (`midiKeyboard`), and what each does.
    fn keyboard_bindings(&self) -> Vec<(zonus_app_core::keys::KeyPress, KeyRole)> {
        let keymap = &self.model.keymap;
        let roles = MK_NOTES
            .iter()
            .map(|&(id, offset)| (id, KeyRole::Note(offset)))
            .chain([
                (MK_OCTAVE_DOWN, KeyRole::OctaveDown),
                (MK_OCTAVE_UP, KeyRole::OctaveUp),
            ]);
        roles
            .flat_map(|(id, role)| {
                (keymap.keys_for_action(MIDI_KEYBOARD, id).into_iter()).map(move |k| (k, role))
            })
            .collect()
    }
}
