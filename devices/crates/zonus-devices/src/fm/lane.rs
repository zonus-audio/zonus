//! The arpeggiator's step lane as sixteen columns: a box at the top says what the step does (on, a
//! rest, a tie) and a click cycles it; the bar is its level, dragged up or down; under it the ratchet
//! and the octave, each cycled by a click. Steps past the lane's length are drawn faint. Data in,
//! pixels out: the editor turns the actions into parameters.

use zonus_ui::{
    Border, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind, Rect,
    Size, TextLayout, Widget, WidgetCtx,
};

use super::widgets::{Palette, text_in};

/// One step as the lane shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneCell {
    /// 0 on, 1 rest, 2 tie.
    pub kind: usize,
    pub level: f32,
    pub ratchet: i32,
    pub octave: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LaneAction {
    Kind(usize),
    Ratchet(usize),
    Octave(usize),
    LevelBegin(usize),
    Level(usize, f32),
    LevelEnd(usize),
}

const KIND_H: f32 = 18.0;
const ROW_H: f32 = 16.0;

pub struct LaneView {
    cells: Vec<LaneCell>,
    length: usize,
    dragging: Option<usize>,
    labels: Vec<[TextLayout; 3]>,
}

impl LaneView {
    pub fn new(cells: Vec<LaneCell>, length: usize) -> Self {
        Self {
            cells,
            length,
            dragging: None,
            labels: Vec::new(),
        }
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, cells: Vec<LaneCell>, length: usize) {
        if cells != self.cells || length != self.length {
            self.cells = cells;
            self.length = length;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    fn column(&self, size: Size) -> f32 {
        size.w / self.cells.len().max(1) as f32
    }

    /// Step `n`'s kind box, level bar area, ratchet cell and octave cell.
    pub fn regions(n: usize, size: Size, count: usize) -> [Rect; 4] {
        let w = size.w / count.max(1) as f32;
        let x = n as f32 * w + 2.0;
        let inner = w - 4.0;
        [
            Rect::new(x, 0.0, inner, KIND_H),
            Rect::new(x, KIND_H + 3.0, inner, size.h - KIND_H - 6.0 - 2.0 * ROW_H),
            Rect::new(x, size.h - 2.0 * ROW_H, inner, ROW_H - 1.0),
            Rect::new(x, size.h - ROW_H, inner, ROW_H - 1.0),
        ]
    }

    fn level_at(&self, n: usize, y: f32, size: Size) -> f32 {
        let bar = Self::regions(n, size, self.cells.len())[1];
        (1.0 - (y - bar.y) / bar.h).clamp(0.0, 1.0)
    }
}

impl Widget for LaneView {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.labels = self
            .cells
            .iter()
            .map(|c| {
                [
                    text_in(ctx, ["ON", "REST", "TIE"][c.kind.min(2)], 9.0, pal.text),
                    text_in(ctx, &format!("x{}", c.ratchet), 9.0, pal.text),
                    text_in(ctx, &format!("{:+}", c.octave), 9.0, pal.text),
                ]
            })
            .collect();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let n = ((p.x / self.column(size)).floor().max(0.0) as usize).min(self.cells.len() - 1);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                let [kind, bar, ratchet, octave] = Self::regions(n, size, self.cells.len());
                if kind.contains(p) {
                    ctx.submit(LaneAction::Kind(n));
                } else if ratchet.contains(p) {
                    ctx.submit(LaneAction::Ratchet(n));
                } else if octave.contains(p) {
                    ctx.submit(LaneAction::Octave(n));
                } else if bar.contains(p) {
                    self.dragging = Some(n);
                    ctx.capture_pointer();
                    ctx.submit(LaneAction::LevelBegin(n));
                    ctx.submit(LaneAction::Level(n, self.level_at(n, p.y, size)));
                } else {
                    return;
                }
                ctx.set_handled();
            }
            PointerKind::Move => {
                if let Some(d) = self.dragging {
                    ctx.submit(LaneAction::Level(d, self.level_at(d, p.y, size)));
                    ctx.set_handled();
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if let Some(d) = self.dragging.take() {
                    ctx.release_pointer();
                    ctx.submit(LaneAction::LevelEnd(d));
                    ctx.set_handled();
                }
            }
            _ => {}
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        for (n, c) in self.cells.iter().enumerate() {
            let active = n < self.length;
            let fade = |col: zonus_ui::Colour| if active { col } else { col.with_alpha(60) };
            let [kind, bar, ratchet, octave] = Self::regions(n, size, self.cells.len());
            ctx.rounded(
                kind,
                3.0,
                fade(match c.kind {
                    0 => pal.marker.with_alpha(130),
                    2 => pal.carrier.with_alpha(130),
                    _ => pal.well,
                }),
            );
            ctx.rounded(bar, 2.0, pal.panel);
            if c.kind != 1 {
                let h = bar.h * c.level.clamp(0.0, 1.0);
                ctx.rounded(
                    Rect::new(bar.x, bar.y + bar.h - h, bar.w, h),
                    2.0,
                    fade(if c.level >= 0.9 {
                        pal.carrier
                    } else {
                        pal.marker
                    }),
                );
            }
            ctx.stroke(
                bar,
                2.0,
                Border {
                    width: 1.0,
                    colour: pal.divider,
                },
            );
            for r in [ratchet, octave] {
                ctx.rounded(r, 2.0, pal.well);
            }
            if let Some(l) = self.labels.get(n) {
                for (t, r) in l.iter().zip([kind, ratchet, octave]) {
                    ctx.text(
                        t,
                        Point::new(
                            (r.x + (r.w - t.width()) / 2.0).round(),
                            (r.y + (r.h - t.height()) / 2.0).round(),
                        ),
                    );
                }
            }
        }
    }
}
