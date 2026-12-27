//! A tempo curve over the timeline, anchored in MUSICAL position (the port of `engine/TempoMap`).
//!
//! Here rather than in the engine for the reason `TimeConv` is: the model's operations need it
//! (follow-tempo clips, crossfades with MIDI clips, quantise), and the engine depends on the model.
//!
//! Between two consecutive points the tempo either ramps **linearly in beats** (a constant tempo
//! acceleration per beat) or holds and then **jumps** at the next point, per that point's `ramp`.
//! Before the first and after the last point the tempo is constant. Zero points means a constant
//! default tempo.
//!
//! Linear-tempo-in-beats makes the beat↔time mapping analytically invertible: with
//! `T(b) = T0 + k·(b − b0)` the time to advance is `∫ 60/T(b) db = (60/k)·ln(T(b)/T0)` (and
//! `60·Δb/T0` when `k = 0`), which inverts to `T = T0·exp(k·Δt/60)`. No numerical integration, no
//! drift. The arithmetic is C++'s operation for operation, because the beats and ratios it yields
//! are written into the graph.

use crate::timeline::TempoPoint;

/// |tempo slope| below this is treated as constant (avoids /0 and log(1)).
const FLAT_K: f64 = 1.0e-9;

pub const DEFAULT_BPM: f64 = 120.0;

/// Pulses per quarter note: MIDI positions are in ticks of this.
pub const PPQN: i32 = 960;

pub fn ticks_to_beats(ticks: i64) -> f64 {
    ticks as f64 / f64::from(PPQN)
}

pub fn beats_to_ticks(beats: f64) -> i64 {
    (beats * f64::from(PPQN)).round() as i64
}

/// Seconds to advance from `b0` to `beat` within the segment `(b0,T0)→(b1,T1)`.
fn time_from_to(b0: f64, t0: f64, b1: f64, t1: f64, beat: f64, ramp: bool) -> f64 {
    if !ramp {
        return (beat - b0) * 60.0 / t0;
    }
    let db = b1 - b0;
    let k = if db > 0.0 { (t1 - t0) / db } else { 0.0 };
    if k.abs() < FLAT_K {
        return (beat - b0) * 60.0 / t0;
    }
    let t = t0 + k * (beat - b0);
    (60.0 / k) * (t / t0).ln()
}

#[derive(Clone, Debug, PartialEq)]
pub struct TempoMap {
    /// Sorted by beat, always at least one.
    pts: Vec<TempoPoint>,
    /// `cum_time[i]` = raw beat-to-time of `pts[i].beat`.
    cum_time: Vec<f64>,
    /// A rigid shift of the whole beat grid, applied at the beat↔time boundary ("Align Bars to
    /// Playhead"). Not part of the points; stored as the root's `gridBeatOffset`.
    grid_beat_offset: f64,
}

impl Default for TempoMap {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl TempoMap {
    /// Sorted (stably) by beat, tempos clamped to 1..1000 BPM; an empty list is one default point.
    pub fn new(points: Vec<TempoPoint>) -> Self {
        let mut m = Self {
            pts: points,
            cum_time: Vec::new(),
            grid_beat_offset: 0.0,
        };
        m.rebuild();
        m
    }

    pub fn with_beat_offset(mut self, offset: f64) -> Self {
        self.grid_beat_offset = offset;
        self
    }

    fn rebuild(&mut self) {
        if self.pts.is_empty() {
            self.pts.push(TempoPoint {
                beat: 0.0,
                bpm: DEFAULT_BPM,
                ramp: true,
            });
        }
        self.pts.sort_by(|a, b| {
            a.beat
                .partial_cmp(&b.beat)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for p in &mut self.pts {
            p.bpm = p.bpm.clamp(1.0, 1000.0);
        }
        // Anchored so beat_to_time(0) == 0: before the first point the tempo is constant.
        self.cum_time = vec![0.0; self.pts.len()];
        self.cum_time[0] = self.pts[0].beat * 60.0 / self.pts[0].bpm;
        for i in 1..self.pts.len() {
            let (a, b) = (self.pts[i - 1], self.pts[i]);
            self.cum_time[i] =
                self.cum_time[i - 1] + time_from_to(a.beat, a.bpm, b.beat, b.bpm, b.beat, b.ramp);
        }
    }

    pub fn points(&self) -> &[TempoPoint] {
        &self.pts
    }

    pub fn beat_offset(&self) -> f64 {
        self.grid_beat_offset
    }

    pub fn set_beat_offset(&mut self, offset: f64) {
        self.grid_beat_offset = offset;
    }

    /// A tempo POINT's beat is stored without the grid offset; the timeline speaks GRID beats.
    pub fn grid_beat_for_point_beat(&self, point_beat: f64) -> f64 {
        point_beat + self.grid_beat_offset
    }

    pub fn point_beat_for_grid_beat(&self, grid_beat: f64) -> f64 {
        grid_beat - self.grid_beat_offset
    }

    /// The same beat↔time correspondence: the points and the offset, compared exactly.
    pub fn has_same_shape_as(&self, o: &TempoMap) -> bool {
        self.grid_beat_offset.total_cmp(&o.grid_beat_offset).is_eq()
            && self.pts.len() == o.pts.len()
            && self
                .pts
                .iter()
                .zip(&o.pts)
                .all(|(a, b)| a.beat == b.beat && a.bpm == b.bpm && a.ramp == b.ramp)
    }

    /// BPM at a musical (grid) beat.
    pub fn tempo_at(&self, beat: f64) -> f64 {
        // A ramp ending at the same beat as a jump uses the first point on arrival and
        // the last point from that beat onwards.
        let next = self
            .pts
            .partition_point(|p| self.grid_beat_for_point_beat(p.beat) <= beat);
        let Some(previous) = next.checked_sub(1).map(|i| self.pts[i]) else {
            return self.pts[0].bpm;
        };
        if let Some(point) = self.pts.get(next).filter(|p| p.ramp) {
            let previous_beat = self.grid_beat_for_point_beat(previous.beat);
            let point_beat = self.grid_beat_for_point_beat(point.beat);
            return previous.bpm
                + (point.bpm - previous.bpm) / (point_beat - previous_beat)
                    * (beat - previous_beat);
        }
        previous.bpm
    }

    /// Seconds at a grid beat.
    pub fn beat_to_time(&self, beat: f64) -> f64 {
        self.raw_beat_to_time(beat - self.grid_beat_offset)
    }

    /// Grid beats at a time in seconds.
    pub fn time_to_beat(&self, time: f64) -> f64 {
        self.raw_time_to_beat(time) + self.grid_beat_offset
    }

    fn raw_beat_to_time(&self, beat: f64) -> f64 {
        let (first, last) = (self.pts[0], self.pts[self.pts.len() - 1]);
        let last_cum = self.cum_time[self.cum_time.len() - 1];
        if beat <= first.beat {
            return beat * 60.0 / first.bpm;
        }
        if beat >= last.beat {
            return last_cum + (beat - last.beat) * 60.0 / last.bpm;
        }
        for i in 1..self.pts.len() {
            let (a, b) = (self.pts[i - 1], self.pts[i]);
            if beat <= b.beat {
                return self.cum_time[i - 1]
                    + time_from_to(a.beat, a.bpm, b.beat, b.bpm, beat, b.ramp);
            }
        }
        last_cum
    }

    fn raw_time_to_beat(&self, time: f64) -> f64 {
        let (first, last) = (self.pts[0], self.pts[self.pts.len() - 1]);
        let last_cum = self.cum_time[self.cum_time.len() - 1];
        if time <= self.cum_time[0] {
            return time * first.bpm / 60.0;
        }
        if time >= last_cum {
            return last.beat + (time - last_cum) * last.bpm / 60.0;
        }
        for i in 1..self.pts.len() {
            if time <= self.cum_time[i] {
                let (a, b) = (self.pts[i - 1], self.pts[i]);
                let t0 = a.bpm;
                let dt = time - self.cum_time[i - 1];
                if !b.ramp {
                    return a.beat + dt * t0 / 60.0; // held across the jump segment
                }
                let db = b.beat - a.beat;
                let k = if db > 0.0 { (b.bpm - t0) / db } else { 0.0 };
                if k.abs() < FLAT_K {
                    return a.beat + dt * t0 / 60.0;
                }
                let t = t0 * (k * dt / 60.0).exp(); // invert dt = (60/k)·ln(T/T0)
                return a.beat + (t - t0) / k;
            }
        }
        last.beat
    }
}
