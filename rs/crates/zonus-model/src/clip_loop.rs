//! A looped audio clip's cycle: which part of the source repeats, and where in it the clip's head
//! falls. One answer for the engine's render, the stream's read-ahead, the waveform and the seams
//! drawn over it, so none can repeat a different part than the others.
//!
//! A clip that names its loop's part (`boxtime::loop_region`, set as the loop is switched on: the
//! window as it was then) repeats exactly that, its head anywhere in it -- a split half or a
//! trimmed front keeps the same part and plays it from where it is. One that names none repeats
//! the source from its head to its end, as C++ does. Rust only (the person's decision of
//! 2026-10-27).

/// One cycle in source samples: `head` its first sample, `unit` its length, `phase` how far into
/// it the clip's head is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoopCycle {
    pub head: i64,
    pub unit: i64,
    pub phase: i64,
}

impl LoopCycle {
    /// The cycle of a clip whose head is at source sample `offset`, the source being `limit`
    /// samples long as the clip plays it, with `region` its loop's part when it names one.
    pub fn of(region: Option<(i64, i64)>, offset: i64, limit: i64) -> Self {
        match region {
            Some((start, len)) => {
                let head = start.clamp(0, limit.max(0));
                let unit = len.min(limit - head).max(1);
                Self {
                    head,
                    unit,
                    phase: (offset - head).rem_euclid(unit),
                }
            }
            None => Self {
                head: offset,
                unit: (limit - offset).max(1),
                phase: 0,
            },
        }
    }

    /// How far into the cycle the clip is `rel` samples after its head.
    pub fn position(&self, rel: i64) -> i64 {
        (self.phase + rel).rem_euclid(self.unit)
    }

    /// The source sample heard `rel` samples after the clip's head.
    pub fn source_at(&self, rel: i64) -> i64 {
        self.head + self.position(rel)
    }

    /// An offset brought into the cycle: the same point of it, inside its part of the source.
    pub fn wrap(&self, offset: i64) -> i64 {
        self.head + (offset - self.head).rem_euclid(self.unit)
    }

    /// Where the cycle starts again within a window of `length`, each after the clip's head: the
    /// first where the head's cycle ends.
    pub fn wraps(&self, length: i64) -> impl Iterator<Item = i64> + '_ {
        (0..)
            .map(move |k| self.unit - self.phase + k * self.unit)
            .take_while(move |&at| at < length)
            .filter(|&at| at > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_part_repeats_from_where_the_head_falls_in_it() {
        // The part [100, 140) of a 1000-sample source, the head 10 into it.
        let c = LoopCycle::of(Some((100, 40)), 110, 1000);
        assert_eq!((c.head, c.unit, c.phase), (100, 40, 10));
        assert_eq!(
            [0, 29, 30, 69, 70].map(|r| c.source_at(r)),
            [110, 139, 100, 139, 100]
        );
        assert_eq!(c.wraps(100).collect::<Vec<_>>(), [30, 70]);
        assert_eq!(c.wrap(150), 110, "past the part: the same point of it");
        assert_eq!(c.wrap(95), 135, "before it, too");
    }

    #[test]
    fn none_named_is_the_source_from_the_head_to_its_end() {
        let c = LoopCycle::of(None, 600, 1000);
        assert_eq!((c.head, c.unit, c.phase), (600, 400, 0));
        assert_eq!(c.source_at(450), 650);
        assert_eq!(c.wraps(1000).collect::<Vec<_>>(), [400, 800]);
    }

    #[test]
    fn a_part_past_a_shorter_source_is_cut_to_it() {
        let c = LoopCycle::of(Some((900, 400)), 900, 1000);
        assert_eq!(c.unit, 100);
    }
}
