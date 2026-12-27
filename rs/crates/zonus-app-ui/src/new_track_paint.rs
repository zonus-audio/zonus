//! A clip drag below the last track (`arrangement_new_tracks`): a placeholder lane for each track
//! the drop would add -- a faint band outlined in the accent, "⊕ new track" in its corner, as an
//! open take folder's "⊕ new take" strip says it -- and in it the ghosts of the clips landing
//! there, as a clip aimed at a take folder is ghosted.

use zonus_app_core::arrangement_new_tracks::NewTrackBand;
use zonus_ui::{Border, PaintCtx, Point, Rect, TextLayout};

use crate::arrangement_strips::colour;
use crate::colours::{from_argb, with_alpha};
use crate::theme::tokens as t;

pub(crate) fn paint_new_tracks(
    ctx: &mut PaintCtx,
    bands: &[NewTrackBand],
    width: f32,
    caption: Option<&TextLayout>,
) {
    let accent = colour(ctx, t::ACCENT);
    for b in bands {
        let band = Rect::new(2.0, b.y + 2.0, (width - 4.0).max(0.0), b.height - 4.0);
        ctx.rounded(band, 4.0, with_alpha(accent, 0.08));
        ctx.stroke(
            band,
            4.0,
            Border {
                width: 1.5,
                colour: accent,
            },
        );
        for &(x, y, w, h, argb) in &b.ghosts {
            let g = Rect::new(x, y, w, h);
            ctx.fill(g, with_alpha(from_argb(argb), 0.8 * 0.6));
            ctx.stroke(
                g,
                0.0,
                Border {
                    width: 1.0,
                    colour: accent,
                },
            );
        }
        if let Some(l) = caption {
            ctx.text(l, Point::new(band.x + 8.0, band.y + 4.0));
        }
    }
}
