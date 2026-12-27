//! The parametric EQ's mini view (C++ `ParametricEQ::paintMiniView`): the response alone, the
//! editor's own axes (10 Hz to 30 kHz, +-24 dB), what is in circuit as set (not the dynamic bands'
//! movement: a mixer slot is read for the setting), and every band switched on a handle that drags
//! its frequency and gain. The graphic EQ draws its curve with the same helpers.

use zonus_device_sdk::{EditorContext, MiniView};
use zonus_device_ui::mini::{MiniPicture, PictureMiniView};
use zonus_device_ui::parts::Palette;
use zonus_ui::{Colour, PaintCtx, Point, Rect, Size};

use super::{DEF, FREQ, GAIN, MAX_BANDS, MAX_HZ, MIN_HZ, band, is_on, param, response_db};
use crate::crossover::editor::ACCENT_LIGHT;

pub fn make() -> Box<dyn MiniView> {
    Box::new(PictureMiniView::<EqMini>::new(EqMini::default))
}

/// The picture's interior: the area 1.5 px in (C++ `mini::interior`).
pub fn interior(size: Size) -> Rect {
    Rect::new(1.5, 1.5, size.w - 3.0, size.h - 3.0)
}

/// How close counts as grabbing a handle, scaled to the picture.
pub fn grab_radius(size: Size) -> f32 {
    (size.w.min(size.h) * 0.22).clamp(4.0, 9.0)
}

/// A log axis from `lo` to `hi` across `f`: x for a frequency and back.
pub fn log_x(f: Rect, lo: f32, hi: f32, hz: f32) -> f32 {
    f.x + (hz.clamp(lo, hi).ln() - lo.ln()) / (hi.ln() - lo.ln()) * f.w
}

pub fn log_hz(f: Rect, lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - f.x) / f.w.max(1.0)).clamp(0.0, 1.0);
    (lo.ln() + t * (hi.ln() - lo.ln())).exp()
}

/// A gain axis of +-`range` dB down `f`.
pub fn gain_y(f: Rect, range: f32, db: f32) -> f32 {
    f.y + (range - db.clamp(-range, range)) / (2.0 * range) * f.h
}

pub fn gain_db(f: Rect, range: f32, y: f32) -> f32 {
    range - ((y - f.y) / f.h.max(1.0)).clamp(0.0, 1.0) * 2.0 * range
}

/// The reference line and the curve `y_at(x)` with its fill to `base` (C++ `mini::drawReferenceLine`
/// and `drawCurveWithFill`).
pub fn paint_curve(
    ctx: &mut PaintCtx,
    f: Rect,
    base: f32,
    colour: Colour,
    y_at: impl Fn(f32) -> f32,
) {
    let pal = Palette::of(ctx.theme());
    ctx.fill(
        Rect::new(f.x, base.floor(), f.w, 1.0),
        pal.faint.with_alpha(90),
    );
    let columns = (f.w as usize).max(2);
    let mut pts = Vec::with_capacity(columns);
    for i in 0..columns {
        let x = f.x + i as f32 / (columns - 1) as f32 * f.w;
        let y = y_at(x).clamp(f.y, f.y + f.h);
        let (top, h) = if y < base {
            (y, base - y)
        } else {
            (base, y - base)
        };
        ctx.fill(Rect::new(x, top, 1.0, h), colour.with_alpha(56));
        pts.push(Point::new(x, y));
    }
    ctx.polyline(&pts, 1.4, colour);
}

#[derive(Clone, Debug, Default)]
pub struct EqMini {
    params: Vec<f64>,
    rate: f64,
}

impl EqMini {
    fn pos(&self, f: Rect, b: usize) -> Point {
        let s = band(&self.params, b);
        Point::new(
            log_x(f, MIN_HZ, MAX_HZ, s.freq_hz),
            gain_y(f, 24.0, s.gain_db),
        )
    }
}

impl MiniPicture for EqMini {
    fn update(&mut self, device: &EditorContext) {
        self.params = crate::gate::values_of(device);
        self.rate = device.sample_rate().unwrap_or(48_000.0);
    }

    fn paint(&self, ctx: &mut PaintCtx) {
        if self.params.is_empty() {
            return;
        }
        let f = interior(ctx.size());
        paint_curve(ctx, f, gain_y(f, 24.0, 0.0), ACCENT_LIGHT, |x| {
            let hz = log_hz(f, MIN_HZ, MAX_HZ, x);
            gain_y(
                f,
                24.0,
                response_db(&self.params, hz, self.rate, true, None),
            )
        });
    }

    fn handle_at(&self, size: Size, at: Point) -> Option<i32> {
        let f = interior(size);
        let mut best = None;
        let mut best_d = grab_radius(size);
        for b in (0..MAX_BANDS).filter(|b| is_on(&self.params, *b)) {
            let p = self.pos(f, b);
            let d = ((p.x - at.x).powi(2) + (p.y - at.y).powi(2)).sqrt();
            if d <= best_d {
                best_d = d;
                best = Some(b as i32);
            }
        }
        best
    }

    fn drag_to(&self, handle: i32, size: Size, at: Point) -> Vec<(&'static str, f64)> {
        let b = handle as usize;
        if handle < 0 || b >= MAX_BANDS || !is_on(&self.params, b) {
            return Vec::new();
        }
        let f = interior(size);
        let (freq, gain) = (&DEF.params[param(b, FREQ)], &DEF.params[param(b, GAIN)]);
        vec![
            (
                freq.key,
                freq.sanitise(f64::from(log_hz(f, MIN_HZ, MAX_HZ, at.x))),
            ),
            (gain.key, gain.sanitise(f64::from(gain_db(f, 24.0, at.y)))),
        ]
    }
}
