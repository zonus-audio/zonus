//! An automation envelope (the C++ `engine/AutomationCurve`): sorted points, the LAST of several at
//! one position kept, and one function that answers the value at a sample position. In the model
//! because the model configures both of its shape axes and the lane draws from the same curve the
//! engine plays; the engine re-exports it.
//!
//! Outside the points the curve is flat. Between two of them the segment's shape is the first
//! point's: linear, hold, a bend pulled by a tension, or an S. The fraction along a segment is taken
//! in BEATS where the tempo bends (a linear segment is straight on the ruler it is drawn on), and the
//! value is interpolated on the target's own axis where it has one (a fader's taper, a parameter's
//! skew), so a segment marked linear is straight on the lane and in the ear.

use crate::tempo_map::TempoMap;

/// The shape of the segment after a point (C++ `AutoSegment`), stored as its number: 0 linear,
/// 1 hold, 2 bend, 3 smooth. A number C++ does not name is carried as it is.
pub const LINEAR: i32 = 0;
pub const HOLD: i32 = 1;
pub const BEND: i32 = 2;
pub const SMOOTH: i32 = 3;

/// A bend's tension is clamped to this either way.
pub const MAX_TENSION: f64 = 0.99;

/// A value at a sample position, in the property's own units, and the shape of what follows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutomationPoint {
    pub pos: i64,
    pub value: f64,
    pub curve: i32,
    pub tension: f64,
}

impl AutomationPoint {
    pub fn new(pos: i64, value: f64) -> Self {
        Self {
            pos,
            value,
            curve: LINEAR,
            tension: 0.0,
        }
    }
}

/// `AutomationCurve::setPoints`: stably sorted by position, and where several share one position
/// the last one given wins.
pub fn canonical(mut points: Vec<AutomationPoint>) -> Vec<AutomationPoint> {
    points.sort_by_key(|p| p.pos);
    let mut out: Vec<AutomationPoint> = Vec::with_capacity(points.len());
    for p in points {
        match out.last_mut() {
            Some(last) if last.pos == p.pos => *last = p,
            _ => out.push(p),
        }
    }
    out
}

/// A value axis: a range, and its skew, symmetric or not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValueRange {
    pub start: f64,
    pub end: f64,
    pub skew: f64,
    pub symmetric_skew: bool,
}

impl ValueRange {
    pub fn linear(start: f64, end: f64) -> Self {
        Self {
            start,
            end,
            skew: 1.0,
            symmetric_skew: false,
        }
    }

    pub fn to_normalised(&self, v: f64) -> f64 {
        let p = ((v - self.start) / (self.end - self.start)).clamp(0.0, 1.0);
        if self.skew == 1.0 {
            return p;
        }
        if !self.symmetric_skew {
            return p.powf(self.skew);
        }
        let d = 2.0 * p - 1.0;
        (1.0 + d.abs().powf(self.skew) * if d < 0.0 { -1.0 } else { 1.0 }) / 2.0
    }

    pub fn from_normalised(&self, p: f64) -> f64 {
        let mut p = p.clamp(0.0, 1.0);
        if !self.symmetric_skew {
            if self.skew != 1.0 && p > 0.0 {
                p = (p.ln() / self.skew).exp();
            }
            return self.start + (self.end - self.start) * p;
        }
        let mut d = 2.0 * p - 1.0;
        if self.skew != 1.0 && d != 0.0 {
            d = (d.abs().ln() / self.skew).exp() * if d < 0.0 { -1.0 } else { 1.0 };
        }
        self.start + (self.end - self.start) / 2.0 * (1.0 + d)
    }
}

/// The curve: canonical points and the two shape axes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AutomationCurve {
    pts: Vec<AutomationPoint>,
    range: Option<ValueRange>,
    tempo: Option<(TempoMap, f64)>,
}

/// Reshapes `u` for a bend: `u(1 + t) / (1 - t + 2tu)`, monotonic for |t| < 1 and exactly mirror
/// symmetric, so dragging a bend up and back down lands on the same curve.
pub fn bend_shape(u: f64, tension: f64) -> f64 {
    let t = tension.clamp(-MAX_TENSION, MAX_TENSION);
    let u = u.clamp(0.0, 1.0);
    if t == 0.0 {
        return u;
    }
    (u * (1.0 + t)) / (1.0 - t + 2.0 * t * u)
}

/// The S, a raised cosine: the curve a clip's S-curve fade draws too.
pub fn smooth_shape(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    0.5 - 0.5 * (u * std::f64::consts::PI).cos()
}

impl AutomationCurve {
    pub fn new(points: Vec<AutomationPoint>) -> Self {
        Self {
            pts: canonical(points),
            ..Self::default()
        }
    }

    pub fn set_points(&mut self, points: Vec<AutomationPoint>) {
        self.pts = canonical(points);
    }

    /// Interpolate on this axis; none is plain linear (a pan, a width, a wet).
    pub fn set_value_range(&mut self, r: Option<ValueRange>) {
        self.range = r;
    }
    pub fn value_range(&self) -> Option<ValueRange> {
        self.range
    }

    /// Take the fraction along a segment in beats of `map`; kept only where the map bends, since a
    /// constant tempo makes beats and time proportional.
    pub fn set_time_domain(&mut self, map: &TempoMap, sample_rate: f64) {
        let p = map.points();
        let bends = sample_rate > 0.0 && p.windows(2).any(|w| (w[1].bpm - w[0].bpm).abs() > 1.0e-9);
        self.tempo = bends.then(|| (map.clone(), sample_rate));
    }
    pub fn has_time_domain(&self) -> bool {
        self.tempo.is_some()
    }

    pub fn points(&self) -> &[AutomationPoint] {
        &self.pts
    }
    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }
    pub fn len(&self) -> usize {
        self.pts.len()
    }

    /// The value at `pos`, binary-searched. An empty curve answers 0, which nobody should rely on:
    /// a lane with no points is never published to the engine.
    pub fn value_at(&self, pos: i64) -> f64 {
        let (Some(first), Some(last)) = (self.pts.first(), self.pts.last()) else {
            return 0.0;
        };
        if pos <= first.pos {
            return first.value;
        }
        if pos >= last.pos {
            return last.value;
        }
        let i = self.pts.partition_point(|p| p.pos <= pos);
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        if a.curve == HOLD {
            return a.value;
        }
        let span = (b.pos - a.pos) as f64;
        if span <= 0.0 {
            return b.value;
        }
        let mut u = (pos - a.pos) as f64 / span;
        if let Some((map, sr)) = &self.tempo {
            let ba = map.time_to_beat(a.pos as f64 / sr);
            let bb = map.time_to_beat(b.pos as f64 / sr);
            if bb > ba {
                u = ((map.time_to_beat(pos as f64 / sr) - ba) / (bb - ba)).clamp(0.0, 1.0);
            }
        }
        if a.curve == BEND {
            u = bend_shape(u, a.tension);
        } else if a.curve == SMOOTH {
            u = smooth_shape(u);
        }
        match self.range {
            None => a.value + (b.value - a.value) * u,
            Some(r) => {
                let (na, nb) = (r.to_normalised(a.value), r.to_normalised(b.value));
                r.from_normalised(na + (nb - na) * u)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::TempoPoint;

    fn pt(pos: i64, value: f64, curve: i32, tension: f64) -> AutomationPoint {
        AutomationPoint {
            pos,
            value,
            curve,
            tension,
        }
    }

    #[test]
    fn shapes_flat_ends_and_holds() {
        let c = AutomationCurve::new(vec![
            pt(100, 0.0, LINEAR, 0.0),
            pt(200, 1.0, HOLD, 0.0),
            pt(300, 0.0, LINEAR, 0.0),
        ]);
        assert_eq!(
            (
                c.value_at(0),
                c.value_at(150),
                c.value_at(250),
                c.value_at(400)
            ),
            (0.0, 0.5, 1.0, 0.0)
        );
        assert!(AutomationCurve::default().value_at(5) == 0.0);
        for (u, t) in [(0.3, 0.6), (0.8, -0.4)] {
            assert!(
                (1.0 - bend_shape(1.0 - u, -t) - bend_shape(u, t)).abs() < 1e-15,
                "mirror symmetric"
            );
        }
        assert_eq!((bend_shape(0.0, 0.7), bend_shape(1.0, 0.7)), (0.0, 1.0));
        assert!(
            bend_shape(0.5, 0.5) > 0.5,
            "a positive tension gets there sooner"
        );
        assert!((smooth_shape(0.5) - 0.5).abs() < 1e-15);
        let d = AutomationCurve::new(vec![pt(10, 1.0, LINEAR, 0.0), pt(10, 2.0, LINEAR, 0.0)]);
        assert_eq!(
            (d.len(), d.value_at(10)),
            (1, 2.0),
            "the last at one position wins"
        );
    }

    #[test]
    fn the_value_axis_and_the_ruler() {
        let r = ValueRange {
            start: 0.0,
            end: 2.0,
            skew: 0.5,
            symmetric_skew: false,
        };
        for v in [0.0, 0.1, 0.7, 2.0] {
            assert!((r.from_normalised(r.to_normalised(v)) - v).abs() < 1e-12);
        }
        let s = ValueRange {
            symmetric_skew: true,
            ..r
        };
        assert!((s.from_normalised(s.to_normalised(1.3)) - 1.3).abs() < 1e-12);
        assert_eq!(s.to_normalised(1.0), 0.5, "symmetric skew keeps the middle");
        let mut c = AutomationCurve::new(vec![pt(0, 0.0, LINEAR, 0.0), pt(100, 2.0, LINEAR, 0.0)]);
        c.set_value_range(Some(r));
        assert!(
            (c.value_at(50) - r.from_normalised(0.5)).abs() < 1e-12,
            "half way up the axis"
        );

        let flat = TempoMap::new(vec![TempoPoint {
            beat: 0.0,
            bpm: 120.0,
            ramp: false,
        }]);
        c.set_time_domain(&flat, 48000.0);
        assert!(
            !c.has_time_domain(),
            "a constant tempo is a proportion either way"
        );
        let ramp = TempoMap::new(vec![
            TempoPoint {
                beat: 0.0,
                bpm: 60.0,
                ramp: true,
            },
            TempoPoint {
                beat: 8.0,
                bpm: 180.0,
                ramp: true,
            },
        ]);
        let mut l = AutomationCurve::new(vec![
            pt(0, 0.0, LINEAR, 0.0),
            pt(48000 * 4, 1.0, LINEAR, 0.0),
        ]);
        l.set_time_domain(&ramp, 48000.0);
        let mid = (ramp.beat_to_time(ramp.time_to_beat(4.0) / 2.0) * 48000.0).round() as i64;
        assert!(
            (l.value_at(mid) - 0.5).abs() < 1e-4,
            "half way in beats is half way: {}",
            l.value_at(mid)
        );
    }
}
