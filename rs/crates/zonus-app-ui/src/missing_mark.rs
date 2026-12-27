//! The look of something that is THERE but cannot be played (C++ `missingmark`): a clip whose
//! media is gone, a device this machine cannot make. One painter, so the arrangement, the FX panel
//! and the mixer say it the same way: the lane's own ground, hatched in the danger colour so it
//! cannot pass for a working thing, a dark-red outline. The words on it are each view's (their
//! text layouts are their own); the tag saying what is wrong is in `fx_theme`'s `MISSING_TAG`.

use zonus_ui::{Border, PaintCtx, Point, Rect};

use crate::fx_panel::colour;
use crate::fx_theme::tokens as t;
use crate::fx_view::faded;

/// Something THERE that cannot be played (C++ `missingmark::paintBody`): the lane's own ground,
/// hatched in the danger colour so it cannot pass for a working thing, and a dark-red outline.
pub(crate) fn paint_body(ctx: &mut PaintCtx, r: Rect, corner: f32, alpha: f32) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    ctx.rounded(r, corner, faded(colour(ctx, t::MISSING_GROUND), alpha));
    // Lines rising left to right, every 9 px along the bottom edge, each cut to the box.
    let hatch = faded(colour(ctx, t::MISSING_HATCH), alpha);
    let (left, right, bottom, h) = (r.x, r.right(), r.bottom(), r.h);
    let mut x = left - h;
    while x < right {
        let (x0, x1) = (x.max(left), (x + h).min(right));
        if x1 > x0 {
            let (a, b) = (
                Point::new(x0, bottom - (x0 - x)),
                Point::new(x1, bottom - (x1 - x)),
            );
            ctx.line(a, b, 1.0, hatch);
        }
        x += 9.0;
    }
    let edge = faded(colour(ctx, t::MISSING_EDGE), alpha);
    let inner = Rect::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0);
    ctx.stroke(
        inner,
        corner,
        Border {
            width: 1.4,
            colour: edge,
        },
    );
}
