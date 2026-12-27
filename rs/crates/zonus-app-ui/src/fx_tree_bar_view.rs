//! The FX chain panel's tree bar (C++ `FxChainPanel::paintTreeBar`): one chip per FX tree and a
//! "+", painted rather than made of buttons because the set changes with the track. It measures
//! the chips' labels for the app, which lays the bar out (`fx_tree_bar::TreeBar`) and hit-tests it.

use zonus_app_core::fx_chain_panel::FxScene;
use zonus_app_core::geometry::Rect as CoreRect;
use zonus_app_core::menu_rows::MenuRow;
use zonus_ui::{
    Border, EventCtx, LayoutCtx, PaintCtx, Phase, Point, PointerButton, PointerEvent, PointerKind,
    Rect, Size, Widget, WidgetCtx,
};

use crate::fx_panel::{FxAction, colour, rect, token};
use crate::fx_theme::tokens as t;
use crate::text_cache::{TextCache, wanted};

#[derive(Default)]
pub struct FxTreeBarView {
    scene: FxScene,
    texts: TextCache,
    laid: Option<FxAction>,
}

impl FxTreeBarView {
    pub fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: &FxScene) {
        if scene.tree_labels == self.scene.tree_labels
            && scene.chips == self.scene.chips
            && scene.add_tree == self.scene.add_tree
            && scene.has_track == self.scene.has_track
        {
            return;
        }
        let theme = ctx.theme().clone();
        let (text, muted) = (token(&theme, t::TEXT), token(&theme, t::TEXT_MUTED));
        let list: Vec<_> = scene
            .tree_labels
            .iter()
            .flat_map(|l| [wanted(l, 10.0, false, text), wanted(l, 10.0, false, muted)])
            .collect();
        self.texts.keep(ctx, list);
        self.scene = scene.clone();
        let size = ctx.size();
        self.report(ctx, size);
        ctx.request_paint();
    }

    /// The chips are as wide as their labels: the bar's row and those widths go to the app, which
    /// lays the bar out, whenever either changed.
    fn report(&mut self, ctx: &mut WidgetCtx, size: Size) {
        let text = token(ctx.theme(), t::TEXT);
        let widths: Vec<i32> = self
            .scene
            .tree_labels
            .iter()
            .map(|l| {
                self.texts
                    .get(l, 10.0, false, text)
                    .map_or(0, |t| t.width().ceil() as i32)
            })
            .collect();
        let laid = FxAction::TreeBarLaid {
            row: CoreRect::new(0, 0, size.w as i32, size.h as i32),
            widths,
        };
        if self.laid.as_ref() != Some(&laid) {
            self.laid = Some(laid.clone());
            ctx.submit(laid);
        }
    }

    /// Reports its row and chip widths again at the next layout: a new model behind it knows none.
    pub fn report_again(&mut self, ctx: &mut WidgetCtx) {
        self.laid = None;
        ctx.request_layout();
    }

    /// Opens a tree's menu at the bar's point `at`; the choice comes back as `FxAction::TreeMenu`.
    pub fn show_menu(&mut self, ctx: &mut WidgetCtx, rows: &[MenuRow], at: Point) {
        crate::context_menu::show(ctx, rows, at, &Default::default());
    }
}

impl Widget for FxTreeBarView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        // Laid-out text carries its colour: the labels again, in the new inks.
        let scene = std::mem::take(&mut self.scene);
        self.set_scene(ctx, &scene);
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &zonus_ui::Action) -> bool {
        let Some(id) = crate::context_menu::chosen(action) else {
            return false;
        };
        ctx.submit(FxAction::TreeMenu(id));
        true
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        self.report(ctx, size);
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if ctx.phase() == Phase::Capture {
            return;
        }
        let PointerKind::Down(button @ (PointerButton::Primary | PointerButton::Secondary)) =
            e.kind
        else {
            return;
        };
        let at = ctx.local(e.pos);
        ctx.submit(FxAction::TreeBarPress {
            x: at.x.round() as i32,
            y: at.y.round() as i32,
            popup: button == PointerButton::Secondary,
        });
        ctx.set_handled();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.fill(Rect::new(0.0, 0.0, w, h), colour(ctx, t::GROUND));
        if !self.scene.has_track {
            return;
        }
        let (text, muted) = (colour(ctx, t::TEXT), colour(ctx, t::TEXT_MUTED));
        for c in &self.scene.chips {
            let r = rect(c.bounds);
            let ground = if c.selected {
                t::BLOCK_SELECTED
            } else {
                t::BLOCK
            };
            ctx.rounded(r, 3.0, colour(ctx, ground));
            let (edge, width) = if c.selected {
                (t::ACCENT, 1.4)
            } else {
                (t::EDGE, 1.0)
            };
            let border = Border {
                width,
                colour: colour(ctx, edge),
            };
            ctx.stroke(r, 3.0, border);
            // A disabled tree is dimmed rather than hidden: it is still there, and still yours.
            let ink = if c.enabled { text } else { muted };
            let inner = Rect::new(r.x + 5.0, r.y, r.w - 10.0, r.h);
            self.texts
                .draw(ctx, &c.label, inner, 10.0, false, ink, true);
        }
        if let Some(a) = self.scene.add_tree {
            let (cx, cy) = ((a.x + a.w / 2) as f32, (a.y + a.h / 2) as f32);
            let link = colour(ctx, t::LINK);
            ctx.line(
                Point::new(cx - 4.0, cy),
                Point::new(cx + 4.0, cy),
                1.2,
                link,
            );
            ctx.line(
                Point::new(cx, cy - 4.0),
                Point::new(cx, cy + 4.0),
                1.2,
                link,
            );
        }
    }
}
