//! The arrangement's ruler (split from `arrangement_strips.rs`, which keeps the lanes and the
//! playhead): the time and bar marks the scene gives it, a click or a drag on it reported as an
//! `ArrangementAction`, and a marker's or a region's name typed in place.

use zonus_app_core::arrangement::RulerScene;
use zonus_app_core::clip_menu::MenuRow;
use zonus_app_core::grid_lines::GridLineKind;
use zonus_ui::{
    CursorIcon, EventCtx, PaintCtx, Phase, Point, PointerButton, PointerEvent, PointerKind, Rect,
    Size, TextLayout, Widget, WidgetCtx, WidgetState,
};

use crate::arrangement_strips::{ArrangementAction, colour, style, vline, wheel};
use crate::colours::with_alpha;
use crate::convert::mods;
use crate::theme::tokens as t;

#[derive(Default)]
pub struct Ruler {
    scene: RulerScene,
    bars: Vec<(f32, TextLayout)>,
    meters: Vec<(f32, TextLayout)>,
    held: bool,
    /// A bar's signature being typed over its label.
    name: crate::name_field::NameField,
}

impl Ruler {
    /// Opens the menu `rows` at the ruler's point `at`; the choice comes back as
    /// `ArrangementAction::TimelineMenu`.
    pub fn show_menu(
        &mut self,
        ctx: &mut WidgetCtx,
        rows: &[MenuRow],
        at: Point,
        icons: &crate::icons::MenuIcons,
    ) {
        crate::context_menu::show(ctx, rows, at, icons);
    }

    /// Opens the field over `rect`, holding `text`.
    pub fn open_name(&mut self, ctx: &mut WidgetCtx, rect: Rect, text: &str) {
        self.name.open(ctx, rect, text);
    }

    /// The cursor over the ruler: a loop edge resizes.
    pub fn set_cursor(&mut self, ctx: &mut WidgetCtx, cursor: Option<CursorIcon>) {
        ctx.set_cursor(cursor);
    }

    pub fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: RulerScene) {
        if scene == self.scene {
            return;
        }
        let theme = ctx.theme().clone();
        let text = theme.colour(t::RULER_TEXT, WidgetState::default());
        let accent = theme.colour(t::ACCENT, WidgetState::default());
        self.bars = scene
            .bars
            .iter()
            .map(|(x, s)| (*x, ctx.text_layout(s, &style(12.0, false, text), None)))
            .collect();
        self.meters = scene
            .meters
            .iter()
            .map(|(x, s)| (*x, ctx.text_layout(s, &style(12.0, false, accent), None)))
            .collect();
        self.scene = scene;
        ctx.request_paint();
    }
}

impl Widget for Ruler {
    /// The theme changed: the text laid out in the old one's colours is laid out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        let scene = std::mem::take(&mut self.scene);
        self.set_scene(ctx, scene);
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &zonus_ui::Action) -> bool {
        crate::arrangement_timeline::timeline_action(ctx, &mut self.name, action)
    }

    fn layout(&mut self, ctx: &mut zonus_ui::LayoutCtx, _size: Size) {
        self.name.place(ctx);
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let local = ctx.local(e.pos);
        if self.name.contains(local) {
            return;
        }
        if ctx.phase() != Phase::Capture {
            let mods = mods(&e.modifiers);
            let x = local.x;
            let action = match e.kind {
                PointerKind::Down(PointerButton::Primary) => {
                    self.held = true;
                    ctx.capture_pointer();
                    Some(ArrangementAction::RulerPress {
                        x,
                        y: local.y,
                        mods,
                        clicks: e.click_count,
                    })
                }
                PointerKind::Move if self.held => Some(ArrangementAction::RulerDrag { x, mods }),
                PointerKind::Move => Some(ArrangementAction::RulerHover { x }),
                PointerKind::Up(PointerButton::Primary) if self.held => {
                    self.held = false;
                    ctx.release_pointer();
                    Some(ArrangementAction::RulerRelease { x, mods })
                }
                _ => None,
            };
            if let Some(a) = action {
                ctx.submit(a);
                if !matches!(a, ArrangementAction::RulerHover { .. }) {
                    ctx.set_handled();
                    return;
                }
            }
        }
        wheel(ctx, e, local);
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.push_clip(Rect::new(0.0, 0.0, w, h), 0.0);
        ctx.fill(Rect::new(0.0, 0.0, w, h), colour(ctx, t::RULER));
        let (sub, beat, bar) = (
            colour(ctx, t::GRID_SUB),
            colour(ctx, t::GRID_BEAT),
            colour(ctx, t::GRID_BAR),
        );
        let half = (h / 2.0).floor();
        for l in &self.scene.lines {
            match l.kind {
                GridLineKind::Sub => vline(ctx, l.x, half, h, sub),
                GridLineKind::Beat => vline(ctx, l.x, half, h, beat),
                GridLineKind::Bar => vline(ctx, l.x, 0.0, h, bar),
            }
        }
        for (x, layout) in &self.bars {
            ctx.text(layout, Point::new(x + 4.0, 2.0));
        }
        for (x, layout) in &self.meters {
            ctx.text(layout, Point::new(x + 4.0, h - layout.height() - 1.0));
        }
        if let Some((a, b)) = self.scene.looped {
            let lp = colour(ctx, t::LOOP);
            ctx.fill(Rect::new(a, 0.0, b - a, h), with_alpha(lp, 0.22));
            vline(ctx, a, 0.0, h, lp);
            vline(ctx, b, 0.0, h, lp);
            ctx.fill(Rect::new(a, 0.0, 3.0, 6.0), lp);
            ctx.fill(Rect::new(b - 2.0, 0.0, 3.0, 6.0), lp);
        }
        ctx.pop_clip();
    }
}
