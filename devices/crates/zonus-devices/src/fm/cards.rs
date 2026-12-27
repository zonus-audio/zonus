//! The six operators side by side, always in view: a card each with its role in the algorithm (a
//! carrier you hear, or the operators it modulates), its frequency, its level, its wave, and a mute
//! and a solo. A click on a card chooses the operator the knobs below edit. Data in, pixels out: the
//! editor works out what each card says from the parameters and the algorithm table.

use zonus_ui::{
    Border, Colour, EventCtx, Key, KeyEvent, LayoutCtx, NamedKey, PaintCtx, Point, PointerButton,
    PointerEvent, PointerKind, Rect, Size, TextLayout, Widget,
};

use super::core::NUM_OPERATORS;
use super::widgets::{OperatorChosen, Palette, text_in};

/// The mute or the solo of operator `n` (0..6) was pressed on its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardToggle {
    Mute(usize),
    Solo(usize),
}

/// What one card says.
#[derive(Clone, Debug, PartialEq)]
pub struct CardInfo {
    /// Whether the operator is a carrier (heard) rather than a modulator.
    pub carrier: bool,
    /// "carrier", or which operators it modulates ("to 1, 3").
    pub role: String,
    /// The frequency: a ratio of the note or a fixed one.
    pub frequency: String,
    /// The output level, 0..1 of the dial.
    pub level: f32,
    pub wave: &'static str,
    pub muted: bool,
    pub soloed: bool,
}

const GAP: f32 = 6.0;
const STRIPE: f32 = 3.0;
const TOGGLE_W: f32 = 20.0;
const TOGGLE_H: f32 = 17.0;

pub struct OperatorCards {
    cards: Vec<CardInfo>,
    selected: usize,
    layouts: Vec<[TextLayout; 4]>,
    toggles: Option<[TextLayout; 2]>,
}

impl OperatorCards {
    pub fn new(cards: Vec<CardInfo>, selected: usize) -> Self {
        Self {
            cards,
            selected,
            layouts: Vec::new(),
            toggles: None,
        }
    }

    pub fn set(&mut self, ctx: &mut zonus_ui::WidgetCtx, cards: Vec<CardInfo>, selected: usize) {
        if cards != self.cards || selected != self.selected {
            self.cards = cards;
            self.selected = selected;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    pub fn cards(&self) -> &[CardInfo] {
        &self.cards
    }

    /// Where operator `op`'s card lands in a strip of `size`: one function for the drawing and the
    /// hit test.
    pub fn card_for(op: usize, size: Size) -> Rect {
        let n = NUM_OPERATORS as f32;
        let w = ((size.w - GAP * (n - 1.0)) / n).max(1.0);
        Rect::new(op as f32 * (w + GAP), 0.0, w, size.h)
    }

    /// The mute (`solo` false) or solo button on a card.
    pub fn toggle_for(op: usize, solo: bool, size: Size) -> Rect {
        let c = Self::card_for(op, size);
        let right = c.x + c.w - 6.0 - if solo { 0.0 } else { TOGGLE_W + 3.0 };
        Rect::new(right - TOGGLE_W, c.y + STRIPE + 5.0, TOGGLE_W, TOGGLE_H)
    }
}

impl Widget for OperatorCards {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut zonus_ui::WidgetCtx) {
        ctx.request_layout();
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    /// The arrows walk along the operators, as they do in the diagram.
    fn on_key(&mut self, ctx: &mut EventCtx, e: &KeyEvent) {
        if !e.is_press() {
            return;
        }
        let next = match &e.key {
            Key::Named(NamedKey::ArrowRight) => (self.selected + 1) % NUM_OPERATORS,
            Key::Named(NamedKey::ArrowLeft) => (self.selected + NUM_OPERATORS - 1) % NUM_OPERATORS,
            _ => return,
        };
        ctx.submit(OperatorChosen(next));
        ctx.set_handled();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.layouts = self
            .cards
            .iter()
            .enumerate()
            .map(|(n, c)| {
                [
                    text_in(ctx, &format!("OP{}", n + 1), 13.0, pal.text),
                    text_in(
                        ctx,
                        &format!("{} \u{b7} {}", c.role, c.wave),
                        11.0,
                        pal.text_dim,
                    ),
                    text_in(ctx, &c.frequency, 17.0, pal.text),
                    text_in(ctx, &format!("{:.0}", c.level * 99.0), 11.0, pal.text_dim),
                ]
            })
            .collect();
        self.toggles = Some([
            text_in(ctx, "M", 11.0, pal.text),
            text_in(ctx, "S", 11.0, pal.text),
        ]);
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if e.kind != PointerKind::Down(PointerButton::Primary) {
            return;
        }
        let (p, size) = (ctx.local(e.pos), ctx.size());
        for op in 0..NUM_OPERATORS.min(self.cards.len()) {
            if Self::toggle_for(op, false, size).contains(p) {
                ctx.submit(CardToggle::Mute(op));
            } else if Self::toggle_for(op, true, size).contains(p) {
                ctx.submit(CardToggle::Solo(op));
            } else if Self::card_for(op, size).contains(p) {
                ctx.submit(OperatorChosen(op));
            } else {
                continue;
            }
            ctx.set_handled();
            return;
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        for (op, card) in self.cards.iter().enumerate().take(NUM_OPERATORS) {
            let r = Self::card_for(op, size);
            let role = pal.role(card.carrier);
            // A muted operator is drawn faded: it is there, but it is not heard.
            let fade = |c: Colour| if card.muted { c.with_alpha(90) } else { c };
            ctx.rounded(r, 4.0, pal.panel);
            ctx.fill(Rect::new(r.x, r.y, r.w, STRIPE), fade(role));
            if let Some([name, what, freq, level]) = self.layouts.get(op) {
                let x = r.x + 8.0;
                ctx.text(name, Point::new(x, r.y + STRIPE + 5.0));
                ctx.text(what, Point::new(x, r.y + STRIPE + 24.0));
                ctx.text(freq, Point::new(x, r.y + STRIPE + 40.0));
                // The level as a bar along the bottom, its dial value at its right.
                let bar = Rect::new(x, r.y + r.h - 12.0, r.w - 44.0, 5.0);
                ctx.rounded(bar, 2.5, pal.well);
                ctx.rounded(
                    Rect::new(bar.x, bar.y, bar.w * card.level.clamp(0.0, 1.0), bar.h),
                    2.5,
                    fade(pal.marker),
                );
                ctx.text(level, Point::new(bar.x + bar.w + 6.0, bar.y - 5.0));
            }
            if let Some(labels) = &self.toggles {
                for (i, on) in [card.muted, card.soloed].into_iter().enumerate() {
                    let b = Self::toggle_for(op, i == 1, size);
                    ctx.rounded(
                        b,
                        3.0,
                        if on {
                            pal.marker.with_alpha(150)
                        } else {
                            pal.well
                        },
                    );
                    ctx.stroke(
                        b,
                        3.0,
                        Border {
                            width: 1.0,
                            colour: pal.divider,
                        },
                    );
                    let l = &labels[i];
                    ctx.text(
                        l,
                        Point::new(
                            (b.x + (b.w - l.width()) / 2.0).round(),
                            (b.y + (b.h - l.height()) / 2.0).round(),
                        ),
                    );
                }
            }
            ctx.stroke(
                r,
                4.0,
                Border {
                    width: if op == self.selected { 2.0 } else { 1.0 },
                    colour: if op == self.selected {
                        pal.marker
                    } else {
                        pal.divider
                    },
                },
            );
        }
    }
}
