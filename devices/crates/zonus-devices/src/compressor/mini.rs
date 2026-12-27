//! The compressor's mini view (C++ `Compressor::paintMiniView`): the transfer curve alone over the
//! unity diagonal, -60 to 0 dB on both axes, the operating point riding it, and the two handles of
//! the editor: the knee sets the threshold, the curve's right-hand end the ratio.

use zonus_device_sdk::{EditorContext, MiniView};
use zonus_device_ui::mini::{MiniPicture, PictureMiniView};
use zonus_device_ui::parts::Palette;
use zonus_ui::{PaintCtx, Point, Rect, Size};

use super::{DETECTOR_SLOT, KNEE, MAKEUP, RATIO, THRESHOLD, transfer_db};

pub fn make() -> Box<dyn MiniView> {
    Box::new(PictureMiniView::<CompressorMini>::new(
        CompressorMini::default,
    ))
}

const LO: f32 = -60.0;
const HI: f32 = 0.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct CompressorMini {
    threshold: f32,
    ratio: f32,
    makeup: f32,
    knee: f32,
    detector_db: f32,
    gain_reduction_db: f32,
}

/// The picture's interior: the area 1.5 px in (C++ `mini::interior`).
fn interior(size: Size) -> Rect {
    Rect::new(1.5, 1.5, size.w - 3.0, size.h - 3.0)
}

impl CompressorMini {
    fn x_for(f: Rect, db: f32) -> f32 {
        f.x + (db - LO) / (HI - LO) * f.w
    }

    fn y_for(f: Rect, db: f32) -> f32 {
        f.y + f.h - (db - LO) / (HI - LO) * f.h
    }

    fn db_at_x(f: Rect, x: f32) -> f32 {
        LO + (x - f.x) / f.w * (HI - LO)
    }

    fn db_at_y(f: Rect, y: f32) -> f32 {
        LO + (f.y + f.h - y) / f.h * (HI - LO)
    }

    fn transfer(&self, db: f32) -> f32 {
        transfer_db(db, self.threshold, self.ratio, self.makeup, self.knee)
    }

    fn point_at(&self, f: Rect, db: f32) -> Point {
        Point::new(Self::x_for(f, db), Self::y_for(f, self.transfer(db)))
    }
}

impl MiniPicture for CompressorMini {
    fn update(&mut self, device: &EditorContext) {
        self.threshold = device.value(THRESHOLD) as f32;
        self.ratio = device.value(RATIO) as f32;
        self.makeup = device.value(MAKEUP) as f32;
        self.knee = device.value(KNEE) as f32;
        self.detector_db = device.meter(DETECTOR_SLOT);
        self.gain_reduction_db = device.gain_reduction_db();
    }

    fn is_live(&self) -> bool {
        true
    }

    fn paint(&self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let f = interior(ctx.size());
        ctx.line(
            Point::new(f.x, f.y + f.h),
            Point::new(f.x + f.w, f.y),
            1.0,
            pal.faint.with_alpha(115),
        );
        let columns = (f.w as usize).max(2);
        let pts: Vec<Point> = (0..columns)
            .map(|i| {
                let t = i as f32 / (columns - 1) as f32;
                let x = f.x + t * f.w;
                let y = Self::y_for(f, self.transfer(Self::db_at_x(f, x)));
                Point::new(x, y.clamp(f.y, f.y + f.h))
            })
            .collect();
        ctx.polyline(&pts, 1.4, pal.accent);
        if self.detector_db > -100.0 {
            let in_db = self.detector_db.clamp(LO, HI);
            let out_db = (in_db + self.gain_reduction_db + self.makeup).clamp(LO, HI);
            let r = (ctx.size().w.min(ctx.size().h) * 0.08).clamp(1.5, 3.5);
            let (x, y) = (Self::x_for(f, in_db), Self::y_for(f, out_db));
            ctx.rounded(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r), r, pal.play);
        }
    }

    fn handle_at(&self, size: Size, at: Point) -> Option<i32> {
        let f = interior(size);
        let radius = (size.w.min(size.h) * 0.22).clamp(4.0, 9.0);
        let near = |p: Point| ((p.x - at.x).powi(2) + (p.y - at.y).powi(2)).sqrt() <= radius;
        if near(self.point_at(f, self.threshold.clamp(LO, HI))) {
            Some(0)
        } else if near(self.point_at(f, 0.0)) {
            Some(1)
        } else {
            None
        }
    }

    fn drag_to(&self, handle: i32, size: Size, at: Point) -> Vec<(&'static str, f64)> {
        let f = interior(size);
        match handle {
            0 => vec![("threshold", f64::from(Self::db_at_x(f, at.x)))],
            1 => {
                let over = 0.0 - self.threshold;
                let above = Self::db_at_y(f, at.y) - self.makeup - self.threshold;
                if over > 0.01 && above > 0.01 {
                    vec![("ratio", f64::from(over / above))]
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        }
    }
}
