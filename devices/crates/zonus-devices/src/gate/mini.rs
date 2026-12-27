//! The mini view of the gate, the ducker and the expander (C++ `GateEngine::paintMiniView`): the
//! attenuation each detector level gets, -60 to 0 dB on both axes, under a line at unity; the
//! operating point (live); two handles, the threshold half way down the drop and the range at a
//! fixed way into the plateau (left for the gate, right for the ducker).

use zonus_device_sdk::{EditorContext, MiniView};
use zonus_device_ui::mini::{MiniPicture, PictureMiniView};
use zonus_device_ui::parts::Palette;
use zonus_ui::{PaintCtx, Point, Rect, Size};

use super::{DETECTOR_SLOT, Law, RANGE, THRESHOLD, values_of};

pub fn make_gate() -> Box<dyn MiniView> {
    Box::new(PictureMiniView::<GateMini>::new(|| {
        GateMini::new(Law::Gate)
    }))
}

pub fn make_ducker() -> Box<dyn MiniView> {
    Box::new(PictureMiniView::<GateMini>::new(|| {
        GateMini::new(Law::Ducker)
    }))
}

pub fn make_expander() -> Box<dyn MiniView> {
    Box::new(PictureMiniView::<GateMini>::new(|| {
        GateMini::new(Law::Expander)
    }))
}

const LO: f32 = -60.0;
const HI: f32 = 0.0;

pub struct GateMini {
    law: Law,
    params: Vec<f64>,
    detector_db: f32,
    gain_reduction_db: f32,
}

fn interior(size: Size) -> Rect {
    Rect::new(1.5, 1.5, size.w - 3.0, size.h - 3.0)
}

fn x_for(f: Rect, db: f32) -> f32 {
    f.x + (db - LO) / (HI - LO) * f.w
}

fn y_for(f: Rect, db: f32) -> f32 {
    f.y + f.h - (db - LO) / (HI - LO) * f.h
}

impl GateMini {
    pub fn new(law: Law) -> Self {
        Self {
            law,
            params: Vec::new(),
            detector_db: -100.0,
            gain_reduction_db: 0.0,
        }
    }

    fn at(&self, k: usize, fallback: f32) -> f32 {
        self.params.get(k).map_or(fallback, |v| *v as f32)
    }

    /// Where RANGE is grabbed: a fixed way into the plateau the device holds down.
    fn range_probe_db(&self) -> f32 {
        if self.law.ducking() { -6.0 } else { -54.0 }
    }
}

impl MiniPicture for GateMini {
    fn update(&mut self, device: &EditorContext) {
        self.params = values_of(device);
        self.detector_db = device.meter(DETECTOR_SLOT);
        self.gain_reduction_db = device.gain_reduction_db();
    }

    fn is_live(&self) -> bool {
        true
    }

    fn paint(&self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let f = interior(ctx.size());
        let unity = y_for(f, 0.0).round();
        ctx.fill(Rect::new(f.x, unity, f.w, 1.0), pal.faint.with_alpha(115));
        if self.params.is_empty() {
            return;
        }
        let columns = (f.w as usize).max(2);
        let pts: Vec<Point> = (0..columns)
            .map(|i| {
                let t = i as f32 / (columns - 1) as f32;
                let x = f.x + t * f.w;
                let db = LO + t * (HI - LO);
                let y = y_for(f, self.law.target_db(&self.params, db, false));
                Point::new(x, y.clamp(f.y, f.y + f.h))
            })
            .collect();
        ctx.polyline(&pts, 1.4, pal.accent);
        if self.detector_db > -100.0 {
            let (x, y) = (
                x_for(f, self.detector_db.clamp(LO, HI)),
                y_for(f, self.gain_reduction_db.clamp(LO, HI)),
            );
            let r = (ctx.size().w.min(ctx.size().h) * 0.08).clamp(1.5, 3.5);
            ctx.rounded(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r), r, pal.play);
        }
    }

    fn handle_at(&self, size: Size, at: Point) -> Option<i32> {
        let f = interior(size);
        let radius = (size.w.min(size.h) * 0.22).clamp(4.0, 9.0);
        let thr = self.at(THRESHOLD, -30.0).clamp(LO, HI);
        let range = self.at(RANGE, -40.0).clamp(LO, HI);
        let near = |p: Point| ((p.x - at.x).powi(2) + (p.y - at.y).powi(2)).sqrt() <= radius;
        let thr_at = Point::new(x_for(f, thr), (y_for(f, 0.0) + y_for(f, range)) * 0.5);
        let range_at = Point::new(x_for(f, self.range_probe_db()), y_for(f, range));
        if near(thr_at) {
            Some(0)
        } else if near(range_at) {
            Some(1)
        } else {
            None
        }
    }

    fn drag_to(&self, handle: i32, size: Size, at: Point) -> Vec<(&'static str, f64)> {
        let f = interior(size);
        match handle {
            0 => vec![("threshold", f64::from(LO + (at.x - f.x) / f.w * (HI - LO)))],
            1 => vec![(
                "range",
                f64::from(LO + (f.y + f.h - at.y) / f.h * (HI - LO)),
            )],
            _ => Vec::new(),
        }
    }
}
