//! Two pads to drag on: the custom algorithm as a grid (a row per operator modulated, a column per
//! operator modulating, the diagonal its own feedback, the last column its level at the output), and
//! the morph's square (the patch at the bottom left, B, C and D at the other corners). Data in, pixels
//! out: the editor turns a drag into the parameters.

use zonus_ui::{
    Border, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind, Rect,
    Size, TextLayout, Widget, WidgetCtx,
};

use super::core::NUM_OPERATORS;
use super::widgets::{Palette, text_in};

/// A drag on a pad: its cell (the grid's `to * 7 + column`, the morph's 0) and where.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PadDrag {
    Begin(usize),
    Set(usize, f32, f32),
    End(usize),
}

const COLUMNS: usize = NUM_OPERATORS + 1;
const HEAD: f32 = 18.0;

/// The custom algorithm's grid: `cells[to * 7 + c]`, `c` 0..6 the operator modulating and 6 the
/// output, each 0..1.
pub struct AlgoGrid {
    cells: Vec<f32>,
    dragging: Option<(usize, f32, f32)>,
    labels: Vec<TextLayout>,
}

impl AlgoGrid {
    pub fn new(cells: Vec<f32>) -> Self {
        Self {
            cells,
            dragging: None,
            labels: Vec::new(),
        }
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, cells: Vec<f32>) {
        if cells != self.cells {
            self.cells = cells;
            ctx.request_paint();
        }
    }

    pub fn cell_rect(cell: usize, size: Size) -> Rect {
        let (row, col) = (cell / COLUMNS, cell % COLUMNS);
        let w = (size.w - HEAD) / COLUMNS as f32;
        let h = (size.h - HEAD) / NUM_OPERATORS as f32;
        Rect::new(
            HEAD + col as f32 * w + 1.0,
            HEAD + row as f32 * h + 1.0,
            w - 2.0,
            h - 2.0,
        )
    }
}

impl Widget for AlgoGrid {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let mut labels: Vec<TextLayout> = (1..=NUM_OPERATORS)
            .map(|n| text_in(ctx, &n.to_string(), 11.0, pal.text_dim))
            .collect();
        labels.push(text_in(ctx, "OUT", 10.0, pal.text_dim));
        self.labels = labels;
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                if let Some(c) =
                    (0..self.cells.len()).find(|c| Self::cell_rect(*c, size).contains(p))
                {
                    self.dragging = Some((c, p.y, self.cells[c]));
                    ctx.capture_pointer();
                    ctx.submit(PadDrag::Begin(c));
                    ctx.set_handled();
                }
            }
            PointerKind::Move => {
                if let Some((c, y0, v0)) = self.dragging {
                    // 120 pixels up for the whole range.
                    let v = (v0 + (y0 - p.y) / 120.0).clamp(0.0, 1.0);
                    ctx.submit(PadDrag::Set(c, v, 0.0));
                    ctx.set_handled();
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if let Some((c, ..)) = self.dragging.take() {
                    ctx.release_pointer();
                    ctx.submit(PadDrag::End(c));
                    ctx.set_handled();
                }
            }
            _ => {}
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        ctx.fill(ctx.bounds(), pal.panel);
        for (c, v) in self.cells.iter().enumerate() {
            let r = Self::cell_rect(c, size);
            let (row, col) = (c / COLUMNS, c % COLUMNS);
            let colour = if col == NUM_OPERATORS {
                pal.carrier
            } else if col == row {
                pal.marker
            } else {
                pal.modulator
            };
            ctx.rounded(r, 2.0, pal.well);
            if *v > 0.0 {
                ctx.rounded(r, 2.0, colour.with_alpha((40.0 + 200.0 * v) as u8));
            }
            ctx.stroke(
                r,
                2.0,
                Border {
                    width: 1.0,
                    colour: pal.divider,
                },
            );
        }
        let probe = Size::new(size.w, size.h);
        for (i, l) in self.labels.iter().enumerate() {
            let top = Self::cell_rect(i.min(COLUMNS - 1), probe);
            ctx.text(
                l,
                Point::new((top.x + (top.w - l.width()) / 2.0).round(), 2.0),
            );
            if i < NUM_OPERATORS {
                let left = Self::cell_rect(i * COLUMNS, probe);
                ctx.text(
                    l,
                    Point::new(4.0, (left.y + (left.h - l.height()) / 2.0).round()),
                );
            }
        }
    }
}

/// The morph's square: the position as a point, the corners named.
pub struct MorphPad {
    at: (f32, f32),
    dragging: bool,
    corners: Vec<TextLayout>,
}

impl MorphPad {
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            at: (x, y),
            dragging: false,
            corners: Vec::new(),
        }
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, x: f32, y: f32) {
        if (x, y) != self.at {
            self.at = (x, y);
            ctx.request_paint();
        }
    }

    fn area(size: Size) -> Rect {
        Rect::new(10.0, 10.0, size.w - 20.0, size.h - 20.0)
    }

    fn position(p: Point, size: Size) -> (f32, f32) {
        let a = Self::area(size);
        (
            ((p.x - a.x) / a.w).clamp(0.0, 1.0),
            (1.0 - (p.y - a.y) / a.h).clamp(0.0, 1.0),
        )
    }

    /// Where `(x, y)` lands on a pad of `size`.
    pub fn point_for(x: f32, y: f32, size: Size) -> Point {
        let a = Self::area(size);
        Point::new(a.x + a.w * x, a.y + a.h * (1.0 - y))
    }
}

impl Widget for MorphPad {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.corners = ["A", "B", "C", "D"]
            .iter()
            .map(|c| text_in(ctx, c, 12.0, pal.text))
            .collect();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                self.dragging = true;
                ctx.capture_pointer();
                ctx.submit(PadDrag::Begin(0));
                let (x, y) = Self::position(p, size);
                ctx.submit(PadDrag::Set(0, x, y));
                ctx.set_handled();
            }
            PointerKind::Move if self.dragging => {
                let (x, y) = Self::position(p, size);
                ctx.submit(PadDrag::Set(0, x, y));
                ctx.set_handled();
            }
            PointerKind::Up(PointerButton::Primary) if self.dragging => {
                self.dragging = false;
                ctx.release_pointer();
                ctx.submit(PadDrag::End(0));
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let a = Self::area(size);
        ctx.fill(ctx.bounds(), pal.panel);
        ctx.rounded(a, 4.0, pal.well);
        ctx.stroke(
            a,
            4.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        let spots = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
        for (l, (x, y)) in self.corners.iter().zip(spots) {
            let c = Self::point_for(x, y, size);
            // Kept inside the pad (a pad laid out smaller than a label has nowhere to put it).
            let at = Point::new(
                (c.x - l.width() / 2.0)
                    .min(size.w - l.width() - 2.0)
                    .max(2.0),
                (c.y - l.height() / 2.0)
                    .min(size.h - l.height() - 2.0)
                    .max(2.0),
            );
            ctx.text(l, at);
        }
        let p = Self::point_for(self.at.0, self.at.1, size);
        ctx.rounded(Rect::new(p.x - 7.0, p.y - 7.0, 14.0, 14.0), 7.0, pal.marker);
    }
}
