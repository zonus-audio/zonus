//! The header column's width: one for every track, dragged at the column's right edge and kept per
//! user (`ui.json`'s `trackHeaderWidth`). The names and the faders take what it gains
//! (`track_slots`).

/// The narrowest, where every control still fits a top-level track.
pub const MIN: i32 = 200;
/// With both read-outs beside the pan knob and the fader.
pub const DEFAULT: i32 = 268;
pub const MAX: i32 = 480;
/// The grip along the column's right edge, inside it: the lanes' first pixels stay the clips'.
pub const GRIP: f32 = 5.0;

pub fn clamped(width: i32) -> i32 {
    width.clamp(MIN, MAX)
}

/// The column's edge being dragged, from where it was pressed (window x) and the width then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resize {
    pub start_x: f32,
    pub start_width: i32,
}

impl Resize {
    /// The width with the pointer at window `x`.
    pub fn width_at(&self, x: f32) -> i32 {
        clamped(self.start_width + (x - self.start_x).round() as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_follows_the_pointer_between_the_limits() {
        let r = Resize {
            start_x: 300.0,
            start_width: DEFAULT,
        };
        assert_eq!(r.width_at(300.0), DEFAULT);
        assert_eq!(r.width_at(340.4), DEFAULT + 40);
        assert_eq!(r.width_at(0.0), MIN);
        assert_eq!(r.width_at(5000.0), MAX);
    }
}
