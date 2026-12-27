//! The graphic EQ's mini view (C++ `GraphicEqDevice::paintMiniView`): the curve the bands add up
//! to on the device's own +-12 dB (not the parametric's +-24: side by side in a strip, a graphic EQ
//! at full tilt would read as a ripple), 20 Hz to 20 kHz. The whole width is grabbable: the band
//! nearest the pointer in log frequency is the one dragged.

use zonus_device_sdk::{EditorContext, MiniView};
use zonus_device_ui::mini::{MiniPicture, PictureMiniView};
use zonus_ui::{PaintCtx, Point, Rect, Size};

use super::{DEF, MAX_GAIN_DB, gain, response_db, type_of};
use crate::crossover::editor::ACCENT_LIGHT;
use crate::eq::mini::{gain_db, gain_y, interior, log_hz, paint_curve};

pub fn make() -> Box<dyn MiniView> {
    Box::new(PictureMiniView::<GraphicEqMini>::new(
        GraphicEqMini::default,
    ))
}

const LO: f32 = 20.0;
const HI: f32 = 20_000.0;

#[derive(Clone, Debug, Default)]
pub struct GraphicEqMini {
    params: Vec<f64>,
    rate: f64,
}

impl MiniPicture for GraphicEqMini {
    fn update(&mut self, device: &EditorContext) {
        self.params = crate::gate::values_of(device);
        self.rate = device.sample_rate().unwrap_or(48_000.0);
    }

    fn paint(&self, ctx: &mut PaintCtx) {
        if self.params.is_empty() {
            return;
        }
        let f = interior(ctx.size());
        paint_curve(ctx, f, gain_y(f, MAX_GAIN_DB, 0.0), ACCENT_LIGHT, |x| {
            gain_y(
                f,
                MAX_GAIN_DB,
                response_db(&self.params, log_hz(f, LO, HI, x), self.rate),
            )
        });
    }

    fn handle_at(&self, size: Size, at: Point) -> Option<i32> {
        if self.params.is_empty() || !Rect::new(0.0, 0.0, size.w, size.h).contains(at) {
            return None;
        }
        let hz = log_hz(interior(size), LO, HI, at.x).max(1.0);
        let ty = type_of(&self.params);
        (0..ty.count)
            .min_by(|a, b| {
                let d = |i: usize| (ty.bands[i].hz.ln() - hz.ln()).abs();
                d(*a).total_cmp(&d(*b))
            })
            .map(|i| i as i32)
    }

    fn drag_to(&self, handle: i32, size: Size, at: Point) -> Vec<(&'static str, f64)> {
        if handle < 0 || handle as usize >= type_of(&self.params).count {
            return Vec::new();
        }
        let db = gain_db(interior(size), MAX_GAIN_DB, at.y).clamp(-MAX_GAIN_DB, MAX_GAIN_DB);
        vec![(DEF.params[gain(handle as usize)].key, f64::from(db))]
    }
}
