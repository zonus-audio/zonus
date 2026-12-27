//! "What click, exactly?" -- Edit > Clip > Fill with Click's dialog (the C++ `FillWithClickDialog`),
//! as a popup over the lanes: the rate (clicks per beat, which beats), each accent's note and
//! velocity, the MIDI channel, and the offer of the Metronome for tracks that cannot play the click.
//! It opens from the user's metronome (`click_fill::initial`) and keeps its choices to itself until
//! Fill, which reports them as one [`ClickAction`]; Cancel or Escape report nothing.

use zonus_app_core::click_fill::{
    ClickChoice, NUM_SOUNDING_ACCENTS, SOUNDING_ACCENTS, STRIDES, SUBDIVISIONS, accent_title,
    heading, player_offer,
};
use zonus_ui::{
    Action, Border, Button, ButtonAction, Combo, ComboAction, EventCtx, KeyEvent, LayoutCtx,
    MeasureCtx, NamedKey, NumberAction, NumberEntry, PaintCtx, Phase, Point, Rect, Size,
    TextLayout, Toggle, ToggleAction, Widget, WidgetId, WidgetState, accesskit, tokens,
};

use crate::arrangement_strips::style;
use crate::theme::tokens as t;

/// What the dialog reports: the choices, on Fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClickAction(pub ClickChoice);

const W: f32 = 460.0;
const PAD_X: f32 = 20.0;
const PAD_Y: f32 = 16.0;
const LABEL: f32 = 150.0;
const FIELD: f32 = 250.0;
const CELL: f32 = 120.0;
const ROW: f32 = 26.0;
const PLAYER: f32 = 32.0;
const BUTTON: f32 = 90.0;

/// Where each part sits, top to bottom: the heading and text, the two lists, the accent grid, the
/// channel, the offer, the note, the buttons.
struct Rows {
    heading: f32,
    sub: f32,
    subdivision: f32,
    stride: f32,
    grid_head: f32,
    accents: [f32; NUM_SOUNDING_ACCENTS],
    channel: f32,
    player: f32,
    note: f32,
    buttons: f32,
    height: f32,
}

/// The top of a part `h` tall at `y`, `y` moved past it and `after`.
fn take(y: &mut f32, h: f32, after: f32) -> f32 {
    let at = *y;
    *y += h + after;
    at
}

fn rows(offer: bool) -> Rows {
    let mut y = PAD_Y;
    let heading = take(&mut y, 26.0, 0.0);
    let sub = take(&mut y, 40.0, 8.0);
    let subdivision = take(&mut y, ROW, 6.0);
    let stride = take(&mut y, ROW, 12.0);
    let grid_head = take(&mut y, 18.0, 0.0);
    let accents = [(); NUM_SOUNDING_ACCENTS].map(|_| take(&mut y, ROW, 4.0));
    y += 4.0;
    let channel = take(&mut y, ROW, 6.0);
    let player = if offer { take(&mut y, PLAYER, 0.0) } else { y };
    let note = take(&mut y, 34.0, 8.0);
    let buttons = take(&mut y, 30.0, 0.0);
    Rows {
        heading,
        sub,
        subdivision,
        stride,
        grid_head,
        accents,
        channel,
        player,
        note,
        buttons,
        height: y + PAD_Y,
    }
}

#[derive(Default)]
struct Parts {
    subdivision: Option<WidgetId>,
    stride: Option<WidgetId>,
    notes: [Option<WidgetId>; NUM_SOUNDING_ACCENTS],
    velocities: [Option<WidgetId>; NUM_SOUNDING_ACCENTS],
    channel: Option<WidgetId>,
    player: Option<WidgetId>,
    fill: Option<WidgetId>,
    cancel: Option<WidgetId>,
}

pub struct FillClickPopup {
    choice: ClickChoice,
    clips: usize,
    /// Tracks of the clips with no instrument to play the click; the offer shows when any.
    without_player: usize,
    parts: Parts,
    texts: Vec<(TextLayout, Point)>,
}

impl FillClickPopup {
    pub fn new(choice: ClickChoice, clips: usize, without_player: usize) -> Self {
        Self {
            choice,
            clips,
            without_player,
            parts: Parts::default(),
            texts: Vec::new(),
        }
    }

    fn offer(&self) -> bool {
        self.without_player > 0
    }

    /// The choices as they stand, the offer only when it was made.
    fn chosen(&self) -> ClickChoice {
        ClickChoice {
            add_player: self.offer() && self.choice.add_player,
            ..self.choice
        }
    }

    fn fill(&mut self, ctx: &mut EventCtx) {
        ctx.submit(ClickAction(self.chosen()));
        let me = ctx.id();
        ctx.close_popup(me);
    }
}

impl Widget for FillClickPopup {
    /// The theme changed: the text laid out in the old one's colours is laid out again.
    fn theme_changed(&mut self, ctx: &mut zonus_ui::WidgetCtx) {
        self.texts.clear();
        ctx.request_layout();
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        let p = &self.parts;
        let from = Some(action.source);
        if let Some(&ComboAction::Selected(i)) = action.get::<ComboAction>() {
            if from == p.subdivision {
                self.choice.rate.subdivision = i as i32 + 1;
            } else if from == p.stride {
                self.choice.rate.stride = STRIDES.get(i).map_or(1, |(s, _)| *s);
            } else {
                return false;
            }
            return true;
        }
        if let Some(n) = action.get::<NumberAction>() {
            let v = match n {
                NumberAction::Changed(v) | NumberAction::Committed(v) => v.round() as i32,
            };
            let voice = &mut self.choice.voice;
            if from == p.channel {
                voice.channel = v;
            } else if let Some(k) = p.notes.iter().position(|id| *id == from) {
                voice.notes[k] = v;
            } else if let Some(k) = p.velocities.iter().position(|id| *id == from) {
                voice.velocities[k] = v;
            } else {
                return false;
            }
            return true;
        }
        if let Some(&ToggleAction::Changed(on)) = action.get::<ToggleAction>()
            && from == p.player
        {
            self.choice.add_player = on;
            return true;
        }
        if action.get::<ButtonAction>().is_some() {
            if from == p.fill {
                self.fill(ctx);
            } else if from == p.cancel {
                let me = ctx.id();
                ctx.close_popup(me);
            } else {
                return false;
            }
            return true;
        }
        false
    }

    /// Return fills, as the dialog's default button.
    fn on_key(&mut self, ctx: &mut EventCtx, e: &KeyEvent) {
        if ctx.phase() != Phase::Capture && e.is_press() && e.is_named(NamedKey::Enter) {
            ctx.set_handled();
            self.fill(ctx);
        }
    }

    fn measure(
        &mut self,
        _: &mut MeasureCtx,
        _: zonus_ui::taffy::Size<Option<f32>>,
        _: zonus_ui::taffy::Size<zonus_ui::taffy::AvailableSpace>,
    ) -> Size {
        Size::new(W, rows(self.offer()).height)
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let r = rows(self.offer());
        if self.texts.is_empty() {
            let s = WidgetState::default();
            let bright = ctx.theme().colour(t::TEXT_BRIGHT, s);
            let text = ctx.theme().colour(t::TEXT, s);
            let dim = ctx.theme().colour(t::TEXT_SECONDARY, s);
            let mut put = |ctx: &mut LayoutCtx, s: &str, size, bold, c, at: Point, wrap: bool| {
                let width = wrap.then_some(W - 2.0 * PAD_X);
                let l = ctx.text_layout(s, &style(size, bold, c), width);
                self.texts.push((l, at));
            };
            let x = PAD_X;
            let mid = |y: f32| y + ROW / 2.0 - 7.0;
            put(
                ctx,
                &heading(self.clips),
                16.0,
                true,
                bright,
                Point::new(x, r.heading),
                false,
            );
            put(
                ctx,
                "One note per felt beat of each clip's own span, from the project's tempo and \
                 meter as they are now. Replaces what is in the clip.",
                12.0,
                false,
                dim,
                Point::new(x, r.sub),
                true,
            );
            put(
                ctx,
                "Clicks per beat",
                12.0,
                false,
                text,
                Point::new(x, mid(r.subdivision)),
                false,
            );
            put(
                ctx,
                "Play",
                12.0,
                false,
                text,
                Point::new(x, mid(r.stride)),
                false,
            );
            put(
                ctx,
                "Note",
                12.0,
                false,
                dim,
                Point::new(x + LABEL, r.grid_head),
                false,
            );
            put(
                ctx,
                "Velocity",
                12.0,
                false,
                dim,
                Point::new(x + LABEL + CELL + 10.0, r.grid_head),
                false,
            );
            for (k, a) in SOUNDING_ACCENTS.iter().enumerate() {
                put(
                    ctx,
                    accent_title(*a),
                    12.0,
                    false,
                    text,
                    Point::new(x, mid(r.accents[k])),
                    false,
                );
            }
            put(
                ctx,
                "MIDI channel",
                12.0,
                false,
                text,
                Point::new(x, mid(r.channel)),
                false,
            );
            put(
                ctx,
                "An accent is written only where the accent pattern for the bar's time signature \
                 puts one (Settings > Metronome).",
                11.0,
                false,
                dim,
                Point::new(x, r.note),
                true,
            );
        }
        if self.parts.fill.is_none() {
            let c = self.choice;
            let p = &mut self.parts;
            p.subdivision = Some(
                ctx.add_child(
                    Combo::new(&SUBDIVISIONS, (c.rate.subdivision.clamp(1, 4) - 1) as usize)
                        .with_label("Clicks per beat"),
                ),
            );
            let strides: Vec<&str> = STRIDES.iter().map(|(_, n)| *n).collect();
            p.stride = Some(
                ctx.add_child(
                    Combo::new(
                        &strides,
                        zonus_app_core::click_fill::stride_index(c.rate.stride),
                    )
                    .with_label("Play"),
                ),
            );
            for (k, a) in SOUNDING_ACCENTS.iter().enumerate() {
                let title = accent_title(*a);
                p.notes[k] = Some(
                    ctx.add_child(
                        NumberEntry::new(f64::from(c.voice.notes[k]), 0.0, 127.0)
                            .with_format(|v| format!("{}", v.round() as i32))
                            .with_label(format!("{title} note")),
                    ),
                );
                p.velocities[k] = Some(
                    ctx.add_child(
                        NumberEntry::new(f64::from(c.voice.velocities[k]), 1.0, 127.0)
                            .with_format(|v| format!("{}", v.round() as i32))
                            .with_label(format!("{title} velocity")),
                    ),
                );
            }
            p.channel = Some(
                ctx.add_child(
                    NumberEntry::new(f64::from(c.voice.channel), 1.0, 16.0)
                        .with_format(|v| format!("{}", v.round() as i32))
                        .with_label("MIDI channel"),
                ),
            );
            if self.without_player > 0 {
                p.player =
                    Some(ctx.add_child(Toggle::new(player_offer(self.without_player), true)));
            }
            p.fill = Some(ctx.add_child(Button::new("Fill")));
            p.cancel = Some(ctx.add_child(Button::new("Cancel")));
        }
        let p = &self.parts;
        let field = |y: f32| Rect::new(PAD_X + LABEL, y, FIELD, ROW);
        let place = |ctx: &mut LayoutCtx, id: Option<WidgetId>, r: Rect| {
            if let Some(id) = id {
                ctx.place_child(id, r);
            }
        };
        place(ctx, p.subdivision, field(r.subdivision));
        place(ctx, p.stride, field(r.stride));
        for k in 0..NUM_SOUNDING_ACCENTS {
            let y = r.accents[k];
            place(ctx, p.notes[k], Rect::new(PAD_X + LABEL, y, CELL, ROW));
            place(
                ctx,
                p.velocities[k],
                Rect::new(PAD_X + LABEL + CELL + 10.0, y, CELL, ROW),
            );
        }
        place(
            ctx,
            p.channel,
            Rect::new(PAD_X + LABEL, r.channel, CELL, ROW),
        );
        place(
            ctx,
            p.player,
            Rect::new(PAD_X, r.player, W - 2.0 * PAD_X, PLAYER - 6.0),
        );
        place(
            ctx,
            p.cancel,
            Rect::new(W - PAD_X - BUTTON, r.buttons, BUTTON, 30.0),
        );
        place(
            ctx,
            p.fill,
            Rect::new(W - PAD_X - 2.0 * BUTTON - 8.0, r.buttons, BUTTON, 30.0),
        );
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let s = WidgetState::default();
        let border = ctx.colour(tokens::MENU_BORDER, s);
        let shadow = ctx.colour(tokens::MENU_SHADOW, s);
        ctx.shadow(
            ctx.bounds().translate(Point::new(0.0, 2.0)),
            8.0,
            8.0,
            shadow,
        );
        ctx.bordered(
            ctx.bounds(),
            8.0,
            ctx.colour(tokens::MENU_BACKGROUND, s),
            Border {
                width: 1.0,
                colour: border,
            },
        );
        for (l, at) in &self.texts {
            ctx.text(l, *at);
        }
    }

    fn accessibility_role(&self) -> accesskit::Role {
        accesskit::Role::Dialog
    }

    fn accessibility(&self, node: &mut accesskit::Node) {
        node.set_label("Fill with Click");
    }
}
