//! The corner above the header column (C++ `ArrangementPanel::paintHiddenTracksButton`): the
//! arrangement's track layout named on the left -- "Tracks" muted for the default, a saved one in
//! the accent -- and, when tracks are hidden, a control on the right that counts them and peeks at
//! them. A right-click opens the layout menu; a layout's name is typed over its caption.

use zonus_app_core::clip_menu::MenuRow;
use zonus_app_core::tracks_corner::Corner;
use zonus_ui::{
    EventCtx, LayoutCtx, PaintCtx, Phase, Point, PointerButton, PointerEvent, PointerKind, Rect,
    Size, TextLayout, Widget, WidgetCtx,
};

use crate::arrangement_strips::{ArrangementAction, colour, style};
use crate::colours::with_alpha;
use crate::theme::tokens as t;

/// While typing, the field may run over the hidden control (C++ `minWidth` 140).
const FIELD_MIN_W: f32 = 140.0;

#[derive(Default)]
pub struct TracksCorner {
    corner: Corner,
    caption: Option<TextLayout>,
    hidden: Option<TextLayout>,
    size: Size,
    name: crate::name_field::NameField,
}

impl TracksCorner {
    pub fn set_corner(&mut self, ctx: &mut WidgetCtx, corner: Corner) {
        if corner == self.corner && self.caption.is_some() {
            return;
        }
        self.corner = corner;
        self.lay(ctx);
        ctx.request_paint();
    }

    fn lay(&mut self, ctx: &mut WidgetCtx) {
        let theme = ctx.theme().clone();
        let ink = |token| theme.colour(token, zonus_ui::WidgetState::default());
        let c = &self.corner;
        let caption = if c.named {
            ink(t::ACCENT)
        } else {
            ink(t::TEXT_MUTED)
        };
        self.caption = Some(ctx.text_layout(&c.layout, &style(10.5, c.named, caption), None));
        let on = if c.peeking {
            ink(t::LANE_EDGE)
        } else {
            ink(t::TEXT)
        };
        self.hidden = (c.hidden.as_ref()).map(|h| ctx.text_layout(h, &style(10.5, true, on), None));
    }

    /// The hidden control's rect: the corner's right, as wide as it may be (none in a narrow one).
    fn button(&self) -> Option<Rect> {
        let Size { w, h } = self.size;
        if w < 60.0 {
            return None;
        }
        let bw = (w - 12.0).min(108.0);
        Some(Rect::new(w - 6.0 - bw, 5.0, bw, h - 10.0))
    }

    /// Where the layout's caption stands: left of the hidden control.
    fn caption_area(&self) -> Rect {
        let Size { w, h } = self.size;
        let right = self.button().map_or(w - 8.0, |b| b.x - 6.0);
        Rect::new(8.0, 5.0, (right - 8.0).max(0.0), h - 10.0)
    }

    /// Opens the field over the caption, holding `text`.
    pub fn open_name(&mut self, ctx: &mut WidgetCtx, text: &str) {
        let a = self.caption_area();
        let rect = Rect::new(a.x, a.y, a.w.max(FIELD_MIN_W), a.h);
        self.name.open(ctx, rect, text);
    }

    /// The layout menu at the corner's point `at`; the choice comes back as
    /// `ArrangementAction::CornerMenu`.
    pub fn show_menu(
        &mut self,
        ctx: &mut WidgetCtx,
        rows: &[MenuRow],
        at: Point,
        icons: &crate::icons::MenuIcons,
    ) {
        crate::context_menu::show(ctx, rows, at, icons);
    }
}

impl Widget for TracksCorner {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.lay(ctx);
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &zonus_ui::Action) -> bool {
        if self.name.take(ctx, action) {
            return true;
        }
        let Some(id) = crate::context_menu::chosen(action) else {
            return false;
        };
        ctx.submit(ArrangementAction::CornerMenu(id));
        true
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        self.size = size;
        self.name.place(ctx);
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let local = ctx.local(e.pos);
        if self.name.contains(local) || ctx.phase() == Phase::Capture {
            return;
        }
        let inside = |r: Rect| {
            local.x >= r.x && local.x < r.x + r.w && local.y >= r.y && local.y < r.y + r.h
        };
        match e.kind {
            PointerKind::Down(PointerButton::Secondary) => {
                ctx.submit(ArrangementAction::CornerContext {
                    x: local.x,
                    y: local.y,
                });
                ctx.set_handled();
            }
            PointerKind::Down(PointerButton::Primary)
                if self.corner.hidden.is_some() && self.button().is_some_and(inside) =>
            {
                ctx.submit(ArrangementAction::CornerPeek);
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.fill(Rect::new(0.0, 0.0, w, h), colour(ctx, t::HEADER));
        let Some(b) = self.button() else { return };
        if let Some(c) = &self.caption {
            let a = self.caption_area();
            ctx.push_clip(a, 0.0);
            ctx.text(c, Point::new(a.x, a.y + ((a.h - c.height()) / 2.0).round()));
            ctx.pop_clip();
        }
        let Some(text) = &self.hidden else { return };
        let fill = if self.corner.peeking {
            with_alpha(colour(ctx, t::PIP_MUTE), 0.85)
        } else {
            colour(ctx, t::HEADER_ROW)
        };
        ctx.rounded(b, 3.0, fill);
        let border = zonus_ui::Border {
            width: 1.0,
            colour: colour(ctx, t::DIVIDER),
        };
        ctx.stroke(b, 3.0, border);
        ctx.text(
            text,
            Point::new(
                b.x + ((b.w - text.width()) / 2.0).round(),
                b.y + ((b.h - text.height()) / 2.0).round(),
            ),
        );
    }
}
