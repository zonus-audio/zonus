//! A warp as something that can be PLAYED rather than rendered (the C++ `engine/WarpSchedule.h`).
//!
//! Rubber Band offers two ways to vary a stretch across a piece of audio: a key-frame map, which is
//! offline only, or a time ratio changed between blocks, which real-time mode allows. A piecewise
//! linear source-to-output map IS a schedule of rates, one per segment, so this is the marker list
//! in the form the streaming path can use: sorted pinned points, plus a plain rate either side of
//! the outermost ones (where the library stretches uniformly to make the total come out right).
//!
//! **A schedule with no points is the ordinary uniform stretch** at `head_rate`, so the streaming
//! player has one path rather than two.
//!
//! It lives in the model because the model builds it (`Project::warp_schedule_for`) and the engine
//! plays it; the engine re-exports it.

use crate::media_identity::Fnv1a64;

/// FNV-1a's 64-bit prime; the offset basis is `Fnv1a64`'s (C++'s, a digit short).
const FNV_PRIME: u64 = 1_099_511_628_211;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub src: i64,
    pub dst: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WarpSchedule {
    /// Sorted by `src`, strictly increasing in both.
    pub points: Vec<Point>,
    /// Before the first point, and everywhere when there are none.
    pub head_rate: f64,
    /// After the last point.
    pub tail_rate: f64,
}

impl Default for WarpSchedule {
    fn default() -> Self {
        Self::uniform(1.0)
    }
}

/// `std::llround` as an `i64`: ties away from zero, which is what `f64::round` does.
fn llround(v: f64) -> i64 {
    v.round() as i64
}

impl WarpSchedule {
    /// The plain stretch at one rate.
    pub fn uniform(rate: f64) -> Self {
        Self {
            points: Vec::new(),
            head_rate: rate,
            tail_rate: rate,
        }
    }

    pub fn is_warped(&self) -> bool {
        !self.points.is_empty()
    }

    /// Everything about this mapping folded into one number, so a picture drawn through it can be
    /// cached and the cache can tell when it moved. The rates go in at 1e-9, far finer than a pixel.
    pub fn signature(&self) -> u64 {
        let mut h = Fnv1a64::default().value;
        let mut fold = |v: u64| h = (h ^ v).wrapping_mul(FNV_PRIME);
        fold(self.points.len() as u64);
        for p in &self.points {
            fold(p.src as u64);
            fold(p.dst as u64);
        }
        fold(llround(self.head_rate * 1.0e9) as u64);
        fold(llround(self.tail_rate * 1.0e9) as u64);
        h
    }

    /// The instantaneous rate at a source sample: output samples produced per source sample.
    pub fn rate_at_source(&self, s: i64) -> f64 {
        let Some(first) = self.points.first() else {
            return self.head_rate;
        };
        if s < first.src {
            return self.head_rate;
        }
        for w in self.points.windows(2) {
            if s < w[1].src {
                let (ds, dd) = (w[1].src - w[0].src, w[1].dst - w[0].dst);
                return if ds > 0 {
                    dd as f64 / ds as f64
                } else {
                    self.head_rate
                };
            }
        }
        self.tail_rate
    }

    /// Where the next rate change is after `s`, so a caller can push a chunk that runs at ONE rate
    /// rather than averaging over a boundary; -1 when there is none ahead.
    pub fn next_break_after(&self, s: i64) -> i64 {
        self.points.iter().find(|p| p.src > s).map_or(-1, |p| p.src)
    }

    pub fn output_for_source(&self, s: i64) -> i64 {
        let (Some(first), Some(last)) = (self.points.first(), self.points.last()) else {
            return llround(s as f64 * self.head_rate);
        };
        if s <= first.src {
            return first.dst - llround((first.src - s) as f64 * self.head_rate);
        }
        for w in self.points.windows(2) {
            if s < w[1].src {
                let (ds, dd) = (w[1].src - w[0].src, w[1].dst - w[0].dst);
                let f = if ds > 0 {
                    (s - w[0].src) as f64 / ds as f64
                } else {
                    0.0
                };
                return w[0].dst + llround(dd as f64 * f);
            }
        }
        last.dst + llround((s - last.src) as f64 * self.tail_rate)
    }

    pub fn source_for_output(&self, o: i64) -> i64 {
        let head = self.head_rate.max(1.0e-6);
        let (Some(first), Some(last)) = (self.points.first(), self.points.last()) else {
            return llround(o as f64 / head);
        };
        if o <= first.dst {
            return first.src - llround((first.dst - o) as f64 / head);
        }
        for w in self.points.windows(2) {
            if o < w[1].dst {
                let (ds, dd) = (w[1].src - w[0].src, w[1].dst - w[0].dst);
                let f = if dd > 0 {
                    (o - w[0].dst) as f64 / dd as f64
                } else {
                    0.0
                };
                return w[0].src + llround(ds as f64 * f);
            }
        }
        last.src + llround((o - last.dst) as f64 / self.tail_rate.max(1.0e-6))
    }

    /// The same mapping for the source read back to front (`src_len` long): the source sample `s`
    /// of the mirror is `src_len - s` of this, and its output is `out_len - output` with `out_len`
    /// this schedule's output for the whole source. What a reversed clip streams through: the
    /// stretcher runs forwards over the reversed reading, so each segment keeps its rate and the
    /// segments come in the opposite order.
    pub fn mirrored(&self, src_len: i64) -> WarpSchedule {
        let out_len = self.output_for_source(src_len);
        WarpSchedule {
            points: self
                .points
                .iter()
                .rev()
                .map(|p| Point {
                    src: src_len - p.src,
                    dst: out_len - p.dst,
                })
                .collect(),
            head_rate: self.tail_rate,
            tail_rate: self.head_rate,
        }
    }

    /// The same points, and rates within 1e-12: what decides whether a player must re-prime.
    pub fn same_as(&self, o: &WarpSchedule) -> bool {
        self.points == o.points
            && (self.head_rate - o.head_rate).abs() <= 1.0e-12
            && (self.tail_rate - o.tail_rate).abs() <= 1.0e-12
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bent() -> WarpSchedule {
        WarpSchedule {
            points: vec![
                Point { src: 0, dst: 0 },
                Point {
                    src: 1000,
                    dst: 2000,
                },
                Point {
                    src: 2000,
                    dst: 2500,
                },
            ],
            head_rate: 1.5,
            tail_rate: 0.75,
        }
    }

    #[test]
    fn rates_and_breaks_by_segment() {
        let s = bent();
        assert_eq!(s.rate_at_source(-1), 1.5);
        assert_eq!(s.rate_at_source(500), 2.0);
        assert_eq!(s.rate_at_source(1500), 0.5);
        assert_eq!(s.rate_at_source(2000), 0.75);
        assert_eq!(s.next_break_after(0), 1000);
        assert_eq!(s.next_break_after(1000), 2000);
        assert_eq!(s.next_break_after(2000), -1);
    }

    #[test]
    fn the_map_runs_both_ways() {
        let s = bent();
        for src in [-200, 0, 250, 1000, 1700, 2000, 2400] {
            let out = s.output_for_source(src);
            assert_eq!(s.source_for_output(out), src, "src {src} -> out {out}");
        }
        assert_eq!(s.output_for_source(-200), -300);
        assert_eq!(s.output_for_source(2400), 2800);
        let flat = WarpSchedule::uniform(2.0);
        assert_eq!(flat.output_for_source(5), 10);
        assert_eq!(flat.source_for_output(11), 6, "5.5 rounds away from zero");
    }

    #[test]
    fn the_mirror_maps_the_reversed_source_onto_the_reversed_output() {
        let s = bent();
        let len = 3000;
        let out_len = s.output_for_source(len);
        let m = s.mirrored(len);
        for src in [0, 250, 1000, 1700, 2000, 2400, 3000] {
            let want = out_len - s.output_for_source(len - src);
            assert_eq!(m.output_for_source(src), want, "mirrored src {src}");
        }
        assert_eq!(m.output_for_source(len), out_len, "the same total length");
        assert_eq!(
            (
                m.rate_at_source(100),
                m.rate_at_source(1500),
                m.rate_at_source(2500)
            ),
            (0.75, 0.5, 2.0),
            "the segments' rates in the opposite order"
        );
        let flat = WarpSchedule::uniform(1.5);
        assert!(
            flat.mirrored(1000).same_as(&flat),
            "a uniform stretch is its own mirror"
        );
    }

    #[test]
    fn the_signature_moves_with_the_mapping() {
        let s = bent();
        let mut t = bent();
        assert_eq!(s.signature(), t.signature());
        t.tail_rate += 1.0e-8;
        assert_ne!(s.signature(), t.signature());
        assert!(s.same_as(&bent()) && !s.same_as(&t));
    }
}
