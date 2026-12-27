//! Stepping the playhead to a bar line (the C++ `engine/PlayheadNav.h`): meter math only; the
//! caller converts through the tempo map.

use zonus_model::meter_map::MeterMap;

/// Forward (`dir > 0`): the next bar's start. Back: the current bar's start, or the previous bar's
/// when already on the line (within a hair, for sample round trips). Bar 0 is the floor.
pub fn bar_step_beat(beat: f64, meter: &MeterMap, dir: i32) -> f64 {
    if dir == 0 {
        return beat;
    }
    let bar = meter.bar_for_beat(beat);
    if dir > 0 {
        return meter.bar_start_beat(bar + 1);
    }
    let bar_start = meter.bar_start_beat(bar);
    let target = if beat - bar_start > 1.0e-4 {
        bar
    } else {
        bar - 1
    };
    meter.bar_start_beat(target.max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_to_bar_lines() {
        let m = MeterMap::default();
        assert_eq!(bar_step_beat(5.0, &m, 1), 8.0);
        assert_eq!(bar_step_beat(5.0, &m, -1), 4.0);
        assert_eq!(bar_step_beat(4.0, &m, -1), 0.0, "on the line: one back");
        assert_eq!(bar_step_beat(0.0, &m, -1), 0.0, "bar 0 is the floor");
        assert_eq!(bar_step_beat(3.3, &m, 0), 3.3);
    }
}
