//! The Browser's audition: a file's mono peaks and where a click seeks.

use zonus_app_core::audition::{mono_peaks, seek_to};

#[test]
fn the_peaks_are_the_loudest_channel_per_bucket_and_never_above_one() {
    // Left rises with time, right is loud in the middle.
    let mag = |c: usize, start: i64, _n: usize| -> f32 {
        if c == 0 {
            start as f32 / 100.0
        } else if (40..60).contains(&start) {
            2.0
        } else {
            0.0
        }
    };
    let p = mono_peaks(100, 2, 5, &mag);
    assert_eq!(
        p,
        [0.0, 0.2, 1.0, 0.6, 0.8],
        "the louder channel, clamped to 1"
    );
    assert!(mono_peaks(0, 2, 5, &mag).is_empty());
    assert_eq!(
        mono_peaks(3, 1, 8, &|_, _, _| 0.5).len(),
        3,
        "no more buckets than samples"
    );
    assert_eq!(seek_to(48000, 0.5), 24000);
    assert_eq!(seek_to(48000, 2.0), 48000, "clamped");
}
