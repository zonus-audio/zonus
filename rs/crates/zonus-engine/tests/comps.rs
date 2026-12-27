//! What a comp group renders, and the pure comp-map edits (the engine halves of
//! `Tests_CompsRender` "[comp paint]" / "[comp crossfade]" and `Tests_Comps` "[take slicing]" /
//! "[take edit]"). Persistence and undo go through the model and wait for the runtime reconcile.

use zonus_engine::audio_clip::AudioClip;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::comp_group::{
    CompGroup, apply_take_edit, default_xfade, derive_take_window, move_splice, overlay_segment,
    segment_range_at, used_ranges_for_lane, xfade_samples,
};
use zonus_engine::take_slicing::compute_take_ranges;
use zonus_model::timeline::{CompSegment, FadeCurve};

fn seg(from: i64, to: i64, lane: i32) -> CompSegment {
    CompSegment { from, to, lane }
}

fn dc(v: f32, len: usize, start: i64) -> AudioClip {
    AudioClip::from_channels("t", vec![vec![v; len]], start)
}

fn render(cg: &mut CompGroup, at: i64, n: usize) -> AudioBuffer {
    let mut out = AudioBuffer::new(1, n);
    cg.render_into(&mut out, at, n, None);
    out
}

#[test]
fn comp_paint() {
    let s = overlay_segment(&[], 0, 1000, 0, 300, 600, 1);
    assert_eq!(s, [seg(0, 300, 0), seg(300, 600, 1), seg(600, 1000, 0)]);
    let s2 = overlay_segment(&s, 0, 1000, 0, 500, 1000, 2);
    assert_eq!(s2, [seg(0, 300, 0), seg(300, 500, 1), seg(500, 1000, 2)]);
    let s3 = overlay_segment(&s, 0, 1000, 0, 300, 600, 0);
    assert_eq!(
        s3,
        [seg(0, 300, 0), seg(300, 600, 0), seg(600, 1000, 0)],
        "no auto-merge"
    );

    assert_eq!(
        move_splice(&s, 0, 200),
        [seg(0, 200, 0), seg(200, 600, 1), seg(600, 1000, 0)]
    );
    assert_eq!(
        move_splice(&s, 0, 0),
        [seg(0, 600, 1), seg(600, 1000, 0)],
        "the edge merges"
    );

    assert_eq!(used_ranges_for_lane(&[], 100, 900, 1, 1), [(100, 1000)]);
    assert!(used_ranges_for_lane(&[], 100, 900, 1, 0).is_empty());
    let segs = [seg(0, 300, 0), seg(300, 600, 1), seg(600, 1000, 0)];
    assert_eq!(
        used_ranges_for_lane(&segs, 0, 1000, 0, 0),
        [(0, 300), (600, 1000)]
    );
    assert_eq!(used_ranges_for_lane(&segs, 0, 1000, 0, 1), [(300, 600)]);
    assert!(used_ranges_for_lane(&segs, 0, 1000, 0, 2).is_empty());

    let p1 = segment_range_at(&segs, 0, 1000, 450);
    assert_eq!(p1, (300, 600));
    assert_eq!(segment_range_at(&segs, 0, 1000, 50), (0, 300));
    assert_eq!(segment_range_at(&[], 100, 900, 500), (100, 1000));
    let swapped = overlay_segment(&segs, 0, 1000, 0, p1.0, p1.1, 2);
    assert_eq!(
        swapped,
        [seg(0, 300, 0), seg(300, 600, 2), seg(600, 1000, 0)],
        "only the part"
    );
}

#[test]
fn comp_crossfade() {
    let mut cg = CompGroup::new();
    cg.set_region(0, 2000);
    cg.add_lane(Some(dc(1.0, 2000, 0)));
    cg.add_lane(Some(dc(-1.0, 2000, 0)));
    cg.set_segments(vec![seg(0, 1000, 0), seg(1000, 2000, 1)]);
    cg.set_xfade(200);
    let out = render(&mut cg, 0, 2000);
    let (core0, core1, mid) = (out.sample(0, 500), out.sample(0, 1500), out.sample(0, 1000));
    assert!(
        core0 > 0.99 && core1 < -0.99,
        "cores at full: {core0} {core1}"
    );
    assert!(
        mid.abs() < 0.05,
        "the equal-power centre sums complementary gains: {mid}"
    );

    cg.set_segments(vec![seg(0, 1000, 0), seg(1000, 2000, 0)]);
    let v = render(&mut cg, 0, 2000).sample(0, 1000);
    assert!(
        (v - 1.0).abs() < 0.01,
        "a same-take splice is seamless: {v}"
    );
}

#[test]
fn solo_mute_and_the_result_envelope() {
    let mut cg = CompGroup::new();
    cg.set_region(0, 1000);
    cg.add_lane(Some(dc(0.25, 1000, 0)));
    cg.add_lane(Some(dc(0.5, 1000, 0)));
    cg.set_active_lane(1);
    assert_eq!(
        render(&mut cg, 0, 1000).sample(0, 10),
        0.5,
        "an empty map plays the active lane"
    );

    cg.set_lane_solo(0, true);
    assert!(cg.solo_is_single());
    assert_eq!(
        render(&mut cg, 0, 1000).sample(0, 10),
        0.25,
        "one solo plays that lane whole"
    );
    cg.set_lane_solo(1, true);
    assert_eq!(
        render(&mut cg, 0, 1000).sample(0, 10),
        0.75,
        "two solos on an empty map sum"
    );
    cg.set_segments(vec![seg(0, 500, 0), seg(500, 1000, 2)]);
    cg.set_xfade(0);
    let out = render(&mut cg, 0, 1000);
    assert_eq!(
        (out.sample(0, 10), out.sample(0, 900)),
        (0.25, 0.0),
        "a map with two solos drops the rest"
    );
    cg.clear_solo();
    cg.set_segments(Vec::new());

    cg.set_gain(0.5);
    cg.set_fade_in(100, FadeCurve::Linear);
    let out = render(&mut cg, 0, 1000);
    let (s50, s500) = (out.sample(0, 50), out.sample(0, 500));
    assert!(
        (s50 - 0.125).abs() < 1e-6 && (s500 - 0.25).abs() < 1e-6,
        "gain and fade: {s50} {s500}"
    );
    let mut scratch = AudioBuffer::new(2, 1024);
    let mut out2 = AudioBuffer::new(1, 1000);
    cg.render_into(&mut out2, 0, 1000, Some(&mut scratch));
    assert_eq!(
        out2, out,
        "the caller's scratch gives what a local one does"
    );

    cg.set_muted(true);
    assert_eq!(render(&mut cg, 0, 1000).sample(0, 500), 0.0);
}

#[test]
fn comps_are_added_duplicated_and_removed_never_below_one() {
    let mut cg = CompGroup::new();
    assert_eq!((cg.num_comps(), cg.active_comp()), (1, 0));
    cg.set_segments(vec![seg(0, 10, 1)]);
    cg.set_xfade(7);
    let b = cg.duplicate_comp(0, "B");
    assert_eq!((b, cg.segments().len(), cg.xfade()), (1, 1, 7));
    cg.add_comp("C", Vec::new(), -3);
    assert_eq!((cg.active_comp(), cg.xfade()), (2, 0));
    cg.remove_comp(0);
    assert_eq!(
        (cg.num_comps(), cg.active_comp(), cg.comp_name(0)),
        (2, 1, "B")
    );
    cg.remove_comp(1);
    cg.remove_comp(0);
    assert_eq!(cg.num_comps(), 1, "never below one");
    cg.set_comps(Vec::new(), 5);
    assert_eq!((cg.num_comps(), cg.active_comp()), (1, 0));
}

#[test]
fn crossfade_lengths() {
    assert_eq!(xfade_samples(0.0, 48000.0), 0, "zero is a hard cut");
    assert_eq!(xfade_samples(0.001, 48000.0), 1);
    assert_eq!(default_xfade(48000.0), 480);
}

#[test]
fn take_slicing() {
    let lens = |r: &[zonus_engine::take_slicing::TakeRange]| -> Vec<(i64, i64)> {
        r.iter().map(|t| (t.offset, t.length)).collect()
    };
    let r = compute_take_ranges(100000, 48000, 0);
    assert_eq!(lens(&r), [(0, 48000), (48000, 48000), (96000, 4000)]);
    assert_eq!(lens(&compute_take_ranges(30000, 48000, 0)), [(0, 30000)]);
    assert_eq!(compute_take_ranges(150000, 48000, 0).len(), 4);
    assert_eq!(
        compute_take_ranges(96000 + 500, 48000, 1000).len(),
        2,
        "a sliver drops"
    );
    let r5 = compute_take_ranges(96000 + 2000, 48000, 1000);
    assert_eq!((r5.len(), r5[2].length), (3, 2000));
    let r = compute_take_ranges(100000 - 1000, 48000, 1000);
    assert_eq!(lens(&r), [(0, 48000), (48000, 48000), (96000, 3000)]);
}

#[test]
fn a_take_edit_and_its_inverse() {
    let mut clip = dc(0.5, 4000, 1000);
    apply_take_edit(&mut clip, 1000, 200, 500, 300);
    assert_eq!(clip.source_offset(), 500);
    assert_eq!(clip.length_samples(), 4000 - 500 - 300);
    assert_eq!(clip.start_sample(), 1000 + 200 + 500);
    let w = derive_take_window(&clip, 1000);
    assert_eq!((w.slide, w.trim_left, w.trim_right), (200, 500, 300));
    apply_take_edit(&mut clip, 1000, 0, 0, 0);
    assert_eq!(
        (
            clip.source_offset(),
            clip.length_samples(),
            clip.start_sample()
        ),
        (0, 4000, 1000)
    );
    apply_take_edit(&mut clip, 1000, 0, 9000, 9000);
    assert_eq!(
        (clip.source_offset(), clip.length_samples()),
        (4000, 0),
        "trims are kept to the take"
    );
}
