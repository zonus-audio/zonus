//! Scrolling a view while a drag is held at its edge (the C++ calls `Viewport::autoScroll` with a
//! 24 px border and 40 px a step, on a 40 ms drag repeat): the deeper into the border -- or past
//! the edge -- the faster, up to the cap.

/// The border, in pixels, inside which a held drag scrolls.
pub const BORDER: f32 = 24.0;
/// The most one step scrolls, in pixels.
pub const MAX_STEP: f32 = 40.0;
/// How often a held drag steps, in milliseconds.
pub const STEP_MS: u64 = 40;

/// How far one step scrolls the view for a pointer at (x, y) in a view `w` x `h`: negative towards
/// the start, positive towards the end; (0, 0) away from the edges.
pub fn step(x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
    let axis = |p: f32, len: f32| {
        if p < BORDER {
            -(BORDER - p).min(MAX_STEP)
        } else if p >= len - BORDER {
            (p - (len - BORDER)).min(MAX_STEP)
        } else {
            0.0
        }
    };
    (axis(x, w), axis(y, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pointer_in_the_border_scrolls_by_its_depth_capped() {
        assert_eq!(step(400.0, 200.0, 800.0, 400.0), (0.0, 0.0), "the middle");
        assert_eq!(
            step(20.0, 200.0, 800.0, 400.0),
            (-4.0, 0.0),
            "4 px in on the left"
        );
        assert_eq!(
            step(790.0, 200.0, 800.0, 400.0),
            (14.0, 0.0),
            "14 px in on the right"
        );
        assert_eq!(
            step(-100.0, 410.0, 800.0, 400.0),
            (-40.0, 34.0),
            "past the edges, capped"
        );
    }
}
