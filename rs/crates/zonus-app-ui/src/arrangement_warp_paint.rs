//! A clip's warp-marker band painted (C++ `ArrangementView::drawWarpMarkers`): a faint band under
//! the name, a line per marker down the clip, a diamond on each hand-placed one whose halves show
//! the rate arriving and leaving, a thinner line in its rate's colour for a generated one, and the
//! rates written where their spans are. Blue is slower (stretched), a softened red faster.

use zonus_app_core::warp_band::{RateLabel, RateTone, WarpBand, WarpMark, rate_text, tone};
use zonus_ui::{Colour, PaintCtx, Point, Rect, TextLayout, WidgetCtx, WidgetState};

use crate::arrangement_strips::style;
use crate::colours::{mix, with_alpha};
use crate::theme::tokens as t;

/// The band's texts, laid out where the scene is set: the head's and each mark's label.
pub(crate) struct WarpTexts {
    head: Option<TextLayout>,
    labels: Vec<Option<TextLayout>>,
}

fn colour(theme: &zonus_ui::Theme, token: &str) -> Colour {
    theme.colour(token, WidgetState::default())
}

/// A span's colour: no claim when unchanged, the accent when slower, a red softened toward the
/// text when faster -- pure alarm red beside a waveform would read as an error.
fn rate_colour(theme: &zonus_ui::Theme, rate: f64) -> Colour {
    match tone(rate) {
        RateTone::Unchanged => colour(theme, t::RULER_TEXT),
        RateTone::Slower => colour(theme, t::ACCENT),
        RateTone::Faster => mix(colour(theme, t::RECORD), colour(theme, t::TEXT_BRIGHT), 0.3),
    }
}

/// A label's alpha, as C++ draws each kind.
fn label_alpha(m: &WarpMark) -> f32 {
    match (m.generated, m.active) {
        (true, _) => 0.7,
        (false, true) => 1.0,
        (false, false) => 0.8,
    }
}

pub(crate) fn warp_texts(ctx: &mut WidgetCtx, band: &WarpBand) -> WarpTexts {
    let theme = ctx.theme().clone();
    let mut lay = |l: &RateLabel, alpha: f32| {
        let ink = with_alpha(rate_colour(&theme, l.rate), alpha);
        ctx.text_layout(&rate_text(l.rate), &style(10.0, false, ink), None)
    };
    WarpTexts {
        head: band.head.as_ref().map(|l| lay(l, 0.8)),
        labels: (band.marks.iter())
            .map(|m| m.label.as_ref().map(|l| lay(l, label_alpha(m))))
            .collect(),
    }
}

fn paint_label(ctx: &mut PaintCtx, band: &WarpBand, l: &RateLabel, text: &TextLayout) {
    let r = Rect::new(l.x, band.y, l.width, band.h);
    ctx.push_clip(r, 0.0);
    ctx.text(
        text,
        Point::new(l.x, band.y + ((band.h - text.height()) / 2.0).round()),
    );
    ctx.pop_clip();
}

/// A diamond's half, in half-point rows: left of the line or right of it.
fn half_diamond(ctx: &mut PaintCtx, x: f32, cy: f32, r: f32, right: bool, ink: Colour) {
    let rows = (r * 4.0) as i32;
    for row in 0..rows {
        let dy = -r + row as f32 * 0.5;
        let reach = r - (dy + 0.25).abs();
        if reach <= 0.0 {
            continue;
        }
        let x0 = if right { x } else { x - reach };
        ctx.fill(Rect::new(x0, cy + dy, reach, 0.5), ink);
    }
}

pub(crate) fn paint_warp(ctx: &mut PaintCtx, band: &WarpBand, texts: Option<&WarpTexts>) {
    let theme = ctx.theme().clone();
    // Drawn only when there is something in it: a clip nobody warped looks as it always did.
    ctx.fill(
        Rect::new(band.x, band.y, band.w, band.h),
        with_alpha(colour(&theme, t::LANE), 0.35),
    );
    if let (Some(head), Some(text)) = (&band.head, texts.and_then(|x| x.head.as_ref())) {
        paint_label(ctx, band, head, text);
    }
    let bright = colour(&theme, t::TEXT_BRIGHT);
    let r = zonus_app_core::warp_band::DIAMOND;
    let cy = band.y + band.h / 2.0;
    for (i, m) in band.marks.iter().enumerate() {
        let line = Rect::new(m.x, band.y, 1.0, (band.bottom - band.y).max(0.0));
        if m.generated {
            // A mark rather than a grip: it cannot be grabbed, so it wears no handle.
            ctx.fill(line, with_alpha(rate_colour(&theme, m.rate_out), 0.45));
        } else {
            ctx.fill(line, with_alpha(bright, if m.active { 0.95 } else { 0.55 }));
            // Each half shows the span on its side: the marker is where those two rates meet.
            let a = if m.active { 1.0 } else { 0.85 };
            half_diamond(
                ctx,
                m.x + 0.5,
                cy,
                r,
                false,
                with_alpha(rate_colour(&theme, m.rate_in), a),
            );
            half_diamond(
                ctx,
                m.x + 0.5,
                cy,
                r,
                true,
                with_alpha(rate_colour(&theme, m.rate_out), a),
            );
        }
        let text = texts.and_then(|x| x.labels.get(i)).and_then(Option::as_ref);
        if let (Some(l), Some(text)) = (&m.label, text) {
            paint_label(ctx, band, l, text);
        }
    }
}
