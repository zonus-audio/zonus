//! The delay's mini view (C++ `DelayDevice::paintMiniView`): the hit and its audible repeats as
//! impulses, each `mix * feedback^(n-1)` high, spread evenly: what the echoes do, not when.

use zonus_device_sdk::{EditorContext, MiniView};
use zonus_device_ui::mini::{MiniPicture, PictureMiniView};
use zonus_ui::{Colour, PaintCtx, Rect};

use super::{FEEDBACK, MIX, audible_passes};
use crate::crossover::editor::ACCENT_LIGHT;
use crate::eq::mini::interior;

pub fn make() -> Box<dyn MiniView> {
    Box::new(PictureMiniView::<DelayMini>::new(DelayMini::default))
}

/// Impulses at (position 0..1, height 0..1) along `f`'s bottom (C++ `mini::drawImpulses`).
pub fn paint_impulses(ctx: &mut PaintCtx, f: Rect, taps: &[(f32, f32)], colour: Colour) {
    for (pos, height) in taps {
        if !(0.0..=1.0).contains(pos) {
            continue;
        }
        let x = f.x + pos * (f.w - 1.0);
        let h = (height.clamp(0.0, 1.0) * f.h).max(1.0);
        ctx.fill(Rect::new(x, f.y + f.h - h, 1.5, h), colour);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DelayMini {
    feedback: f32,
    mix: f32,
}

impl MiniPicture for DelayMini {
    fn update(&mut self, device: &EditorContext) {
        self.feedback = device.value(FEEDBACK) as f32;
        self.mix = device.value(MIX) as f32;
    }

    fn paint(&self, ctx: &mut PaintCtx) {
        let f = interior(ctx.size());
        let n = audible_passes(self.feedback, self.mix, 0.012, 32).max(1);
        let mut taps = vec![(0.0f32, 1.0f32)];
        for r in 1..=n {
            let amp = (self.mix * self.feedback.powi(r - 1)).clamp(0.0, 1.0);
            taps.push((r as f32 / (n + 1) as f32, amp));
        }
        paint_impulses(ctx, f, &taps, ACCENT_LIGHT);
    }
}
