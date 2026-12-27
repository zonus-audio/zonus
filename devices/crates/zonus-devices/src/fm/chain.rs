//! The effects chain as a list: one row per module in the order it runs, lit while it is on, with its
//! place (Insert or Send) as a badge. A row dragged up or down moves the module; a click chooses the
//! module whose controls are shown; a click on the badge moves it between the chain and the bus.
//! Data in, pixels out: the editor turns the moves into the slot parameters.

use zonus_ui::{
    Border, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind, Rect,
    Size, TextLayout, Widget, WidgetCtx,
};

use super::params::{FX_MODULES, FX_NAMES};
use super::widgets::{Palette, text_in};

/// What a row says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainRow {
    pub module: usize,
    pub on: bool,
    pub send: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainAction {
    /// Module `m` was chosen.
    Chosen(usize),
    /// The row at position `from` was dropped at position `to`.
    Moved { from: usize, to: usize },
    /// Module `m`'s place was flipped.
    Place(usize),
}

pub const ROW_H: f32 = 25.0;
const BADGE_W: f32 = 40.0;

pub struct ChainView {
    rows: Vec<ChainRow>,
    selected: usize,
    dragging: Option<(usize, f32)>,
    layouts: Vec<(TextLayout, TextLayout)>,
}

impl ChainView {
    pub fn new(rows: Vec<ChainRow>, selected: usize) -> Self {
        Self {
            rows,
            selected,
            dragging: None,
            layouts: Vec::new(),
        }
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, rows: Vec<ChainRow>, selected: usize) {
        if rows != self.rows || selected != self.selected {
            self.rows = rows;
            self.selected = selected;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    pub fn rows(&self) -> &[ChainRow] {
        &self.rows
    }

    /// Row `i`'s rectangle, and its badge's.
    pub fn row_rect(i: usize, size: Size) -> Rect {
        Rect::new(0.0, i as f32 * ROW_H, size.w, ROW_H - 2.0)
    }

    pub fn badge_rect(i: usize, size: Size) -> Rect {
        let r = Self::row_rect(i, size);
        Rect::new(r.x + r.w - BADGE_W - 4.0, r.y + 3.0, BADGE_W, r.h - 6.0)
    }

    fn row_at(&self, y: f32) -> usize {
        ((y / ROW_H).floor().max(0.0) as usize).min(self.rows.len().saturating_sub(1))
    }
}

impl Widget for ChainView {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.layouts = self
            .rows
            .iter()
            .map(|r| {
                (
                    text_in(
                        ctx,
                        FX_NAMES[r.module.min(FX_MODULES - 1)],
                        12.0,
                        if r.on { pal.text } else { pal.text_dim },
                    ),
                    text_in(
                        ctx,
                        if r.send { "Send" } else { "Insert" },
                        10.0,
                        pal.text_dim,
                    ),
                )
            })
            .collect();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                let i = self.row_at(p.y);
                if i >= self.rows.len() {
                    return;
                }
                if Self::badge_rect(i, size).contains(p) {
                    ctx.submit(ChainAction::Place(self.rows[i].module));
                } else {
                    self.dragging = Some((i, p.y));
                    ctx.capture_pointer();
                    ctx.submit(ChainAction::Chosen(self.rows[i].module));
                }
                ctx.set_handled();
            }
            PointerKind::Move => {
                if self.dragging.is_some() {
                    ctx.request_paint();
                    ctx.set_handled();
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if let Some((from, y0)) = self.dragging.take() {
                    ctx.release_pointer();
                    let to = self.row_at(p.y);
                    if to != from && (p.y - y0).abs() > ROW_H * 0.5 {
                        ctx.submit(ChainAction::Moved { from, to });
                    }
                    ctx.request_paint();
                    ctx.set_handled();
                }
            }
            _ => {}
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        for (i, row) in self.rows.iter().enumerate() {
            let r = Self::row_rect(i, size);
            let chosen = row.module == self.selected;
            ctx.rounded(
                r,
                3.0,
                if chosen {
                    pal.marker.with_alpha(60)
                } else {
                    pal.panel
                },
            );
            // A lamp: lit while the module is on.
            let lamp = Rect::new(r.x + 8.0, r.y + r.h / 2.0 - 4.0, 8.0, 8.0);
            ctx.rounded(lamp, 4.0, if row.on { pal.marker } else { pal.well });
            if let Some((name, place)) = self.layouts.get(i) {
                ctx.text(
                    name,
                    Point::new(r.x + 24.0, (r.y + (r.h - name.height()) / 2.0).round()),
                );
                let b = Self::badge_rect(i, size);
                ctx.rounded(
                    b,
                    3.0,
                    if row.send {
                        pal.marker.with_alpha(110)
                    } else {
                        pal.well
                    },
                );
                ctx.text(
                    place,
                    Point::new(
                        (b.x + (b.w - place.width()) / 2.0).round(),
                        (b.y + (b.h - place.height()) / 2.0).round(),
                    ),
                );
            }
            ctx.stroke(
                r,
                3.0,
                Border {
                    width: 1.0,
                    colour: if chosen { pal.marker } else { pal.divider },
                },
            );
        }
        if let Some((from, _)) = self.dragging {
            let r = Self::row_rect(from, size);
            ctx.stroke(
                r,
                3.0,
                Border {
                    width: 2.0,
                    colour: pal.text,
                },
            );
        }
    }
}
