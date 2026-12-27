//! The grip along the header column's right edge, from the corner down to the scroll bar: a drag
//! makes the column wider or narrower for every track at once, a double click puts its default
//! width back. A layer over the whole panel that is hit, and drawn, only in the column's last
//! pixels. It reports; the width is the app's.

use zonus_app_core::header_width::GRIP;
use zonus_ui::{
    CursorIcon, EventCtx, PaintCtx, Phase, Point, PointerButton, PointerEvent, PointerKind, Rect,
    Size, Widget, WidgetCtx,
};

use crate::arrangement_strips::{ArrangementAction, colour, wheel};
use crate::theme::tokens as t;

pub struct ColumnGrip {
    /// The column's width: the grip is its last pixels.
    width: f32,
    held: bool,
    hovered: bool,
}

impl ColumnGrip {
    pub fn new(width: f32) -> Self {
        Self {
            width,
            held: false,
            hovered: false,
        }
    }

    pub fn set_width(&mut self, ctx: &mut WidgetCtx, width: f32) {
        if width != self.width {
            self.width = width;
            ctx.request_paint();
        }
    }
}

impl Widget for ColumnGrip {
    fn hit_test(&self, p: Point, _: Size) -> bool {
        p.x >= self.width - GRIP && p.x < self.width
    }

    fn on_hover(&mut self, ctx: &mut EventCtx, hovered: bool) {
        self.hovered = hovered;
        ctx.set_cursor(hovered.then_some(CursorIcon::EwResize));
        ctx.request_paint();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if ctx.phase() == Phase::Capture {
            return;
        }
        let x = e.pos.x;
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                self.held = true;
                ctx.capture_pointer();
                ctx.submit(ArrangementAction::ColumnPress {
                    x,
                    clicks: e.click_count,
                });
                ctx.request_paint();
                ctx.set_handled();
            }
            PointerKind::Move if self.held => {
                ctx.submit(ArrangementAction::ColumnDrag { x });
                ctx.set_handled();
            }
            PointerKind::Up(PointerButton::Primary) if self.held => {
                self.held = false;
                ctx.release_pointer();
                ctx.submit(ArrangementAction::ColumnRelease);
                ctx.request_paint();
                ctx.set_handled();
            }
            // The wheel scrolls as over the headers beside it.
            _ => {
                let at: Point = ctx.local(e.pos);
                wheel(ctx, e, at);
            }
        }
    }

    fn on_capture_lost(&mut self, ctx: &mut EventCtx) {
        if std::mem::take(&mut self.held) {
            ctx.submit(ArrangementAction::ColumnRelease);
            ctx.request_paint();
        }
    }

    fn tooltip(&self) -> Option<String> {
        Some("Drag to resize the track headers; double-click for the default width".into())
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        if self.held || self.hovered {
            let h = ctx.size().h;
            let accent = colour(ctx, t::ACCENT);
            ctx.fill(Rect::new(self.width - 2.0, 0.0, 2.0, h), accent);
        }
    }
}
