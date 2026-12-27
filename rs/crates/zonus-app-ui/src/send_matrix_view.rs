//! The routing matrix panel (the C++ `SendMatrixView` in its `Viewport`): paints
//! `zonus_app_core::send_matrix_scene::Scene` through `send_matrix_paint` inside a scroll view and
//! reports the pointer in the grid's pixels. What a press does is the app's
//! (`zonus_app_core::send_matrix_edit`).

use std::collections::HashMap;

use zonus_app_core::send_matrix_scene::{Cell, Scene};
use zonus_ui::{
    Action, EventCtx, PaintCtx, Phase, Point, PointerButton, PointerEvent, PointerKind, Rect,
    ScrollDelta, Size, TextLayout, Widget, WidgetCtx, WidgetId,
};

use crate::arrangement_strips::style;
use crate::name_field::NameAction;
use crate::send_matrix_paint::{Align, Step, Steps, TextSpec, steps};

/// What the pointer did in the matrix, in the grid's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MatrixAction {
    Press {
        x: f32,
        y: f32,
        /// The modifiers held, for the app to read its roles from.
        mods: zonus_app_core::keys::Mods,
        /// 2 on a double-click.
        clicks: u8,
        /// The menu's button.
        context: bool,
    },
    Drag {
        x: f32,
        y: f32,
    },
    Release,
    /// A wheel over one send, in `send_level::wheel_delta`'s units.
    Wheel {
        x: f32,
        y: f32,
        delta: f32,
    },
    /// The wheel has rested `WHEEL_REST`: its level is committed.
    WheelDone,
    /// The pointer moved over the grid with no button down: the app sets the tooltip for there.
    Hover {
        x: f32,
        y: f32,
    },
    /// An item of the menu it opened.
    Menu(u32),
}

/// How long the wheel rests before its level is committed (C++ `startTimer (180)`).
const WHEEL_REST: std::time::Duration = std::time::Duration::from_millis(180);

type TextKey = (String, u32, bool, u32);

fn key(s: &TextSpec) -> TextKey {
    (s.text.clone(), s.size.to_bits(), s.bold, s.ink.0)
}

#[derive(Default)]
pub struct MatrixView {
    scene: Scene,
    steps: Steps,
    texts: Vec<TextLayout>,
    held: bool,
    wheel: Option<zonus_ui::TimerId>,
    /// A level or a range being typed.
    field: crate::name_field::NameField,
    /// What the pointer rests on says (`MatrixPanel::set_tip`).
    tip: Option<String>,
}

impl MatrixView {
    pub fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: Scene) {
        if scene == self.scene {
            return;
        }
        let resized = scene.size != self.scene.size;
        self.scene = scene;
        self.restep(ctx);
        if resized {
            ctx.request_layout();
        }
    }

    /// The steps and their texts again, those already laid out kept.
    fn restep(&mut self, ctx: &mut WidgetCtx) {
        let theme = ctx.theme().clone();
        let (w, h) = self.scene.size;
        let new = steps(&theme, &self.scene, w as f32, h as f32);
        let mut old: HashMap<TextKey, TextLayout> = self
            .steps
            .texts
            .iter()
            .map(key)
            .zip(self.texts.drain(..))
            .collect();
        self.texts = new
            .texts
            .iter()
            .map(|s| {
                old.remove(&key(s)).unwrap_or_else(|| {
                    ctx.text_layout(&s.text, &style(s.size, s.bold, s.ink), None)
                })
            })
            .collect();
        self.steps = new;
        ctx.request_paint();
    }

    /// Opens the field over `rect` (the grid's pixels) holding `text`.
    pub fn open_field(&mut self, ctx: &mut WidgetCtx, rect: Rect, text: &str) {
        self.field.open(ctx, rect, text);
    }

    /// One send's cell under `p`: the wheel trims it there, and scrolls the view anywhere else.
    fn over_one_send(&self, p: Point) -> bool {
        self.scene.cells.iter().any(|(r, c)| {
            matches!(c, Cell::One(_))
                && Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32).contains(p)
        })
    }
}

impl Widget for MatrixView {
    fn tooltip(&self) -> Option<String> {
        self.tip.clone()
    }

    fn measure(
        &mut self,
        _: &mut zonus_ui::MeasureCtx,
        _: zonus_ui::taffy::Size<Option<f32>>,
        _: zonus_ui::taffy::Size<zonus_ui::taffy::AvailableSpace>,
    ) -> Size {
        let (w, h) = self.scene.size;
        Size::new(w as f32, h as f32)
    }

    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.steps = Steps::default();
        self.texts.clear();
        self.restep(ctx);
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        if self.field.take(ctx, action) {
            return true;
        }
        let Some(id) = crate::context_menu::chosen(action) else {
            return false;
        };
        ctx.submit(MatrixAction::Menu(id));
        true
    }

    fn layout(&mut self, ctx: &mut zonus_ui::LayoutCtx, _: Size) {
        self.field.place(ctx);
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if ctx.phase() == Phase::Capture {
            return;
        }
        let at = ctx.local(e.pos);
        if self.field.contains(at) {
            return;
        }
        let event = match e.kind {
            PointerKind::Down(b @ (PointerButton::Primary | PointerButton::Secondary))
                if !self.held =>
            {
                let context = crate::convert::context_press(b, &e.modifiers);
                if !context {
                    self.held = true;
                    ctx.capture_pointer();
                }
                MatrixAction::Press {
                    x: at.x,
                    y: at.y,
                    mods: crate::convert::mods(&e.modifiers),
                    clicks: e.click_count,
                    context,
                }
            }
            PointerKind::Move if self.held => MatrixAction::Drag { x: at.x, y: at.y },
            PointerKind::Move => MatrixAction::Hover { x: at.x, y: at.y },
            PointerKind::Up(PointerButton::Primary) if self.held => {
                self.held = false;
                ctx.release_pointer();
                MatrixAction::Release
            }
            PointerKind::Wheel { delta, .. } if self.over_one_send(at) => {
                let delta = match delta {
                    ScrollDelta::Lines(_, y) => zonus_app_core::send_level::wheel_delta(true, y),
                    ScrollDelta::Pixels(_, y) => zonus_app_core::send_level::wheel_delta(false, y),
                };
                if let Some(t) = self.wheel.take() {
                    ctx.cancel_timer(t);
                }
                self.wheel = Some(ctx.start_timer(WHEEL_REST));
                MatrixAction::Wheel {
                    x: at.x,
                    y: at.y,
                    delta,
                }
            }
            _ => return,
        };
        ctx.submit(event);
        ctx.set_handled();
    }

    fn on_capture_lost(&mut self, _: &mut EventCtx) {
        self.held = false;
    }

    fn on_timer(&mut self, ctx: &mut EventCtx, timer: zonus_ui::TimerId) {
        if self.wheel == Some(timer) {
            self.wheel = None;
            ctx.submit(MatrixAction::WheelDone);
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        for s in &self.steps.steps {
            match s {
                Step::Fill(r, c) => ctx.fill(*r, *c),
                Step::Rounded(r, radius, c) => ctx.rounded(*r, *radius, *c),
                Step::Stroke(r, radius, width, c) => ctx.stroke(
                    *r,
                    *radius,
                    zonus_ui::Border {
                        width: *width,
                        colour: *c,
                    },
                ),
                Step::Line(a, b, w, c) => ctx.line(*a, *b, *w, *c),
                Step::LevelKnob(r, v) => crate::strip_paint::paint_level_knob(ctx, *r, *v),
                Step::PanKnob(r, v) => crate::strip_paint::paint_knob(ctx, *r, *v),
                Step::Text(i, r, align) => {
                    let Some(l) = self.texts.get(*i) else {
                        continue;
                    };
                    if *align == Align::Upward {
                        // The turned box is the layout's height wide and its width tall.
                        let origin = Point::new(
                            (r.x + (r.w - l.height()) / 2.0).round(),
                            (r.bottom() - l.width()).round(),
                        );
                        ctx.push_clip(*r, 0.0);
                        ctx.text_turned(l, origin, zonus_ui::TextTurn::CounterClockwise);
                        ctx.pop_clip();
                        continue;
                    }
                    let x = match align {
                        Align::Centre => r.x + (r.w - l.width()) / 2.0,
                        _ => r.x,
                    };
                    let y = match align {
                        Align::Centre | Align::Left => r.y + (r.h - l.height()) / 2.0,
                        Align::BottomLeft => r.bottom() - l.height(),
                        Align::TopLeft | Align::Upward => r.y,
                    };
                    ctx.push_clip(*r, 0.0);
                    ctx.text(l, Point::new(x.round(), y.round()));
                    ctx.pop_clip();
                }
            }
        }
    }
}

/// The matrix in its dock panel: a scroll view over the grid.
pub struct MatrixPanel {
    pub view: WidgetId,
    pub scroll: WidgetId,
}

impl MatrixPanel {
    /// The panel inside `parent`, which becomes a flex column.
    pub fn build(ui: &mut zonus_ui::Ui, parent: WidgetId) -> Option<Self> {
        use crate::arrangement::grow;
        use zonus_ui::taffy::prelude::*;
        ui.set_style(
            parent,
            zonus_ui::taffy::Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                ..zonus_ui::taffy::Style::DEFAULT
            },
        );
        let scroll = ui.add_child_styled(
            parent,
            zonus_ui::ScrollView::new(),
            zonus_ui::taffy::Style {
                min_size: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                ..grow()
            },
        )?;
        let view = ui.add_child(scroll, MatrixView::default())?;
        Some(Self { view, scroll })
    }

    pub fn show(&self, ui: &mut zonus_ui::Ui, scene: Scene) {
        ui.with_widget::<MatrixView, _>(self.view, |w, ctx| w.set_scene(ctx, scene));
    }

    /// The tooltip for where the pointer rests (C++ `getTooltip`), as the app worked it out.
    pub fn set_tip(&self, ui: &mut zonus_ui::Ui, tip: Option<String>) {
        ui.with_widget::<MatrixView, _>(self.view, |v, _| v.tip = tip);
    }

    pub fn open_field(&self, ui: &mut zonus_ui::Ui, rect: Rect, text: &str) {
        ui.with_widget::<MatrixView, _>(self.view, |w, ctx| w.open_field(ctx, rect, text));
    }

    /// Opens the menu `rows` at the grid's point `at`; the choice comes back as
    /// `MatrixAction::Menu`.
    pub fn show_menu(
        &self,
        ui: &mut zonus_ui::Ui,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        at: Point,
        icons: &crate::icons::MenuIcons,
    ) {
        ui.with_widget::<MatrixView, _>(self.view, |_, ctx| {
            crate::context_menu::show(ctx, rows, at, icons);
        });
    }

    /// The view's action, if `action` is one.
    pub fn on_action(&self, action: &Action) -> Option<MatrixEvent> {
        if action.source != self.view {
            return None;
        }
        if let Some(n) = action.get::<NameAction>() {
            return Some(MatrixEvent::Field(n.clone()));
        }
        action
            .get::<MatrixAction>()
            .map(|a| MatrixEvent::Pointer(*a))
    }
}

/// What the matrix panel reports.
#[derive(Clone, Debug, PartialEq)]
pub enum MatrixEvent {
    Pointer(MatrixAction),
    /// The typed level or range committed or cancelled.
    Field(NameAction),
}
