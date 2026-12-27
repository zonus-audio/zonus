//! A recording drawn as it runs (C++ live record block): a record-coloured block from the record
//! point to the playhead, the take's waveform or notes in it, a line at the record point and the
//! "● Rec" caption.

use zonus_app_core::record_live::LiveBlock;
use zonus_ui::{PaintCtx, Point, Rect, TextLayout};

use crate::arrangement_strips::colour;
use crate::colours::{brighter, with_alpha};
use crate::theme::tokens as t;

/// The live blocks; `caption` is "● Rec" laid out in the record colour, 11 bold.
pub(crate) fn paint_live(ctx: &mut PaintCtx, blocks: &[LiveBlock], caption: Option<&TextLayout>) {
    if blocks.is_empty() {
        return;
    }
    let rec = colour(ctx, t::RECORD);
    let ink = colour(ctx, t::TEXT);
    for b in blocks {
        ctx.fill(Rect::new(b.x, b.y, b.w, b.h), with_alpha(rec, 0.35));
        let mid = b.y + b.h / 2.0;
        let half = b.h / 2.0 - 2.0;
        for (i, (lo, hi)) in b.peaks.iter().enumerate() {
            let x = b.x + i as f32 + 0.5;
            let (top, bottom) = (
                mid - hi.clamp(-1.0, 1.0) * half,
                mid - lo.clamp(-1.0, 1.0) * half,
            );
            ctx.line(
                Point::new(x, top),
                Point::new(x, bottom.max(top + 1.0)),
                1.0,
                with_alpha(ink, 0.8),
            );
        }
        let note = with_alpha(brighter(rec, 0.7), 0.95);
        for &(x, y, w, h) in &b.notes {
            ctx.fill(Rect::new(x, y, w.max(2.0), h), note);
        }
        ctx.fill(Rect::new(b.x, b.y, 1.0, b.h), rec);
        // Top left, 6 px in, cut at the block's end while it is still short.
        if let Some(text) = caption {
            let at = Rect::new(
                b.x + 6.0,
                b.y + 2.0,
                (b.w - 12.0).max(0.0),
                14.0_f32.min(b.h),
            );
            if at.w > 0.0 {
                ctx.push_clip(at, 0.0);
                ctx.text(text, Point::new(at.x, at.y));
                ctx.pop_clip();
            }
        }
    }
}
