//! The model's packed ARGB colours as the toolkit's, and the adjustments the views make to
//! a clip's colour.

use zonus_ui::Colour;

/// A packed `0xAARRGGBB`.
pub fn from_argb(argb: u32) -> Colour {
    Colour::rgba(argb.rotate_left(8))
}

/// The toolkit's colour packed as `0xAARRGGBB`.
pub fn to_argb(c: Colour) -> u32 {
    c.0.rotate_right(8)
}

/// `c` at `alpha` (0..1) of full opacity.
pub fn with_alpha(c: Colour, alpha: f32) -> Colour {
    c.with_alpha((alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Each channel moved towards white by 1 - 1 / (1 + amount), truncated.
pub fn brighter(c: Colour, amount: f32) -> Colour {
    let k = 1.0 / (1.0 + amount.max(0.0));
    let ch = |v: u8| (255.0 - k * (255.0 - f32::from(v))) as u32;
    Colour::rgba((ch(c.r()) << 24) | (ch(c.g()) << 16) | (ch(c.b()) << 8) | u32::from(c.alpha()))
}

/// Each channel and the alpha `t` of the way from `a` to `b`.
pub fn mix(a: Colour, b: Colour, t: f32) -> Colour {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u32;
    Colour::rgba(
        (ch(a.r(), b.r()) << 24)
            | (ch(a.g(), b.g()) << 16)
            | (ch(a.b(), b.b()) << 8)
            | ch(a.alpha(), b.alpha()),
    )
}

/// Each channel scaled by 1 / (1 + amount), truncated.
pub fn darker(c: Colour, amount: f32) -> Colour {
    let k = 1.0 / (1.0 + amount.max(0.0));
    let ch = |v: u8| (k * f32::from(v)) as u32;
    Colour::rgba((ch(c.r()) << 24) | (ch(c.g()) << 16) | (ch(c.b()) << 8) | u32::from(c.alpha()))
}

/// Hue, saturation and brightness, each 0..1.
fn hsb_of(c: Colour) -> (f32, f32, f32) {
    let (r, g, b) = (
        f32::from(c.r()) / 255.0,
        f32::from(c.g()) / 255.0,
        f32::from(c.b()) / 255.0,
    );
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let h = if d <= 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max > 0.0 { d / max } else { 0.0 };
    (h, s, max)
}

/// The same hue and brightness at saturation `s`.
pub fn with_saturation(c: Colour, s: f32) -> Colour {
    let (h, _, v) = hsb_of(c);
    Colour::from_hsv(h, s.clamp(0.0, 1.0), v).with_alpha(c.alpha())
}

/// The saturation times `s` and the brightness times `b`.
pub fn scaled(c: Colour, s: f32, b: f32) -> Colour {
    let (h, sat, v) = hsb_of(c);
    Colour::from_hsv(h, (sat * s).clamp(0.0, 1.0), (v * b).clamp(0.0, 1.0)).with_alpha(c.alpha())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb_unpacks_and_the_adjustments_move_the_channels() {
        let c = from_argb(0xff56_72a2);
        assert_eq!((c.r(), c.g(), c.b(), c.alpha()), (0x56, 0x72, 0xa2, 0xff));
        // 255 - (255 - 86) / 1.4 = 134.3, and so on.
        let b = brighter(c, 0.4);
        assert_eq!((b.r(), b.g(), b.b()), (134, 154, 188));
        let grey = with_saturation(c, 0.0);
        assert_eq!((grey.r(), grey.g(), grey.b()), (162, 162, 162));
    }
}
