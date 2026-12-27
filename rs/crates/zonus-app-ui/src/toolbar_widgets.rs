//! The toolbar's live controls that are drawn rather than written (C++ `BeatIndicatorWidget`,
//! `MeterWidget`): the beat indicator, a cell per felt beat with the current one lit, and the IN
//! and OUT meters, a caption over two bars. Each repaints only when what it shows changed, so a
//! still transport costs nothing.

use zonus_app_core::beat_indicator::BeatCell;
use zonus_app_core::meter_bars::linear_to_norm;
use zonus_app_core::pattern_editor::Accent;
use zonus_ui::{
    Border, ButtonAction, Colour, CursorIcon, EventCtx, LayoutCtx, PaintCtx, Phase, Point,
    PointerButton, PointerEvent, PointerKind, Rect, Size, TextLayout, Widget, WidgetCtx,
    WidgetState, accesskit,
};

use crate::colours::with_alpha;
use crate::settings_theme::tokens as st;
use crate::theme::tokens as t;

fn tone(ctx: &PaintCtx, token: &str) -> Colour {
    ctx.colour(token, WidgetState::default())
}

// --- the beat indicator -----------------------------------------------------------------------

#[derive(Default)]
pub struct BeatIndicator {
    cells: Vec<BeatCell>,
}

impl BeatIndicator {
    pub fn set_cells(&mut self, ctx: &mut WidgetCtx, cells: Vec<BeatCell>) {
        if cells != self.cells {
            self.cells = cells;
            ctx.request_paint();
            ctx.request_access();
        }
    }
}

/// Lit, the accent is told apart by brightness: the downbeat in the metronome's colour, an accent
/// lighter, a plain beat nearly white, and a silent beat lit dimly -- the bar is there even where
/// the click is not.
fn lit_token(a: Accent) -> &'static str {
    match a {
        Accent::Downbeat => st::BEAT_DOWNBEAT,
        Accent::Accent => t::ACCENT_LIGHT,
        Accent::Beat | Accent::Subdivision => t::TEXT_BRIGHT,
        Accent::Off => crate::mixer_skin_theme::tokens::TICK,
    }
}

impl Widget for BeatIndicator {
    fn hit_test(&self, _: Point, _: Size) -> bool {
        false
    }

    fn accessibility_role(&self) -> accesskit::Role {
        accesskit::Role::Label
    }

    /// "Beat 2 of 4", or the bar's length while nothing is lit.
    fn accessibility(&self, node: &mut accesskit::Node) {
        let n = self.cells.len();
        let text = match self.cells.iter().position(|c| c.lit) {
            Some(i) => format!("Beat {} of {n}", i + 1),
            None => format!("{n} beats"),
        };
        node.set_value(text);
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        if self.cells.is_empty() {
            return;
        }
        let size = ctx.size();
        let area = Rect::new(3.0, 6.0, size.w - 6.0, size.h - 12.0);
        let gap = 3.0;
        let n = self.cells.len() as f32;
        let cell = area.h.min((area.w - gap * (n - 1.0)) / n);
        let cy = area.y + area.h / 2.0;
        let mut x = area.x;
        for c in &self.cells {
            let r = Rect::new(x, cy - cell / 2.0, cell, cell);
            let fill = if c.lit {
                tone(ctx, lit_token(c.accent))
            } else if c.accent == Accent::Off {
                Colour::TRANSPARENT
            } else {
                tone(ctx, crate::pattern_editor_view::accent_face(c.accent))
            };
            ctx.rounded(r, 2.5, fill);
            let edge = if c.lit {
                with_alpha(tone(ctx, t::TEXT), 0.8)
            } else {
                tone(ctx, t::PAD_EDGE)
            };
            ctx.stroke(
                r,
                2.5,
                Border {
                    width: 1.0,
                    colour: edge,
                },
            );
            x += cell + gap;
        }
    }
}

// --- the IN and OUT meters --------------------------------------------------------------------

pub struct ToolbarMeter {
    caption: &'static str,
    /// In a standing toolbar: turned, its caption up its left side and its bars filling to the
    /// right. Said by the toolbar, not read off the shape: a thick bar makes a row's meter taller
    /// than it is wide.
    standing: bool,
    /// The two bars' linear levels (the transport's meter reads channels 1/2).
    levels: [f32; 2],
    text: Option<TextLayout>,
}

impl ToolbarMeter {
    pub fn new(caption: &'static str) -> Self {
        Self {
            caption,
            standing: false,
            levels: [0.0; 2],
            text: None,
        }
    }

    /// Turned, for a standing toolbar.
    pub fn standing(mut self, standing: bool) -> Self {
        self.standing = standing;
        self
    }

    /// The bars at `levels`; repainted only when one moved visibly (C++ `MeterComponent::refresh`).
    pub fn set_levels(&mut self, ctx: &mut WidgetCtx, levels: [f32; 2]) {
        let moved = (0..2).any(|i| (levels[i] - self.levels[i]).abs() > 0.0009);
        if moved {
            self.levels = levels;
            ctx.request_paint();
        }
    }

    pub fn levels(&self) -> [f32; 2] {
        self.levels
    }
}

impl Widget for ToolbarMeter {
    fn hit_test(&self, _: Point, _: Size) -> bool {
        false
    }

    fn accessibility_role(&self) -> accesskit::Role {
        accesskit::Role::Meter
    }

    fn accessibility(&self, node: &mut accesskit::Node) {
        node.set_label(self.caption);
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let ink = ctx.theme().colour(t::TEXT_MUTED, WidgetState::default());
        let style = crate::arrangement_strips::style(10.0, false, ink);
        self.text = Some(ctx.text_layout(self.caption, &style, None));
        ctx.request_paint();
    }

    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.text = None;
        ctx.request_layout();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let size = ctx.size();
        let colours = [t::METER_TROUGH, t::METER_LOW, t::METER_MID, t::METER_HIGH]
            .map(|token| tone(ctx, token));
        if self.standing {
            // Turned: the caption up the left side, two bars a 2 px gap apart filling rightwards.
            if let Some(l) = &self.text {
                // The turned text's box, top left: as wide as the line is tall, centred down.
                let origin = Point::new(0.0, ((size.h - l.width()) / 2.0).round());
                ctx.text_turned(l, origin, zonus_ui::TextTurn::CounterClockwise);
            }
            let area = Rect::new(13.0, 1.0, (size.w - 14.0).max(0.0), size.h - 2.0);
            let bar_h = ((area.h - 2.0) / 2.0).floor().max(2.0);
            for (i, lin) in self.levels.iter().enumerate() {
                let y = area.y + i as f32 * (bar_h + 2.0);
                let bar = Rect::new(area.x, y, area.w, bar_h);
                let norm = linear_to_norm(*lin);
                crate::strip_paint::paint_bar_across(ctx, bar, norm, *lin >= 1.0, colours);
            }
            return;
        }
        if let Some(l) = &self.text {
            ctx.text(l, Point::new(((size.w - l.width()) / 2.0).round(), 0.0));
        }
        // Under the caption, two bars a 2 px gap apart.
        let area = Rect::new(1.0, 13.0, size.w - 2.0, (size.h - 14.0).max(0.0));
        let bar_w = ((area.w - 2.0) / 2.0).floor().max(2.0);
        for (i, lin) in self.levels.iter().enumerate() {
            let x = area.x + i as f32 * (bar_w + 2.0);
            let bar = Rect::new(x, area.y, bar_w, area.h);
            crate::strip_paint::paint_bar(ctx, bar, linear_to_norm(*lin), *lin >= 1.0, colours);
        }
    }
}

/// A written read-out's room that runs a command on a click (C++ `ReadoutWidget` with its click
/// action): it reports a button's press, so the toolbar's buttons carry it out.
#[derive(Default)]
pub struct ClickableRoom;

impl Widget for ClickableRoom {
    fn layout_with_taffy(&self) -> bool {
        true
    }

    fn on_hover(&mut self, ctx: &mut EventCtx, hovered: bool) {
        ctx.set_cursor(hovered.then_some(CursorIcon::Pointer));
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if ctx.phase() == Phase::Capture {
            return;
        }
        if let PointerKind::Up(PointerButton::Primary) = e.kind {
            ctx.submit(ButtonAction::Pressed { clicks: 1 });
            ctx.set_handled();
        } else if let PointerKind::Down(PointerButton::Primary) = e.kind {
            ctx.set_handled();
        }
    }

    fn accessibility_role(&self) -> accesskit::Role {
        accesskit::Role::Button
    }
}
