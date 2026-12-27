//! A tempo point's editor (the C++ `TempoPointEditor` in its call-out), as a popup at the point:
//! "Bar : Beat : Tick" in one field (not for the first point, which anchors bar 1), the BPM, Jump
//! (step) and Apply. Return in a field or Apply reports a [`TempoPointAction`] and closes; Escape
//! closes without one.

use zonus_app_core::tempo_point_edit::TempoPointForm;
use zonus_ui::{
    Action, Border, Button, ButtonAction, CommitBy, EventCtx, FieldAction, FieldOptions, KeyEvent,
    LayoutCtx, MeasureCtx, NamedKey, PaintCtx, Phase, Point, Rect, Size, TextField, TextLayout,
    Toggle, ToggleAction, Widget, WidgetCtx, WidgetId, WidgetState, accesskit, tokens,
};

use crate::arrangement_strips::style;
use crate::theme::tokens as t;

/// What Apply reports: the point, and the editor's three values as typed.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoPointAction {
    pub index: usize,
    pub position: Option<String>,
    pub bpm: String,
    pub jump: bool,
}

const W: f32 = 196.0;
const PAD: f32 = 8.0;
const ROW: f32 = 24.0;
const CAPTION: f32 = 14.0;
const LABEL: f32 = 36.0;

#[derive(Default)]
struct Parts {
    position: Option<WidgetId>,
    bpm: Option<WidgetId>,
    jump: Option<WidgetId>,
    apply: Option<WidgetId>,
}

pub struct TempoPointPopup {
    form: TempoPointForm,
    parts: Parts,
    texts: Option<(Option<TextLayout>, TextLayout)>,
}

impl TempoPointPopup {
    pub fn new(form: TempoPointForm) -> Self {
        Self {
            form,
            parts: Parts::default(),
            texts: None,
        }
    }

    fn top(&self) -> f32 {
        PAD + if self.form.position.is_some() {
            CAPTION + ROW + 8.0
        } else {
            0.0
        }
    }

    fn apply(&mut self, ctx: &mut EventCtx) {
        ctx.submit(TempoPointAction {
            index: self.form.index,
            position: self.form.position.clone(),
            bpm: self.form.bpm.clone(),
            jump: self.form.jump,
        });
        let me = ctx.id();
        ctx.close_popup(me);
    }
}

fn digits(allowed: fn(char) -> bool, max: Option<usize>) -> FieldOptions {
    FieldOptions {
        allowed: Some(allowed),
        max_length: max,
        select_all_on_focus: true,
        sit_out_clicks: true,
        centred: true,
        ..FieldOptions::default()
    }
}

impl Widget for TempoPointPopup {
    fn accepts_focus(&self) -> bool {
        true
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        let from = Some(action.source);
        if let Some(f) = action.get::<FieldAction>() {
            let into = if from == self.parts.position {
                self.form.position.as_mut()
            } else if from == self.parts.bpm {
                Some(&mut self.form.bpm)
            } else {
                return false;
            };
            match f {
                FieldAction::Edited(text) => {
                    if let Some(v) = into {
                        *v = text.clone();
                    }
                }
                FieldAction::Committed { text, by } => {
                    if let Some(v) = into {
                        *v = text.clone();
                    }
                    if *by == CommitBy::Enter {
                        self.apply(ctx);
                    }
                }
                FieldAction::Cancelled => {
                    let me = ctx.id();
                    ctx.close_popup(me);
                }
                // Its fields have no navigation keys.
                FieldAction::Navigate(_) => {}
            }
            return true;
        }
        if let Some(&ToggleAction::Changed(on)) = action.get::<ToggleAction>()
            && from == self.parts.jump
        {
            self.form.jump = on;
            return true;
        }
        if action.get::<ButtonAction>().is_some() && from == self.parts.apply {
            self.apply(ctx);
            return true;
        }
        false
    }

    fn on_key(&mut self, ctx: &mut EventCtx, e: &KeyEvent) {
        if ctx.phase() != Phase::Capture && e.is_press() && e.is_named(NamedKey::Enter) {
            ctx.set_handled();
            self.apply(ctx);
        }
    }

    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.texts = None;
        ctx.request_layout();
    }

    fn measure(
        &mut self,
        _: &mut MeasureCtx,
        _: zonus_ui::taffy::Size<Option<f32>>,
        _: zonus_ui::taffy::Size<zonus_ui::taffy::AvailableSpace>,
    ) -> Size {
        Size::new(W, self.top() + ROW + 6.0 + ROW + 6.0 + ROW + PAD)
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        if self.texts.is_none() {
            let dim = ctx
                .theme()
                .colour(t::TEXT_SECONDARY, WidgetState::default());
            let caption = self
                .form
                .position
                .is_some()
                .then(|| ctx.text_layout("Bar : Beat : Tick", &style(10.0, false, dim), None));
            let bpm = ctx.text_layout("BPM", &style(12.0, false, dim), None);
            self.texts = Some((caption, bpm));
        }
        if self.parts.apply.is_none() {
            let p = &mut self.parts;
            if let Some(text) = &self.form.position {
                let allowed: fn(char) -> bool = |c| c.is_ascii_digit() || c == ':';
                p.position = Some(
                    ctx.add_child(TextField::new(text.clone()).with_options(digits(allowed, None))),
                );
            }
            let allowed: fn(char) -> bool = |c| c.is_ascii_digit() || c == '.';
            p.bpm = Some(ctx.add_child(
                TextField::new(self.form.bpm.clone()).with_options(digits(allowed, Some(7))),
            ));
            p.jump = Some(ctx.add_child(Toggle::new("Jump (step)", self.form.jump)));
            p.apply = Some(ctx.add_child(Button::new("Apply")));
        }
        let p = &self.parts;
        let inner = W - 2.0 * PAD;
        if let Some(id) = p.position {
            ctx.place_child(id, Rect::new(PAD, PAD + CAPTION, inner, ROW));
        }
        let mut y = self.top();
        if let Some(id) = p.bpm {
            ctx.place_child(id, Rect::new(PAD + LABEL, y, inner - LABEL, ROW));
        }
        y += ROW + 6.0;
        if let Some(id) = p.jump {
            ctx.place_child(id, Rect::new(PAD, y, inner, ROW));
        }
        y += ROW + 6.0;
        if let Some(id) = p.apply {
            ctx.place_child(id, Rect::new(PAD, y, inner, ROW));
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let s = WidgetState::default();
        let border = ctx.colour(tokens::MENU_BORDER, s);
        let shadow = ctx.colour(tokens::MENU_SHADOW, s);
        ctx.shadow(
            ctx.bounds().translate(Point::new(0.0, 2.0)),
            6.0,
            6.0,
            shadow,
        );
        ctx.bordered(
            ctx.bounds(),
            6.0,
            ctx.colour(tokens::MENU_BACKGROUND, s),
            Border {
                width: 1.0,
                colour: border,
            },
        );
        if let Some((caption, bpm)) = &self.texts {
            if let Some(c) = caption {
                ctx.text(c, Point::new(PAD, PAD));
            }
            let y = self.top() + (ROW - bpm.height()) / 2.0;
            ctx.text(bpm, Point::new(PAD, y));
        }
    }

    fn accessibility_role(&self) -> accesskit::Role {
        accesskit::Role::Dialog
    }

    fn accessibility(&self, node: &mut accesskit::Node) {
        node.set_label("Tempo point");
    }
}
