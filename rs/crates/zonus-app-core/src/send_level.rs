//! Where a send's level sits on a control and what a drag does to it (the C++ `app/SendLevel`):
//! one law for every send control, the fader's, so a send raised to +6 dB in a cue mix is not
//! pinned at the top of a knob that tops out lower.

use crate::strip_math::{fader_range, fader_top_gain};

/// The loudest a send can be set to from any control: the fader's top.
pub fn max_gain() -> f32 {
    fader_top_gain()
}

pub fn clamp_gain(gain: f32) -> f32 {
    gain.clamp(0.0, max_gain())
}

/// A linear gain as a position along the control, 0 (silence) .. 1 (the top).
pub fn to_proportion(gain: f32) -> f32 {
    fader_range().convert_to_0to1(clamp_gain(gain))
}

pub fn from_proportion(proportion: f32) -> f32 {
    fader_range().convert_from_0to1(proportion.clamp(0.0, 1.0))
}

/// A vertical drag from `start_gain`, `pixels_up` so far (negative is down), where
/// `pixels_for_full_range` of travel goes from silence to the top -- along the control, not in
/// gain, so a distance means the same near 0 dB as near -40.
pub fn dragged(start_gain: f32, pixels_up: i32, pixels_for_full_range: i32) -> f32 {
    from_proportion(
        to_proportion(start_gain) + pixels_up as f32 / pixels_for_full_range.max(1) as f32,
    )
}

/// A level knob dragged as `dragged` does, caught on unity (0 dB) as a knob's detent catches.
pub fn dragged_knob(start_gain: f32, pixels_up: i32, pixels_for_full_range: i32) -> f32 {
    let gain = dragged(start_gain, pixels_up, pixels_for_full_range);
    let unity = to_proportion(1.0);
    if crate::strip_math::caught(to_proportion(gain), unity, 1.0) == unity {
        1.0
    } else {
        gain
    }
}

/// A wheel's movement in the units the controls are tuned in:
/// 10/256 a line of a mouse wheel, 0.5/256 a pixel of a trackpad. Positive is away from the user.
pub fn wheel_delta(lines: bool, y: f32) -> f32 {
    if lines {
        y * 10.0 / 256.0
    } else {
        y * 0.5 / 256.0
    }
}
