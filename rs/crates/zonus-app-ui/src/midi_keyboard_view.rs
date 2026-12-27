//! The MIDI Keyboard panel (C++ `MidiKeyboardPanel`): a row of the activity lamp, the velocity,
//! the octave buttons and the hint, over the keys C2..C7 -- their width fitted to the panel, their
//! length a real piano's, centred when they do not fill it -- with the computer key printed on the
//! key it plays. It shows what the app gives it (`zonus_app_core::midi_keyboard`) and reports a
//! key under the mouse, a computer key down or up, the velocity and an octave step; what they send
//! is the app's.
//!
//! The computer keys are handled by the keys themselves, focused: the app is handed only presses,
//! and a note needs its release. Which keys play is the keymap's, given by the app (`set_keys`).

use std::collections::BTreeMap;

use zonus_app_core::keys::KeyPress;
use zonus_app_core::midi_keyboard::{self as mk, HIGHEST, LOWEST};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Container, EventCtx, Label, PaintCtx, Phase, Point,
    PointerButton, PointerEvent, PointerKind, Rect, Slider, TextLayout, Ui, ValueAction,
    ValueRange, Widget, WidgetCtx, WidgetId,
};

use crate::arrangement_strips::{colour, style};
use crate::piano_roll_theme::tokens as pt;
use crate::theme::tokens as t;

/// What a computer key does on the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRole {
    /// Plays the note this many semitones above the octave's C.
    Note(i32),
    OctaveDown,
    OctaveUp,
}

/// What the panel reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyboardAction {
    /// The mouse on a key (pressed, or glided onto it).
    MouseOn(i32),
    /// The mouse let go.
    MouseOff,
    /// A computer key the keymap binds, down (not its repeats) or up.
    Key {
        role: KeyRole,
        down: bool,
    },
    Velocity(f64),
    /// The octave buttons: one down or up.
    Octave(i32),
    /// The keys lost the focus: whatever the computer keys hold is let go.
    FocusLost,
}

/// The panel's height when the dock gives it its own: the row, the gap, the keys at their longest.
pub const PREFERRED_HEIGHT: f32 = 6.0 + 22.0 + 6.0 + mk::MAX_KEY_W * mk::KEY_ASPECT + 6.0;

pub struct MidiKeyboardPanel {
    keys: WidgetId,
    lamp: WidgetId,
    velocity: WidgetId,
    down: WidgetId,
    up: WidgetId,
    octave: WidgetId,
}

impl MidiKeyboardPanel {
    /// The panel inside `parent`, which becomes a column.
    pub fn build(ui: &mut Ui, parent: WidgetId) -> Option<Self> {
        ui.set_style(
            parent,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect {
                    left: length(6.0),
                    right: length(6.0),
                    top: length(6.0),
                    bottom: length(6.0),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(6.0),
                },
                ..Style::DEFAULT
            },
        );
        let row = ui.add_child_styled(
            parent,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(6.0),
                    height: length(0.0),
                },
                size: Size {
                    width: auto(),
                    height: length(22.0),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            },
        )?;
        let fixed = |w: f32| Style {
            size: Size {
                width: length(w),
                height: length(22.0),
            },
            flex_shrink: 0.0,
            ..Style::DEFAULT
        };
        let lamp = ui.add_child_styled(row, Lamp::default(), fixed(12.0))?;
        ui.add_child_styled(row, Label::new(mk::VELOCITY_LABEL), fixed(54.0))?;
        let velocity = ui.add_child_styled(
            row,
            Slider::horizontal(
                mk::VELOCITY_LABEL,
                ValueRange::new(1.0, 127.0, 100.0),
                100.0,
            ),
            fixed(200.0),
        )?;
        let down = ui.add_child_styled(
            row,
            Button::new(mk::OCTAVE_DOWN_LABEL).compact(),
            fixed(40.0),
        )?;
        let octave = ui.add_child_styled(row, Label::new("Octave 4"), fixed(72.0))?;
        let up =
            ui.add_child_styled(row, Button::new(mk::OCTAVE_UP_LABEL).compact(), fixed(40.0))?;
        ui.add_child_styled(
            row,
            Label::new(mk::HINT),
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Style::DEFAULT
            },
        )?;
        let keys = ui.add_child_styled(
            parent,
            Keys::default(),
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                ..Style::DEFAULT
            },
        )?;
        Some(Self {
            keys,
            lamp,
            velocity,
            down,
            up,
            octave,
        })
    }

    /// The keys held, the computer keys' labels at the octave now, the octave and the velocity.
    pub fn show(&self, ui: &mut Ui, kb: &mk::MidiKeyboard, labels: &[(i32, String)]) {
        let down = kb.down();
        let labels: BTreeMap<i32, String> = labels.iter().cloned().collect();
        ui.with_widget::<Keys, _>(self.keys, |k, ctx| k.set(ctx, down, labels));
        let text = kb.octave_text();
        ui.with_widget::<Label, _>(self.octave, |l, ctx| l.set_text(ctx, text));
        let v = f64::from(kb.velocity);
        ui.with_widget::<Slider, _>(self.velocity, |s, ctx| {
            if (s.value() - v).abs() > 0.5 {
                s.set_value(ctx, v);
            }
        });
    }

    /// Which computer keys play: the keymap's, as the app reads it.
    pub fn set_keys(&self, ui: &mut Ui, bindings: Vec<(KeyPress, KeyRole)>) {
        ui.with_widget::<Keys, _>(self.keys, |k, _| k.bindings = bindings);
    }

    /// The lamp lit (something was just sent) or out.
    pub fn set_lamp(&self, ui: &mut Ui, lit: bool) {
        ui.with_widget::<Lamp, _>(self.lamp, |l, ctx| {
            if l.lit != lit {
                l.lit = lit;
                ctx.request_paint();
            }
        });
    }

    /// The keys take the focus, so typing plays (C++ `visibilityChanged`'s grab).
    pub fn focus(&self, ui: &mut Ui) {
        ui.focus(self.keys);
    }

    pub fn focused(&self, ui: &Ui) -> bool {
        ui.window_of(self.keys)
            .and_then(|w| ui.focused(w))
            .is_some_and(|f| f == self.keys)
    }

    /// The panel's report, if `action` is one.
    pub fn on_action(&self, action: &Action) -> Option<KeyboardAction> {
        if action.source == self.keys {
            return action.get::<KeyboardAction>().copied();
        }
        if action.source == self.velocity {
            return match action.get::<ValueAction>()? {
                ValueAction::Changed(v) | ValueAction::Committed(v) => {
                    Some(KeyboardAction::Velocity(*v))
                }
                ValueAction::Touch(_) => None,
            };
        }
        action.get::<ButtonAction>()?;
        if action.source == self.down {
            return Some(KeyboardAction::Octave(-1));
        }
        (action.source == self.up).then_some(KeyboardAction::Octave(1))
    }

    /// The keys' widget, for a test that presses them.
    pub fn keys(&self) -> WidgetId {
        self.keys
    }
}

/// The activity lamp: lit briefly whenever the panel SENDS (C++: the track's indicator lights only
/// for a track armed and routed, so it cannot tell a keyboard not sending from a routing not
/// arriving; this answers the first).
#[derive(Default)]
struct Lamp {
    lit: bool,
}

impl Widget for Lamp {
    fn paint(&mut self, ctx: &mut PaintCtx) {
        let h = ctx.size().h;
        let c = if self.lit {
            colour(ctx, t::ACCENT)
        } else {
            colour(ctx, t::DIVIDER)
        };
        ctx.rounded(Rect::new(1.0, (h - 10.0) / 2.0, 10.0, 10.0), 5.0, c);
    }
}

/// The keys themselves.
#[derive(Default)]
struct Keys {
    down: Vec<i32>,
    labels: BTreeMap<i32, String>,
    laid: Vec<(i32, TextLayout)>,
    bindings: Vec<(KeyPress, KeyRole)>,
    /// The computer keys down, so their repeats are not notes and their releases are known.
    held: Vec<KeyPress>,
    mouse: bool,
}

/// Where the keys are drawn in a `w` x `h` area: the left edge, a white key's width and the keys'
/// length (`midi_keyboard::fit`, centred).
fn geometry(w: f32, h: f32) -> (f32, f32, f32) {
    let (key_w, key_h, used) = mk::fit(w, h);
    ((w - used).max(0.0) / 2.0, key_w, key_h)
}

/// Each key's rectangle, the black ones after the white so they are found first from the end.
fn key_rects(w: f32, h: f32) -> Vec<(i32, Rect)> {
    let (x0, key_w, key_h) = geometry(w, h);
    let mut whites = Vec::new();
    let mut blacks = Vec::new();
    let mut i = 0.0;
    for n in LOWEST..=HIGHEST {
        if mk::is_black(n) {
            let bw = key_w * 0.6;
            blacks.push((
                n,
                Rect::new(x0 + i * key_w - bw / 2.0, 0.0, bw, key_h * 0.62),
            ));
        } else {
            whites.push((n, Rect::new(x0 + i * key_w, 0.0, key_w, key_h)));
            i += 1.0;
        }
    }
    whites.extend(blacks);
    whites
}

fn note_at(w: f32, h: f32, p: Point) -> Option<i32> {
    key_rects(w, h)
        .into_iter()
        .rev()
        .find(|(_, r)| r.contains(p))
        .map(|(n, _)| n)
}

impl Keys {
    fn set(&mut self, ctx: &mut WidgetCtx, down: Vec<i32>, labels: BTreeMap<i32, String>) {
        if down == self.down && labels == self.labels && !self.laid.is_empty() {
            return;
        }
        if labels != self.labels || self.laid.is_empty() {
            // Dark on a white key, light on a black one: each has to be read on its own key.
            let ink = |token| ctx.theme().colour(token, zonus_ui::WidgetState::default());
            let (on_white, on_black) = (ink(t::INK_DARK), ink(t::TEXT_BRIGHT));
            self.laid = (labels.iter())
                .map(|(n, s)| {
                    let c = if mk::is_black(*n) { on_black } else { on_white };
                    (*n, ctx.text_layout(s, &style(10.0, false, c), None))
                })
                .collect();
        }
        self.down = down;
        self.labels = labels;
        ctx.request_paint();
    }
}

impl Widget for Keys {
    /// The theme changed: the labels laid out in the old one's ink are laid out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        let (down, labels) = (
            std::mem::take(&mut self.down),
            std::mem::take(&mut self.labels),
        );
        self.laid.clear();
        self.set(ctx, down, labels);
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn on_focus(&mut self, ctx: &mut EventCtx, focused: bool) {
        if !focused {
            self.held.clear();
            ctx.submit(KeyboardAction::FocusLost);
        }
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if ctx.phase() == Phase::Capture {
            return;
        }
        let size = ctx.size();
        let at = ctx.local(e.pos);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                ctx.request_focus();
                if let Some(n) = note_at(size.w, size.h, at) {
                    self.mouse = true;
                    ctx.capture_pointer();
                    ctx.submit(KeyboardAction::MouseOn(n));
                }
                ctx.set_handled();
            }
            PointerKind::Move if self.mouse => {
                if let Some(n) = note_at(size.w, size.h, at) {
                    ctx.submit(KeyboardAction::MouseOn(n));
                }
                ctx.set_handled();
            }
            PointerKind::Up(PointerButton::Primary) if self.mouse => {
                self.mouse = false;
                ctx.release_pointer();
                ctx.submit(KeyboardAction::MouseOff);
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn on_capture_lost(&mut self, ctx: &mut EventCtx) {
        if std::mem::take(&mut self.mouse) {
            ctx.submit(KeyboardAction::MouseOff);
        }
    }

    fn on_key(&mut self, ctx: &mut EventCtx, e: &zonus_ui::KeyEvent) {
        if ctx.phase() != Phase::Target {
            return;
        }
        let Some(k) = crate::convert::key_press(e) else {
            return;
        };
        let Some(role) = self.bindings.iter().find(|(b, _)| *b == k).map(|(_, r)| *r) else {
            return;
        };
        ctx.set_handled();
        let down = e.is_press();
        let was = self.held.contains(&k);
        match (down, was) {
            (true, true) | (false, false) => return, // a repeat, or an up with no down
            (true, false) => self.held.push(k),
            (false, true) => self.held.retain(|h| *h != k),
        }
        ctx.submit(KeyboardAction::Key { role, down });
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let size = ctx.size();
        let rects = key_rects(size.w, size.h);
        let (white, black, lit, edge) = (
            colour(ctx, pt::WHITE_KEY),
            colour(ctx, pt::BLACK_KEY),
            colour(ctx, t::ACCENT),
            colour(ctx, t::DIVIDER),
        );
        for (n, r) in &rects {
            let down = self.down.contains(n);
            let fill = match (down, mk::is_black(*n)) {
                (true, _) => lit,
                (false, true) => black,
                (false, false) => white,
            };
            ctx.fill(*r, fill);
            if !mk::is_black(*n) {
                ctx.fill(Rect::new(r.x + r.w - 1.0, r.y, 1.0, r.h), edge);
            }
        }
        for (n, l) in &self.laid {
            if let Some((_, r)) = rects.iter().find(|(k, _)| k == n) {
                let y = r.y + r.h - l.height() - 4.0;
                ctx.text(l, Point::new(r.x + (r.w - l.width()) / 2.0, y));
            }
        }
    }
}
