//! What the FX pad's FX half says, for both pads that draw it -- the mixer strip's and the track
//! header's (C++ `sendpaint::fxPadState`, `paintFxPad`): its fill, its glyph, the missing-device
//! dot and the always-live ring. One place, so a rule added to one pad cannot miss the other.

use zonus_app_core::mixer::FxPad;
use zonus_ui::{Border, Colour, PaintCtx, Rect, Theme};

use crate::colours::scaled;
use crate::mixer_skin_theme::tokens as mt;
use crate::theme::tokens as t;

fn token(theme: &Theme, name: &str) -> Colour {
    theme.colour(name, zonus_ui::WidgetState::default())
}

/// The FX half's lit fill: the most restrictive fact wins -- frozen (a cold grey), then an open
/// panel (accent), then effects (green) -- and a bypassed chain dims whichever it is.
pub(crate) fn colour(theme: &Theme, fx: &FxPad) -> Colour {
    let c = token(
        theme,
        if fx.frozen {
            mt::FROZEN
        } else if fx.open {
            t::ACCENT
        } else {
            t::FX_ON
        },
    );
    if fx.bypassed {
        scaled(c, 0.40, 0.55)
    } else {
        c
    }
}

/// A frozen chain shows the lane's snowflake; any other says FX.
pub(crate) fn glyph(fx: &FxPad) -> &'static str {
    if fx.frozen { "\u{2744}" } else { "FX" }
}

/// A device this machine could not make: a dot at the FX half's top right, ringed in the window's
/// colour so it reads on a lit pad and an unlit one alike.
pub(crate) fn missing_dot(ctx: &mut PaintCtx, fx_half: Rect) {
    let theme = ctx.theme().clone();
    let d = (fx_half.h * 0.35).clamp(5.0, 7.0);
    let dot = Rect::new(fx_half.right() - d - 2.0, fx_half.y + 2.0, d, d);
    let ring = Rect::new(dot.x - 1.0, dot.y - 1.0, d + 2.0, d + 2.0);
    ctx.rounded(ring, ring.w / 2.0, token(&theme, t::INK_DARK));
    // The mute colour (C++ `theme::mute`).
    ctx.rounded(dot, d / 2.0, token(&theme, t::SEND_MUTE));
}

/// A track never rendered ahead ("Always Live"): a ring over the whole pad's edge, as solo-safe
/// rings S. Rust only: C++ has no rendering ahead.
pub(crate) fn always_live_ring(ctx: &mut PaintCtx, pad: Rect) {
    let colour = token(&ctx.theme().clone(), t::ALWAYS_LIVE);
    ctx.stroke(pad, 3.0, Border { width: 1.5, colour });
}
