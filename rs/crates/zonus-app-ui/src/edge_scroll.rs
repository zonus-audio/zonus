//! A held drag at a strip's edge scrolls the arrangement (`auto_scroll`): while the pointer stays
//! in the border, a step every 40 ms -- the scroll, then the drag again at the same point, so the
//! gesture follows the content moving under a still pointer. The timer runs only while it scrolls.

use std::time::Duration;

use zonus_app_core::auto_scroll;
use zonus_app_core::keys::Mods;
use zonus_ui::{EventCtx, Point, TimerId};

use crate::arrangement_strips::ArrangementAction;

#[derive(Default)]
pub struct EdgeScroll {
    /// The pointer's last place in the strip, and the modifiers held.
    last: Option<(Point, Mods)>,
    timer: Option<TimerId>,
}

impl EdgeScroll {
    /// The held pointer moved to `at`.
    pub fn moved(&mut self, ctx: &mut EventCtx, at: Point, mods: Mods) {
        self.last = Some((at, mods));
        if self.timer.is_none() && self.step(ctx) != (0.0, 0.0) {
            self.timer = Some(ctx.start_timer(Duration::from_millis(auto_scroll::STEP_MS)));
        }
    }

    fn step(&self, ctx: &EventCtx) -> (f32, f32) {
        let Some((at, _)) = self.last else {
            return (0.0, 0.0);
        };
        let s = ctx.size();
        auto_scroll::step(at.x, at.y, s.w, s.h)
    }

    /// A timer fired: one step if it is this one and the pointer is still in the border. True when
    /// the timer was this one's.
    pub fn tick(&mut self, ctx: &mut EventCtx, timer: TimerId) -> bool {
        if self.timer != Some(timer) {
            return false;
        }
        self.timer = None;
        let (dx, dy) = self.step(ctx);
        let Some((at, mods)) = self.last else {
            return true;
        };
        if (dx, dy) == (0.0, 0.0) {
            return true;
        }
        ctx.submit(ArrangementAction::Scroll { dx, dy });
        ctx.submit(ArrangementAction::LaneDrag {
            x: at.x,
            y: at.y,
            mods,
        });
        self.timer = Some(ctx.start_timer(Duration::from_millis(auto_scroll::STEP_MS)));
        true
    }

    /// The drag ended.
    pub fn stop(&mut self, ctx: &mut EventCtx) {
        if let Some(t) = self.timer.take() {
            ctx.cancel_timer(t);
        }
        self.last = None;
    }
}
