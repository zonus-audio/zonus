//! A meter (time-signature) map over the timeline, anchored in BARS (the port of
//! `engine/MeterMap`, here for the reason the tempo map is: model operations snap to its grid).
//!
//! Between two points the signature is constant; it switches at each point's bar line. The map
//! converts between bars and quarter-note beats and enumerates the felt beats, so simple and
//! compound meters are handled alike. It always has a point at bar 0.

use crate::timeline::{MeterPoint, TimeSignature};

const EPS: f64 = 1.0e-9;

/// A position for display: bar and felt beat (both 0-based), and the phase within that beat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub bar: i32,
    pub beat: i32,
    pub phase: f64,
}

/// A metronome pulse: a felt beat at a quarter-note position, and whether it is a downbeat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pulse {
    pub beat: f64,
    pub downbeat: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeterMap {
    /// Sorted by bar, at least one, the first at bar 0.
    pts: Vec<MeterPoint>,
    /// The quarter-note beat at the start of each point's bar.
    cum_beat: Vec<f64>,
}

impl Default for MeterMap {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl MeterMap {
    /// Bars clamped to 0 and signatures normalised, sorted (stably), the FIRST point of a repeated
    /// bar kept (C++ `std::unique`), and a default 4/4 at bar 0 when nothing covers it.
    pub fn new(mut pts: Vec<MeterPoint>) -> Self {
        for p in &mut pts {
            p.bar = p.bar.max(0);
            p.sig = p.sig.normalised();
        }
        pts.sort_by_key(|p| p.bar);
        pts.dedup_by_key(|p| p.bar);
        if pts.first().is_none_or(|p| p.bar != 0) {
            pts.insert(
                0,
                MeterPoint {
                    bar: 0,
                    sig: TimeSignature::default(),
                },
            );
        }
        let mut cum_beat = vec![0.0; pts.len()];
        for i in 1..pts.len() {
            cum_beat[i] = cum_beat[i - 1]
                + f64::from(pts[i].bar - pts[i - 1].bar) * pts[i - 1].sig.bar_length_in_beats();
        }
        Self { pts, cum_beat }
    }

    pub fn points(&self) -> &[MeterPoint] {
        &self.pts
    }

    pub fn has_same_shape_as(&self, o: &MeterMap) -> bool {
        self.pts == o.pts
    }

    /// The signature in force at a quarter-note beat.
    pub fn meter_at(&self, beat: f64) -> TimeSignature {
        (0..self.pts.len())
            .rev()
            .find(|&i| beat >= self.cum_beat[i] - EPS)
            .map_or(self.pts[0].sig, |i| self.pts[i].sig)
    }

    /// The quarter-note beat at the start of a bar.
    pub fn bar_start_beat(&self, bar: i32) -> f64 {
        let bar = bar.max(0);
        let mut seg = 0;
        for (i, p) in self.pts.iter().enumerate() {
            if p.bar <= bar {
                seg = i;
            } else {
                break;
            }
        }
        self.cum_beat[seg]
            + f64::from(bar - self.pts[seg].bar) * self.pts[seg].sig.bar_length_in_beats()
    }

    /// The bar containing a beat.
    pub fn bar_for_beat(&self, beat: f64) -> i32 {
        if beat <= EPS {
            return 0;
        }
        let mut seg = 0;
        for (i, c) in self.cum_beat.iter().enumerate() {
            if *c <= beat + EPS {
                seg = i;
            } else {
                break;
            }
        }
        let bar_len = self.pts[seg].sig.bar_length_in_beats();
        let extra = if bar_len > 0.0 {
            ((beat - self.cum_beat[seg]) / bar_len + EPS).floor() as i32
        } else {
            0
        };
        self.pts[seg].bar + extra.max(0)
    }

    pub fn position_at(&self, beat: f64) -> Position {
        let bar = self.bar_for_beat(beat);
        let sig = self.meter_at(beat);
        let start = self.bar_start_beat(bar);
        let len = sig.beat_length_in_beats();
        if len <= 0.0 {
            return Position {
                bar,
                beat: 0,
                phase: 0.0,
            };
        }
        let off = (beat - start).max(0.0);
        let fb = (off / len + EPS).floor() as i32;
        Position {
            bar,
            beat: fb,
            phase: (off - f64::from(fb) * len) / len,
        }
    }

    /// The first felt-beat pulse at or after `beat`; before bar 0 (a count-in) the first signature
    /// is extrapolated.
    pub fn pulse_at_or_after(&self, beat: f64) -> Pulse {
        if beat < -EPS {
            let sig = self.pts[0].sig;
            let (len, bar_len) = (sig.beat_length_in_beats(), sig.bar_length_in_beats());
            if len <= 0.0 {
                return Pulse {
                    beat: 0.0,
                    downbeat: true,
                };
            }
            let pb = (beat / len - EPS).ceil() * len;
            let bars = if bar_len > 0.0 { pb / bar_len } else { 0.0 };
            return Pulse {
                beat: pb,
                downbeat: (bars - bars.round()).abs() < 1.0e-6,
            };
        }
        let bar = self.bar_for_beat(beat);
        let sig = self.meter_at(beat);
        let start = self.bar_start_beat(bar);
        let (len, bpb) = (sig.beat_length_in_beats(), sig.beats_per_bar());
        if len <= 0.0 || bpb <= 0 {
            return Pulse {
                beat: start,
                downbeat: true,
            };
        }
        let j = ((beat - start) / len - EPS).ceil() as i32;
        if j <= 0 {
            Pulse {
                beat: start,
                downbeat: true,
            }
        } else if j < bpb {
            Pulse {
                beat: start + f64::from(j) * len,
                downbeat: false,
            }
        } else {
            Pulse {
                beat: self.bar_start_beat(bar + 1),
                downbeat: true,
            }
        }
    }

    /// The nearest felt-beat grid line: the one definition of "the grid" every snap shares.
    pub fn nearest_grid_beat(&self, beat: f64) -> f64 {
        self.nearest_grid_beat_step(beat, self.meter_at(beat).beat_length_in_beats())
    }

    /// The nearest line of a grid of `step` quarter-note beats anchored on each bar's downbeat,
    /// clamped to the bar (a step need not divide it); a step of 0 or less snaps to bar lines.
    pub fn nearest_grid_beat_step(&self, beat: f64, step: f64) -> f64 {
        let pos = self.position_at(beat);
        let start = self.bar_start_beat(pos.bar);
        let next = self.bar_start_beat(pos.bar + 1);
        if step <= 0.0 {
            return if beat - start < next - beat {
                start
            } else {
                next
            };
        }
        let snapped = start + ((beat - start) / step).round() * step;
        if snapped > next {
            next
        } else if snapped < start {
            start
        } else {
            snapped
        }
    }
}
