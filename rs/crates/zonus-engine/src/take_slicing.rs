//! Slicing a loop recording into per-pass takes (the C++ `engine/TakeSlicing.h`).
//!
//! A loop recording writes one file while the playhead cycles; each full pass becomes a take, and
//! so does the final partial pass when it is at least `min_tail` long. The floor only drops
//! slivers from block-granular wrapping and latency trimming, not musical partials, and the first
//! take is always kept (a sub-loop take). Each take then windows the ONE shared recording
//! (offset = head + range offset), so a trim can reveal audio recorded outside its pass.

use crate::types::SampleCount;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TakeRange {
    pub offset: SampleCount,
    pub length: SampleCount,
}

pub fn compute_take_ranges(
    total: SampleCount,
    loop_length: SampleCount,
    min_tail: SampleCount,
) -> Vec<TakeRange> {
    let mut ranges = Vec::new();
    if loop_length <= 0 || total <= 0 {
        return ranges;
    }
    let mut offset = 0;
    while offset < total {
        let length = loop_length.min(total - offset);
        // full pass, a kept partial, or the first
        if offset == 0 || length >= loop_length || length >= min_tail {
            ranges.push(TakeRange { offset, length });
        }
        offset += loop_length;
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(offset: SampleCount, length: SampleCount) -> TakeRange {
        TakeRange { offset, length }
    }

    #[test]
    fn passes_partials_and_slivers() {
        assert_eq!(
            compute_take_ranges(250, 100, 0),
            [r(0, 100), r(100, 100), r(200, 50)]
        );
        assert_eq!(
            compute_take_ranges(205, 100, 10),
            [r(0, 100), r(100, 100)],
            "a sliver is dropped"
        );
        assert_eq!(
            compute_take_ranges(5, 100, 10),
            [r(0, 5)],
            "the first take always stays"
        );
        assert!(compute_take_ranges(100, 0, 0).is_empty());
        assert!(compute_take_ranges(0, 100, 0).is_empty());
    }
}
