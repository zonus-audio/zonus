//! The piano roll's colours: the tokens its keys and rows draw with, their dark-theme values (the
//! C++ panel's `Colours::white.withAlpha (0.88f)`, `black.withAlpha (0.85f)`, `bgLane.darker
//! (0.25f)`), and the velocity ramp. Installed over the app's theme by `theme::zonus_theme`.

use zonus_ui::{Colour, SliderColours, Theme};

use crate::colours::{darker, with_alpha};

pub mod tokens {
    pub const WHITE_KEY: &str = "zonus.piano.whiteKey";
    pub const BLACK_KEY: &str = "zonus.piano.blackKey";
    /// A white key's name.
    pub const KEY_INK: &str = "zonus.piano.keyInk";
    /// The grid's band behind a black key's row.
    pub const BLACK_ROW: &str = "zonus.piano.blackRow";
    /// The panel's ground, the strip's, the seam between them, the lane's.
    pub const GROUND: &str = "zonus.piano.ground";
    pub const KEYS_GROUND: &str = "zonus.piano.keysGround";
    pub const SEAM: &str = "zonus.piano.seam";
    pub const LANE_GROUND: &str = "zonus.piano.laneGround";
    /// A beat's grid line, every C's row line, the seam's edge, the lane's top.
    pub const LINE_BEAT: &str = "zonus.piano.lineBeat";
    /// The grid's other lines.
    pub const LINE: &str = "zonus.piano.line";
}

pub fn with_tokens(theme: Theme) -> Theme {
    use tokens as t;
    let white = Colour::rgb(0xffffff);
    let black = Colour::rgb(0x000000);
    theme
        .with_colour(t::WHITE_KEY, with_alpha(white, 0.88))
        .with_colour(t::BLACK_KEY, with_alpha(black, 0.85))
        .with_colour(t::KEY_INK, with_alpha(black, 0.7))
        // The lane's ground (`BG_LANE`), a quarter darker.
        .with_colour(t::BLACK_ROW, darker(Colour::rgb(0x1a1b1f), 0.25))
        // C++ `bgPanel`, `bgRaised`, `bgWindow`, `bgLane`, `bgBorder`, `bgDivider`.
        .with_colour(t::GROUND, Colour::rgb(0x18191d))
        .with_colour(t::KEYS_GROUND, Colour::rgb(0x26282e))
        .with_colour(t::SEAM, Colour::rgb(0x121316))
        .with_colour(t::LANE_GROUND, Colour::rgb(0x1a1b1f))
        .with_colour(t::LINE_BEAT, Colour::rgb(0x3c3e46))
        .with_colour(t::LINE, Colour::rgb(0x2c2e34))
}

/// A velocity as a hue on the level meter's cool-to-hot ramp, blue through green and yellow to
/// red-orange (C++ `velocityColour`). Not opacity: opacity says whether a note sounds, and one
/// channel for two things says neither. Monotone in hue, saturation and brightness, so the ramp
/// reads in order to anyone who cannot tell the hues apart. A rule, not a theme's colour.
pub fn velocity_colour(velocity: i32) -> Colour {
    let t = ((velocity - 1) as f32 / 126.0).clamp(0.0, 1.0);
    hsv(0.58 - 0.56 * t, 0.50 + 0.35 * t, 0.80 + 0.20 * t)
}

/// The Velocity slider's colours for a velocity (C++ `tintVelocitySlider`): the thumb in
/// `velocity_colour`, the fill in the same colour at 55 per cent. Neither is the theme's.
pub fn velocity_slider_colours(velocity: i32) -> SliderColours {
    let thumb = velocity_colour(velocity);
    SliderColours {
        fill: Some(with_alpha(thumb, 0.55)),
        thumb: Some(thumb),
    }
}

/// Hue, saturation and value, each 0..1, at full alpha.
fn hsv(h: f32, s: f32, v: f32) -> Colour {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let i = h.floor();
    let f = h - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i as i32 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let c = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u32;
    Colour::rgba((c(r) << 24) | (c(g) << 16) | (c(b) << 8) | 0xff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ramp_runs_blue_to_red_and_hsv_is_right_at_its_corners() {
        let soft = velocity_colour(1);
        let loud = velocity_colour(127);
        assert!(soft.b() > soft.r(), "soft: blue {soft:?}");
        assert!(loud.r() > loud.b(), "loud: red {loud:?}");
        assert_eq!(hsv(0.0, 1.0, 1.0), Colour::rgb(0xff0000));
        assert_eq!(hsv(1.0 / 3.0, 1.0, 1.0), Colour::rgb(0x00ff00));
    }
}
