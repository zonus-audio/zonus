//! The pieces both the header column and the mixer draw: the pan knob and a small meter bar.

use zonus_ui::{Colour, Paint, PaintCtx, Point, Rect, WidgetState};

use crate::theme::tokens as t;

/// A pan knob in `a` at `pan` (-1..1): zonus-ui's compact knob, lit from the centre to the value,
/// its centre marked.
pub(crate) fn paint_knob(ctx: &mut PaintCtx, a: Rect, pan: f32) {
    let look = zonus_ui::KnobLook::COMPACT.bipolar();
    let proportion = (pan.clamp(-1.0, 1.0) + 1.0) * 0.5;
    zonus_ui::paint_knob(ctx, a, proportion, look, WidgetState::default());
}

/// A level knob in `a` at `proportion` (0..1 along its travel): lit from the start, in its own
/// colour beside a pan knob (the person's choice of 2026-10-23), unity marked.
pub(crate) fn paint_level_knob(ctx: &mut PaintCtx, a: Rect, proportion: f32) {
    let look = zonus_ui::KnobLook::COMPACT
        .lit(t::KNOB_LEVEL)
        .default_at(zonus_app_core::send_level::to_proportion(1.0));
    zonus_ui::paint_knob(ctx, a, proportion, look, WidgetState::default());
}

/// One bar (C++ `meterlook::drawBar`): the trough, the level rising green to amber at 70 % to
/// red, and a 2 px cap while it is at or over full scale.
pub(crate) fn paint_bar(
    ctx: &mut PaintCtx,
    bar: Rect,
    norm: f32,
    clip: bool,
    colours: [Colour; 4],
) {
    paint_level(ctx, bar, norm, clip, colours, false);
}

/// The same bar turned (a standing toolbar's meter): it fills from the left, its cap on the right.
pub(crate) fn paint_bar_across(
    ctx: &mut PaintCtx,
    bar: Rect,
    norm: f32,
    clip: bool,
    colours: [Colour; 4],
) {
    paint_level(ctx, bar, norm, clip, colours, true);
}

/// A bar filled from its start -- its bottom, or its left edge when `across` -- by `norm` of its
/// length: one arithmetic for both, so the two cannot drift.
fn paint_level(
    ctx: &mut PaintCtx,
    bar: Rect,
    norm: f32,
    clip: bool,
    [trough, low, mid, high]: [Colour; 4],
    across: bool,
) {
    ctx.fill(bar, trough);
    let len = if across { bar.w } else { bar.h };
    // The part of the bar `a..b` from its start, and the point `d` from its start.
    let span = |a: f32, b: f32| {
        if across {
            Rect::new(bar.x + a, bar.y, b - a, bar.h)
        } else {
            Rect::new(bar.x, bar.y + bar.h - b, bar.w, b - a)
        }
    };
    let at = |d: f32| {
        if across {
            Point::new(bar.x + d, bar.y)
        } else {
            Point::new(bar.x, bar.y + bar.h - d)
        }
    };
    let filled = (norm * len).round();
    let knee = 0.7 * len;
    if filled > 0.0 {
        let lower = filled.min(knee);
        let to_knee = Paint::Linear {
            from: at(0.0),
            to: at(knee),
            start: low,
            end: mid,
        };
        ctx.rounded(span(0.0, lower), 0.0, to_knee);
        if filled > lower {
            let to_top = Paint::Linear {
                from: at(knee),
                to: at(len),
                start: mid,
                end: high,
            };
            ctx.rounded(span(lower, filled), 0.0, to_top);
        }
    }
    if clip {
        ctx.fill(span(len - 2.0, len), high);
    }
}
