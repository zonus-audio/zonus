//! Bar:Beat:Tick and the timeline's x (the C++ `ui::musictime` and `TimelineSnap.h`): the one
//! conversion between a pixel, a beat and a sample that the ruler, the lanes and the tables share --
//! a second copy is a second chance for a point to be drawn where its clicks do not land.

use zonus_engine::transport::Transport;
use zonus_model::meter_map::MeterMap;

use crate::view_state::ViewState;

/// Ticks per FELT beat in the BBT display (the tempo lane, its table, the display).
pub const TICKS_PER_BEAT: i32 = 960;

/// 1-based bar and beat, 0-based tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bbt {
    pub bar: i32,
    pub beat: i32,
    pub tick: i32,
}

/// A quarter-note beat as Bar:Beat:Tick, by the meter map.
pub fn beat_to_bbt(meter: &MeterMap, beat: f64) -> Bbt {
    let p = meter.position_at(beat);
    Bbt {
        bar: p.bar + 1,
        beat: p.beat + 1,
        tick: ((p.phase * f64::from(TICKS_PER_BEAT)).round() as i32).clamp(0, TICKS_PER_BEAT - 1),
    }
}

/// The inverse: the beat out of range is clamped into the bar, the tick into the beat.
pub fn bbt_to_beat(meter: &MeterMap, bar: i32, beat: i32, tick: i32) -> f64 {
    let bar = bar.max(1);
    let start = meter.bar_start_beat(bar - 1);
    let sig = meter.meter_at(start);
    let beat = beat.clamp(1, sig.beats_per_bar().max(1));
    let frac = (f64::from(tick) / f64::from(TICKS_PER_BEAT)).clamp(0.0, 1.0);
    start + (f64::from(beat - 1) + frac) * sig.beat_length_in_beats()
}

fn rate(t: &Transport) -> f64 {
    let r = t.sample_rate();
    if r > 0.0 { r } else { 44100.0 }
}

/// The sample at timeline x (pixels from beat 0), snapped to the grid when asked. x over pixels per
/// beat is grid-beat space, the space the bar lines are drawn in.
pub fn timeline_sample_for_x(x: f64, transport: &Transport, view: &ViewState, snap: bool) -> i64 {
    let ppb = view.pixels_per_beat();
    let mut beats = if ppb > 0.0 { x / ppb } else { 0.0 };
    if snap {
        beats = view
            .meter_map()
            .nearest_grid_beat_step(beats, view.snap_step_at(beats));
    }
    ((transport.beats_to_seconds(beats) * rate(transport)) as i64).max(0)
}

/// Where a sample sits on the timeline, in the same pixel space.
pub fn timeline_x_for_sample(sample: i64, transport: &Transport, view: &ViewState) -> f64 {
    transport.seconds_to_beats(sample as f64 / rate(transport)) * view.pixels_per_beat()
}
