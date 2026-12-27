//! Modulation by dragging, as the modern synthesisers do it: a modulation source is a chip that can be
//! picked up and dropped on a knob, which makes a route of the matrix; a knob that is modulated wears a
//! ring showing how far, in the source's colour. Data in, pixels out: the editor decides what a drop
//! means and which rings to draw.

use zonus_ui::{
    Border, Colour, DRAG_DISTANCE, DragData, DragOver, DragPreview, DropEffect, EventCtx,
    LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind, Rect, Size, TextLayout,
    Widget, WidgetCtx,
};

use super::widgets::{Palette, text_in};

/// What a chip carries while dragged: its source's index in `MOD_SOURCES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModSourceDrag(pub usize);

/// A source was dropped on the zone at `at` (the zone's own coordinates).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModDropped {
    pub source: usize,
    pub at: Point,
}

/// The colour a source is drawn in: its chip and the rings it makes.
pub fn source_colour(source: usize) -> Colour {
    match source {
        1 | 2 => Colour::rgb(0x6EC8FF),
        3 | 4 => Colour::rgb(0xE8C35A),
        10..=13 => Colour::rgb(0x3FC6B0),
        _ => Colour::rgb(0xC08AF0),
    }
}

/// A source to pick up.
pub struct ModChip {
    label: &'static str,
    source: usize,
    pressed_at: Option<Point>,
    layout: Option<TextLayout>,
}

impl ModChip {
    pub fn new(label: &'static str, source: usize) -> Self {
        Self {
            label,
            source,
            pressed_at: None,
            layout: None,
        }
    }

    pub fn source(&self) -> usize {
        self.source
    }
}

impl Widget for ModChip {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.layout = Some(text_in(ctx, self.label, 11.0, pal.text));
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let p = ctx.local(e.pos);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                self.pressed_at = Some(p);
                ctx.capture_pointer();
                ctx.set_handled();
            }
            PointerKind::Move => {
                if let Some(at) = self.pressed_at
                    && (p.x - at.x).hypot(p.y - at.y) >= DRAG_DISTANCE
                {
                    self.pressed_at = None;
                    let data = DragData::new(ModSourceDrag(self.source))
                        .allow(&[DropEffect::Copy, DropEffect::Move]);
                    let preview = DragPreview::new(ModChip::new(self.label, self.source));
                    ctx.start_drag(data, Some(preview));
                    ctx.set_handled();
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if self.pressed_at.take().is_some() {
                    ctx.release_pointer();
                    ctx.set_handled();
                }
            }
            _ => {}
        }
    }

    fn measure(
        &mut self,
        _: &mut zonus_ui::MeasureCtx,
        known: zonus_ui::taffy::Size<Option<f32>>,
        _: zonus_ui::taffy::Size<zonus_ui::taffy::AvailableSpace>,
    ) -> Size {
        Size::new(known.width.unwrap_or(52.0), known.height.unwrap_or(22.0))
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let b = ctx.bounds();
        let c = source_colour(self.source);
        ctx.rounded(b, 4.0, c.with_alpha(60));
        ctx.stroke(
            b,
            4.0,
            Border {
                width: 1.0,
                colour: c,
            },
        );
        if let Some(l) = &self.layout {
            ctx.text(
                l,
                Point::new(
                    ((b.w - l.width()) / 2.0).round(),
                    ((b.h - l.height()) / 2.0).round(),
                ),
            );
        }
    }
}

/// A modulated knob's ring: where its dial's centre is (the zone's coordinates), where its value
/// sits (0..1 of the travel), how far the routes take it (a fraction of the travel, signed), and
/// in which colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub centre: Point,
    pub at: f32,
    pub depth: f32,
    /// A source that swings both ways (an LFO, the key, random) moves the value either side.
    pub bipolar: bool,
    pub colour: Colour,
}

/// The dial's radius a ring sits just outside of, and the knob's sweep either side of the top.
const RING_RADIUS: f32 = 27.0;
const HALF_SWEEP: f32 = 2.30;

/// The pages of controls a source can be dropped on, laid out as a column; it draws the rings
/// under its children, outside the dials.
#[derive(Default)]
pub struct ModZone {
    rings: Vec<Ring>,
    over: bool,
}

impl ModZone {
    pub fn set_rings(&mut self, ctx: &mut WidgetCtx, rings: Vec<Ring>) {
        if rings != self.rings {
            self.rings = rings;
            ctx.request_paint();
        }
    }

    pub fn rings(&self) -> &[Ring] {
        &self.rings
    }
}

impl Widget for ModZone {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout_with_taffy(&self) -> bool {
        true
    }

    fn on_drag_over(&mut self, ctx: &mut EventCtx, over: &DragOver) -> DropEffect {
        if over.data.get::<ModSourceDrag>().is_none() {
            return DropEffect::None;
        }
        if !self.over {
            self.over = true;
            ctx.request_paint();
        }
        over.proposed
    }

    fn on_drag_leave(&mut self, ctx: &mut EventCtx) {
        self.over = false;
        ctx.request_paint();
    }

    fn on_drop(&mut self, ctx: &mut EventCtx, data: &DragData, pos: Point, _: DropEffect) -> bool {
        self.over = false;
        ctx.request_paint();
        let Some(ModSourceDrag(source)) = data.get::<ModSourceDrag>().copied() else {
            return false;
        };
        ctx.submit(ModDropped { source, at: pos });
        true
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        if self.over {
            ctx.stroke(
                ctx.bounds(),
                4.0,
                Border {
                    width: 1.0,
                    colour: pal.divider,
                },
            );
        }
        for r in &self.rings {
            // The travel's track, faint, then the part the routes move over, bright.
            let arc = |from: f32, to: f32| -> Vec<Point> {
                let steps = 24;
                (0..=steps)
                    .map(|i| {
                        let t = from + (to - from) * i as f32 / steps as f32;
                        let a = -HALF_SWEEP + t.clamp(0.0, 1.0) * 2.0 * HALF_SWEEP;
                        Point::new(
                            r.centre.x + RING_RADIUS * a.sin(),
                            r.centre.y - RING_RADIUS * a.cos(),
                        )
                    })
                    .collect()
            };
            ctx.polyline(&arc(0.0, 1.0), 1.0, pal.well);
            let from = if r.bipolar { r.at - r.depth } else { r.at };
            ctx.polyline(&arc(from, r.at + r.depth), 3.0, r.colour);
        }
    }
}

/// Where the dial of a knob laid out in `rect` is centred: the toolkit's knob is 48 px under an
/// 18 px caption, its block centred in its cell.
pub fn dial_centre(rect: Rect) -> Point {
    const CAPTION: f32 = 18.0;
    const KNOB: f32 = 48.0;
    const READ_OUT: f32 = 20.0;
    const GAP: f32 = 4.0;
    let block = CAPTION + GAP + KNOB + GAP + READ_OUT;
    let top = ((rect.h - block) / 2.0).max(0.0).round() + CAPTION + GAP;
    Point::new(rect.x + rect.w / 2.0, rect.y + top + KNOB / 2.0)
}
