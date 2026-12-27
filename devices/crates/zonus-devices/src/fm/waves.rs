//! The operator's wave as one choice of twelve, each drawn as its shape: the first round's four
//! (`opNwave`) and the extended eight (`opNwavex`) are two parameters, but a person picks one wave.
//! The index here is the engine's (`Operator::process_wave`): 0-3 the first round's, 4-11 the rest.

use zonus_ui::{
    Border, EventCtx, Key, KeyEvent, LayoutCtx, NamedKey, PaintCtx, Point, PointerButton,
    PointerEvent, PointerKind, Rect, Size, TextLayout, Widget, WidgetCtx,
};

use super::params as p;
use super::widgets::{Palette, text_in};

pub const COUNT: usize = 12;

/// Each wave's name, as the tooltip and the operator's card say it.
pub const NAMES: [&str; COUNT] = [
    "Sine",
    "Half Sine",
    "Abs Sine",
    "Double Sine",
    "Half Double",
    "Abs Double",
    "Quarter",
    "Quarter Double",
    "Saw",
    "Square",
    "Triangle",
    "Noise",
];

/// The same, short enough for a tile.
const SHORT: [&str; COUNT] = [
    "Sine", "Half", "Abs", "Double", "Half 2x", "Abs 2x", "Quarter", "Qtr 2x", "Saw", "Square",
    "Tri", "Noise",
];

/// The wave an operator plays, from its two parameters: an extended wave replaces the first round's,
/// "DX" (0) leaves it. As `device::build_config` reads them.
pub fn effective(values: &[f64], op: usize) -> usize {
    match values[p::OP1_WAVEX + op].round().clamp(0.0, 8.0) as usize {
        0 => values[p::OP1_WAVE + op].round().clamp(0.0, 3.0) as usize,
        x => 3 + x,
    }
}

/// The parameters that make operator `op` play `wave`: a first-round wave clears the extended one;
/// an extended wave leaves the first round's as it is (it is not heard).
pub fn changes_for(op: usize, wave: usize) -> Vec<(usize, f64)> {
    if wave < 4 {
        vec![(p::OP1_WAVE + op, wave as f64), (p::OP1_WAVEX + op, 0.0)]
    } else {
        vec![(p::OP1_WAVEX + op, (wave - 3) as f64)]
    }
}

/// The wave's shape at `x` (0..1 of a cycle), -1..1, as the engine plays it (the band-limiting of
/// the saw and the square aside; the noise a fixed pattern).
pub fn shape(wave: usize, x: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let s = (tau * x).sin();
    let s2 = (2.0 * tau * x).sin();
    let first_half = x < 0.5;
    match wave {
        1 => s.max(0.0),
        2 => s.abs(),
        3 => s2,
        4 => {
            if first_half {
                s2
            } else {
                0.0
            }
        }
        5 => {
            if first_half {
                s2.abs()
            } else {
                0.0
            }
        }
        6 => {
            if x.rem_euclid(0.5) < 0.25 {
                s.abs()
            } else {
                0.0
            }
        }
        7 => {
            if first_half && (2.0 * x).rem_euclid(0.5) < 0.25 {
                s2.abs()
            } else {
                0.0
            }
        }
        8 => 2.0 * x - 1.0,
        9 => {
            if first_half {
                1.0
            } else {
                -1.0
            }
        }
        10 => 1.0 - 4.0 * (x - 0.5).abs(),
        11 => {
            let n = (x * 40.0) as u32;
            let h = n
                .wrapping_mul(2_654_435_761)
                .rotate_left(13)
                .wrapping_mul(40_503);
            (h >> 8) as f32 / (1u32 << 23) as f32 - 1.0
        }
        _ => s,
    }
}

/// The shape drawn into `r`, one cycle, with a dim centre line.
pub fn draw(ctx: &mut PaintCtx, r: Rect, wave: usize, colour: zonus_ui::Colour) {
    let pal = Palette::of(ctx.theme());
    let mid = r.y + r.h / 2.0;
    ctx.line(
        Point::new(r.x, mid),
        Point::new(r.x + r.w, mid),
        1.0,
        pal.divider,
    );
    // A vertical edge (the saw's fall, the square's steps) needs points on both sides of it.
    let steps = 96;
    let points: Vec<Point> = (0..=steps)
        .map(|i| {
            let x = (i as f32 / steps as f32).min(0.9999);
            Point::new(
                r.x + r.w * i as f32 / steps as f32,
                mid - shape(wave, x) * r.h / 2.0,
            )
        })
        .collect();
    ctx.polyline(&points, 1.5, colour);
}

/// A wave was chosen: the engine's index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaveChosen(pub usize);

pub struct WavePicker {
    selected: usize,
    /// The size of the last paint, for the tooltip's tile.
    size: Size,
    caption: Option<TextLayout>,
    labels: Vec<TextLayout>,
}

const COLUMNS: usize = 6;
const CAPTION_H: f32 = 16.0;

impl WavePicker {
    pub fn new(selected: usize) -> Self {
        Self {
            selected: selected.min(COUNT - 1),
            size: Size::new(0.0, 0.0),
            caption: None,
            labels: Vec::new(),
        }
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, selected: usize) {
        let selected = selected.min(COUNT - 1);
        if selected != self.selected {
            self.selected = selected;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Wave `i`'s tile in a picker of `size`.
    pub fn tile(i: usize, size: Size) -> Rect {
        let rows = COUNT.div_ceil(COLUMNS);
        let w = size.w / COLUMNS as f32;
        let h = (size.h - CAPTION_H).max(1.0) / rows as f32;
        Rect::new(
            (i % COLUMNS) as f32 * w + 1.0,
            CAPTION_H + (i / COLUMNS) as f32 * h + 1.0,
            (w - 2.0).max(1.0),
            (h - 2.0).max(1.0),
        )
    }

    fn at(p: Point, size: Size) -> Option<usize> {
        (0..COUNT).find(|i| Self::tile(*i, size).contains(p))
    }
}

impl Widget for WavePicker {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    /// Left and right step through the waves, up and down jump a row.
    fn on_key(&mut self, ctx: &mut EventCtx, e: &KeyEvent) {
        if !e.is_press() {
            return;
        }
        let s = self.selected;
        let next = match &e.key {
            Key::Named(NamedKey::ArrowRight) => (s + 1).min(COUNT - 1),
            Key::Named(NamedKey::ArrowLeft) => s.saturating_sub(1),
            Key::Named(NamedKey::ArrowDown) => (s + COLUMNS).min(COUNT - 1),
            Key::Named(NamedKey::ArrowUp) => s.saturating_sub(COLUMNS),
            Key::Named(NamedKey::Home) => 0,
            Key::Named(NamedKey::End) => COUNT - 1,
            _ => return,
        };
        ctx.set_handled();
        if next != s {
            ctx.submit(WaveChosen(next));
        }
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if e.kind != PointerKind::Down(PointerButton::Primary) {
            return;
        }
        if let Some(i) = Self::at(ctx.local(e.pos), ctx.size()) {
            ctx.submit(WaveChosen(i));
            ctx.set_handled();
        }
    }

    fn tooltip_at(&self, p: Point) -> Option<String> {
        Self::at(p, self.size).map(|i| NAMES[i].to_string())
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.caption = Some(text_in(ctx, "WAVE", 12.0, pal.text_dim));
        self.labels = SHORT
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let colour = if i == self.selected {
                    pal.text
                } else {
                    pal.text_dim
                };
                text_in(ctx, l, 10.0, colour)
            })
            .collect();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        self.size = size;
        if let Some(c) = &self.caption {
            ctx.text(c, Point::new(((size.w - c.width()) / 2.0).round(), 0.0));
        }
        for i in 0..COUNT {
            let r = Self::tile(i, size);
            let lit = i == self.selected;
            // After the component design: every tile a well, the chosen one edged and drawn in the
            // knobs' blue, the others' shapes in the label's grey.
            ctx.rounded(r, 4.0, pal.well);
            if lit {
                ctx.stroke(
                    r,
                    4.0,
                    Border {
                        width: 1.2,
                        colour: pal.accent,
                    },
                );
            }
            let label_h = 12.0;
            let picture = Rect::new(
                r.x + 6.0,
                r.y + 4.0,
                r.w - 12.0,
                (r.h - label_h - 7.0).max(2.0),
            );
            draw(ctx, picture, i, if lit { pal.accent } else { pal.text_dim });
            if let Some(l) = self.labels.get(i) {
                let at = Point::new(
                    (r.x + (r.w - l.width()) / 2.0).round(),
                    r.y + r.h - label_h - 1.0,
                );
                ctx.text(l, at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shapes_are_the_engines_waves() {
        // The sine's peak, the half sine silent in its second half, the double at twice the rate,
        // the saw rising, the square's two levels, the triangle's peak at the middle.
        assert!((shape(0, 0.25) - 1.0).abs() < 1e-5);
        assert_eq!(shape(1, 0.75), 0.0);
        assert!((shape(3, 0.125) - 1.0).abs() < 1e-5);
        assert_eq!(shape(4, 0.75), 0.0);
        assert_eq!(shape(6, 0.3), 0.0);
        assert!(shape(6, 0.2) > 0.9);
        assert!(shape(8, 0.1) < shape(8, 0.9));
        assert_eq!((shape(9, 0.2), shape(9, 0.7)), (1.0, -1.0));
        assert!((shape(10, 0.5) - 1.0).abs() < 1e-5);
        for w in 0..COUNT {
            for i in 0..100 {
                let v = shape(w, i as f32 / 100.0);
                assert!((-1.0..=1.0).contains(&v), "wave {w} at {i}: {v}");
            }
        }
    }

    #[test]
    fn the_two_parameters_read_and_write_as_one_wave() {
        let mut values = vec![0.0; p::COUNT];
        for wave in 0..COUNT {
            for (i, v) in changes_for(2, wave) {
                values[i] = v;
            }
            assert_eq!(effective(&values, 2), wave);
        }
    }
}
