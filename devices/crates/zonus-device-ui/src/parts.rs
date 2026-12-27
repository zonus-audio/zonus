//! The colours and text every device editor's own pictures draw with (a plot, a carrier strip, a
//! curve), from the theme the editor wears: the C++ editors' `ui::theme` colours as the toolkit's
//! tokens, so a picture follows Dark, Light and High Contrast as the knobs do.

use zonus_ui::{
    Colour, LayoutCtx, PaintCtx, Point, Rect, TextLayout, TextStyle, Theme, WidgetState, tokens,
};

/// The app's own tokens a device picture uses beyond the toolkit's (`zonus-theme` carries them).
const PLAY: &str = "zonus.transport.play";
const MARKER: &str = "zonus.marker";
const WARNING: &str = "zonus.fx.warning";
const TEXT_BRIGHT: &str = "zonus.fx.text.bright";

/// A device picture's colours (the C++ `ui::theme` names in brackets).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The window behind everything (`bgPanel`).
    pub panel: Colour,
    /// A plot's ground (`bgLane`): the knob's well.
    pub well: Colour,
    /// A plot's frame and grid (`bgBorder`).
    pub divider: Colour,
    pub text: Colour,
    /// Captions and axis labels (`textDim`, `textMuted`).
    pub text_dim: Colour,
    /// What the device puts out (`accent`): the knob's lit ring.
    pub accent: Colour,
    /// A position or a frequency marked on a picture (`marker`).
    pub marker: Colour,
    /// A running signal drawn as a wave (`play`).
    pub play: Colour,
    /// What came in, under what goes out (`lineFaint`).
    pub faint: Colour,
    /// A warning, and the gain-reduction bar (`armOrange`).
    pub warning: Colour,
    /// The bright text, and the gain-reduction peak hold (`textBright`; the C++ hold draws the
    /// slightly brighter `textBrighter`, which has no token of its own).
    pub text_bright: Colour,
}

/// `token`'s colour in `theme`, or `fallback` when the theme lacks it (a host's theme older than
/// the token).
fn colour_or(theme: &Theme, token: &str, fallback: Colour) -> Colour {
    let c = theme.colour(token, WidgetState::default());
    if c == Theme::MISSING { fallback } else { c }
}

impl Palette {
    pub fn of(theme: &Theme) -> Palette {
        let s = WidgetState::default();
        let accent = theme.colour(tokens::KNOB_RING_LIT, s);
        let text = theme.text(tokens::TEXT_BODY, s).colour;
        Palette {
            panel: theme.colour(tokens::PANEL, s),
            well: theme.colour(tokens::KNOB_WELL, s),
            divider: theme.colour(tokens::TABLE_RULE, s),
            text,
            text_dim: theme.text(tokens::CONTROL_DETAIL, s).colour,
            accent,
            marker: colour_or(theme, MARKER, accent),
            play: colour_or(theme, PLAY, accent),
            faint: text,
            warning: colour_or(theme, WARNING, Colour::rgb(0xFFA500)),
            text_bright: colour_or(theme, TEXT_BRIGHT, text),
        }
    }
}

/// A text layout in the theme's body style, `size` px, in `colour`.
pub fn text_in(ctx: &mut LayoutCtx, text: &str, size: f32, colour: Colour) -> TextLayout {
    let style = TextStyle {
        size,
        colour,
        ..ctx.theme().text(tokens::TEXT_BODY, WidgetState::default())
    };
    ctx.text_layout(text, &style, None)
}

/// As [`text_in`], bold: a picture's caption.
pub fn bold_text_in(ctx: &mut LayoutCtx, text: &str, size: f32, colour: Colour) -> TextLayout {
    let style = TextStyle {
        size,
        colour,
        weight: 700.0,
        ..ctx.theme().text(tokens::TEXT_BODY, WidgetState::default())
    };
    ctx.text_layout(text, &style, None)
}

/// The rows of a polygon's inside, one pixel high, by the even-odd rule at each row's centre: the
/// spans a fill of `points` (closed back to the first) covers. What [`fill_polygon`] paints.
pub fn polygon_spans(points: &[Point]) -> Vec<Rect> {
    let mut spans = Vec::new();
    if points.len() < 3 {
        return spans;
    }
    let (top, bottom) = points
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(t, b), p| {
            (t.min(p.y), b.max(p.y))
        });
    let mut xs = Vec::with_capacity(8);
    let mut y = top.floor();
    while y < bottom {
        let row = y + 0.5;
        xs.clear();
        for (i, a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            // Each edge counts its upper end and not its lower, so a vertex on the row is
            // crossed once.
            if (a.y <= row) != (b.y <= row) {
                xs.push(a.x + (row - a.y) / (b.y - a.y) * (b.x - a.x));
            }
        }
        xs.sort_by(f32::total_cmp);
        for pair in xs.chunks_exact(2) {
            if pair[1] > pair[0] {
                spans.push(Rect::new(pair[0], y, pair[1] - pair[0], 1.0));
            }
        }
        y += 1.0;
    }
    spans
}

/// Fills a polygon (a lobe, an arrow head: the C++ `fillPath`), which the toolkit draws only as
/// rectangles and lines, row by row; stroke its outline over it for a smooth edge.
pub fn fill_polygon(ctx: &mut PaintCtx, points: &[Point], colour: Colour) {
    for r in polygon_spans(points) {
        ctx.fill(r, colour);
    }
}
