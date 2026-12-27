//! Where the timeline's grid lines fall (the C++ `app/GridLines.h`'s `forEachGridLine`), bounded on
//! both sides, so every strip that draws a timeline -- the ruler, the lanes, the tempo and marker
//! lanes -- walks the same lines with the same rounding.
//!
//! Sub lines first, all of them, then the bars and beats: a sub step often lands on a beat, and the
//! stronger line has to be the one drawn last.

use zonus_model::meter_map::MeterMap;
use zonus_model::timeline::TimeSignature;

use crate::typed_number::round_to_int;

/// Which line a position is, so each can have its own weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridLineKind {
    Sub,
    Beat,
    Bar,
}

/// Lines closer than this many pixels are skipped, so a fine grid vanishes when zoomed out.
pub const MIN_SPACING_PX: f64 = 6.0;

/// Calls `on_line` for each line between content x `from_x` and `to_x` (rounded pixels, `ppb`
/// pixels a beat) and `on_bar` for each bar that reaches into the range. `sub_step` beats (0 for
/// none) adds the snap grid's lines; `want_beats` the felt beats'.
#[allow(clippy::too_many_arguments)]
pub fn for_each_grid_line(
    meter: &MeterMap,
    ppb: f64,
    from_x: i32,
    to_x: i32,
    sub_step: f64,
    want_beats: bool,
    on_line: &mut dyn FnMut(i32, GridLineKind),
    on_bar: &mut dyn FnMut(i32, i32, TimeSignature),
) {
    if ppb <= 0.0 || to_x < from_x {
        return;
    }
    if sub_step > 0.0 && sub_step * ppb >= MIN_SPACING_PX {
        let mut bar = first_bar(meter, ppb, from_x);
        loop {
            let start = meter.bar_start_beat(bar);
            if start * ppb > f64::from(to_x) {
                break;
            }
            let len = meter.bar_start_beat(bar + 1) - start;
            if round_to_int((start + len) * ppb) >= from_x {
                let mut b = sub_step;
                while b < len - 1.0e-6 {
                    let x = round_to_int((start + b) * ppb);
                    if x > to_x {
                        break;
                    }
                    if x >= from_x {
                        on_line(x, GridLineKind::Sub);
                    }
                    b += sub_step;
                }
            }
            bar += 1;
        }
    }
    let mut bar = first_bar(meter, ppb, from_x);
    loop {
        let start = meter.bar_start_beat(bar);
        // Rounded, the one rule: truncation would put a line half a pixel from the same beat drawn
        // elsewhere.
        let bx = round_to_int(start * ppb);
        if bx > to_x {
            break;
        }
        let sig = meter.meter_at(start);
        let len = meter.bar_start_beat(bar + 1) - start;
        if round_to_int((start + len) * ppb) >= from_x {
            if bx >= from_x {
                on_line(bx, GridLineKind::Bar);
            }
            on_bar(bar, bx, sig);
            if want_beats {
                for j in 1..sig.beats_per_bar() {
                    let x = round_to_int((start + f64::from(j) * sig.beat_length_in_beats()) * ppb);
                    if x > to_x {
                        break;
                    }
                    if x >= from_x {
                        on_line(x, GridLineKind::Beat);
                    }
                }
            }
        }
        bar += 1;
    }
}

/// The bar the walk can start at: one before the bar at `from_x`, so a bar starting left of the
/// range but reaching into it is still visited. C++ walked from bar 0, which gives the same lines.
fn first_bar(meter: &MeterMap, ppb: f64, from_x: i32) -> i32 {
    (meter.bar_for_beat(f64::from(from_x.max(0)) / ppb) - 1).max(0)
}
