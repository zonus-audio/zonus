//! Edits on a comp map, pure (the free functions of the C++ `engine/CompGroup.h`): what the take
//! folder's paint, splice drag, lane removal and highlight compute. `timeline::segments_for_region`
//! is the sibling that re-tiles a map onto a new region.

use crate::time::SampleCount;
use crate::timeline::CompSegment;

fn seg(from: SampleCount, to: SampleCount, lane: i32) -> CompSegment {
    CompSegment { from, to, lane }
}

/// Where lane `lane` is audible: its segments, or with an empty map the whole region iff it is the
/// active lane. The take folder dims everything else.
pub fn used_ranges_for_lane(
    segs: &[CompSegment],
    region_start: SampleCount,
    region_length: SampleCount,
    active_lane: i32,
    lane: i32,
) -> Vec<(SampleCount, SampleCount)> {
    if segs.is_empty() {
        return if lane == active_lane {
            vec![(region_start, region_start + region_length)]
        } else {
            Vec::new()
        };
    }
    segs.iter()
        .filter(|s| s.lane == lane && s.to > s.from)
        .map(|s| (s.from, s.to))
        .collect()
}

/// The map after lane `removed` is deleted: its segments dropped (that part goes silent) and the
/// lanes above it shifted down.
pub fn reindex_lanes_after_removal(segs: &[CompSegment], removed: i32) -> Vec<CompSegment> {
    segs.iter()
        .filter(|s| s.lane != removed)
        .map(|s| {
            seg(
                s.from,
                s.to,
                if s.lane > removed { s.lane - 1 } else { s.lane },
            )
        })
        .collect()
}

/// The part covering `pos`: its segment, or the whole region when the map is empty or `pos` is in
/// no segment. Drives "click picks this lane for the part under the cursor".
pub fn segment_range_at(
    segs: &[CompSegment],
    region_start: SampleCount,
    region_length: SampleCount,
    pos: SampleCount,
) -> (SampleCount, SampleCount) {
    segs.iter()
        .find(|s| pos >= s.from && pos < s.to)
        .map_or((region_start, region_start + region_length), |s| {
            (s.from, s.to)
        })
}

/// Paint `lane` over `from .. to`, trimming or splitting what it overlaps and keeping the region
/// tiled; an empty map is first seeded with the whole region on the active lane. Adjacent parts of
/// one lane are NOT merged: boundaries stay explicit.
#[allow(clippy::too_many_arguments)]
pub fn overlay_segment(
    segs: &[CompSegment],
    region_start: SampleCount,
    region_end: SampleCount,
    active_lane: i32,
    from: SampleCount,
    to: SampleCount,
    lane: i32,
) -> Vec<CompSegment> {
    // jlimit, which does not assert the bounds' order
    let limit = |v: SampleCount| {
        if v < region_start {
            region_start
        } else if region_end < v {
            region_end
        } else {
            v
        }
    };
    let (from, to) = (limit(from), limit(to));
    if to <= from {
        return segs.to_vec();
    }
    let seeded;
    let segs = if segs.is_empty() {
        seeded = [seg(region_start, region_end, active_lane)];
        &seeded[..]
    } else {
        segs
    };
    let mut out = Vec::new();
    for s in segs {
        if s.from < from {
            out.push(seg(s.from, s.to.min(from), s.lane)); // left of the paint
        }
        if s.to > to {
            out.push(seg(s.from.max(to), s.to, s.lane)); // right of the paint
        }
    }
    out.push(seg(from, to, lane));
    // std::sort in C++ (not stable); equal starts keep their order here.
    out.sort_by_key(|s| s.from);
    out.retain(|s| s.to > s.from);
    out
}

/// Move the splice between parts `left` and `left + 1` to `boundary`, kept between their outer
/// edges. At an edge that part vanishes and the two merge into one.
pub fn move_splice(segs: &[CompSegment], left: i32, boundary: SampleCount) -> Vec<CompSegment> {
    if left < 0 || left as usize + 1 >= segs.len() {
        return segs.to_vec();
    }
    let l = left as usize;
    let (lo, hi) = (segs[l].from, segs[l + 1].to);
    let boundary = boundary.max(lo).min(hi);
    let mut out = Vec::new();
    for (j, s) in segs.iter().enumerate() {
        if j == l {
            if boundary > lo {
                out.push(seg(lo, boundary, s.lane));
            }
        } else if j == l + 1 {
            if hi > boundary {
                out.push(seg(boundary, hi, s.lane));
            }
        } else {
            out.push(*s);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn painting_splits_and_seeds() {
        let painted = overlay_segment(&[], 0, 100, 2, 40, 60, 1);
        assert_eq!(painted, [seg(0, 40, 2), seg(40, 60, 1), seg(60, 100, 2)]);
        let again = overlay_segment(&painted, 0, 100, 2, 50, 200, 0);
        assert_eq!(again, [seg(0, 40, 2), seg(40, 50, 1), seg(50, 100, 0)]);
        assert_eq!(overlay_segment(&painted, 0, 100, 2, 70, 70, 0), painted);
    }

    #[test]
    fn splices_move_and_merge() {
        let s = [seg(0, 40, 2), seg(40, 60, 1), seg(60, 100, 2)];
        assert_eq!(move_splice(&s, 0, 30)[..2], [seg(0, 30, 2), seg(30, 60, 1)]);
        assert_eq!(
            move_splice(&s, 1, 0),
            [seg(0, 40, 2), seg(40, 100, 2)],
            "kept between their outer edges"
        );
        assert_eq!(move_splice(&s, 2, 5), s);
        assert_eq!(move_splice(&s, 1, 40), [seg(0, 40, 2), seg(40, 100, 2)]);
    }

    #[test]
    fn lanes_ranges_and_removal() {
        let s = [seg(0, 40, 2), seg(40, 60, 1), seg(60, 100, 2)];
        assert_eq!(used_ranges_for_lane(&s, 0, 100, 0, 2), [(0, 40), (60, 100)]);
        assert_eq!(used_ranges_for_lane(&[], 10, 5, 3, 3), [(10, 15)]);
        assert!(used_ranges_for_lane(&[], 10, 5, 3, 1).is_empty());
        assert_eq!(segment_range_at(&s, 0, 100, 45), (40, 60));
        assert_eq!(segment_range_at(&[], 7, 3, 45), (7, 10));
        assert_eq!(
            reindex_lanes_after_removal(&s, 1),
            [seg(0, 40, 1), seg(60, 100, 1)]
        );
    }
}
