//! Comps and takes under a moving tempo (TS-3): the comp half of `tests/Tests_FollowTempoTakes.cpp`,
//! case for case -- the region, each take by its own span, the splice map, the same beats measured
//! the same way, a trimmed take over seven tempo changes, and the reported comp sequence. C++ read a
//! runtime clip or take back; here the graph is read through `boxtime` and `take_window`, with the
//! media length noted as the runtime reports it (`note_media_length`). The hand-placed markers are
//! `follow_tempo_markers.rs`; the audible half and the render path's lengths are
//! `zonus-engine/tests/follow_tempo_render.rs`; the render against the C++ app is the oracle's
//! (`rs/tools/oracle`, `follow_render`).

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::project::{ClipInput, Project, WarpMarker};
use zonus_model::tempo_map::TempoMap;
use zonus_model::timeline::{CompSegment, TempoPoint};

pub(crate) const SR: i64 = 48000;

/// A project at 48 kHz and 120 BPM with one track "A".
pub(crate) fn fx() -> (Project, Uuid) {
    let mut p = Project::new();
    p.prepare_for_engine(SR as f64);
    p.set_tempo(120.0);
    let t = p.add_track("A", Uuid::nil());
    (p, t)
}

/// A clip of `len` samples of `media` at `start`, the media's length reported as the runtime does.
pub(crate) fn clip(p: &mut Project, t: Uuid, media: &str, start: i64, len: i64) -> Uuid {
    let id = p.add_clip(
        t,
        &ClipInput {
            name: media.into(),
            start,
            length: len,
            media: media.into(),
            ..ClipInput::default()
        },
        "",
    );
    p.note_media_length(media, Some(len));
    id
}

fn comp_len(p: &Project, cg: Uuid) -> i64 {
    p.graph()
        .get_box(cg)
        .map_or(0, |b| boxtime::loop_length(b, &p.time_conv()))
}

fn comp_start(p: &Project, cg: Uuid) -> i64 {
    p.graph()
        .get_box(cg)
        .map_or(0, |b| boxtime::start(b, &p.time_conv()))
}

/// (start, end) of a take as it plays inside its comp.
fn take_span(p: &Project, cg: Uuid, take: Uuid) -> (i64, i64) {
    let w = p.take_window(take, comp_start(p, cg)).expect("a take");
    (w.start, w.start + w.length)
}

fn take_len(p: &Project, cg: Uuid, take: Uuid) -> i64 {
    let (a, b) = take_span(p, cg, take);
    b - a
}

pub(crate) fn manual(markers: &[WarpMarker]) -> Option<usize> {
    markers.iter().position(|m| !m.automatic)
}

pub(crate) fn tp(beat: f64, bpm: f64, ramp: bool) -> TempoPoint {
    TempoPoint { beat, bpm, ramp }
}

/// C++ "a comp result follows, and each take by its own span" (`Tests_FollowTempoTakes.cpp:203`).
#[test]
fn a_comp_result_follows_and_each_take_by_its_own_span() {
    let (mut p, t) = fx();
    let c1 = clip(&mut p, t, "a.wav", 0, 48000);
    let c2 = clip(&mut p, t, "b.wav", 48000, 48000);
    let cg = p.clips_to_comp(&[c1, c2]);
    assert!(!cg.is_nil(), "two clips became one comp");
    let takes = p.take_ids(cg);
    assert_eq!(takes.len(), 2, "with two takes");
    let len_before = comp_len(&p, cg);
    assert!(len_before > 0, "the region has a length ({len_before})");

    p.set_comp_follow_tempo(cg, true)
        .expect("follow tempo goes on");
    assert!(
        p.is_clip_following_tempo(cg),
        "the comp reads back as following the tempo"
    );
    assert_eq!(
        comp_len(&p, cg),
        len_before,
        "switching it on moved nothing"
    );

    p.set_tempo(60.0);
    let doubled = comp_len(&p, cg);
    println!("region {len_before} -> {doubled}");
    assert!(
        (doubled - len_before * 2).abs() < 200,
        "the region doubled ({doubled} vs {})",
        len_before * 2
    );
    for id in &takes {
        let r = p.clip_stretch_ratio(*id);
        assert!(
            (r - 2.0).abs() < 0.02,
            "each take is stretched to match ({r:.3})"
        );
    }
    let (t0, t1) = (take_span(&p, cg, takes[0]), take_span(&p, cg, takes[1]));
    assert!(
        (t1.0 - t0.1).abs() < 200,
        "still butted together ({} -> {})",
        t0.1,
        t1.0
    );

    // A tempo point between them bends them differently: the anchors are on the takes.
    p.set_tempo(120.0);
    p.add_tempo_point(2.0, 60.0, false);
    let (r0, r1) = (
        p.clip_stretch_ratio(takes[0]),
        p.clip_stretch_ratio(takes[1]),
    );
    assert!(
        (r1 / r0 - 2.0).abs() < 0.05,
        "the take past the tempo point is stretched twice as much ({r0:.3} / {r1:.3})"
    );

    // From a real project: the takes sit RELATIVE to a region start that does not move, and the
    // splice map's boundaries are absolute timeline samples; both must move with the region.
    p.set_tempo(120.0);
    let (rgn0, rgn_len) = (comp_start(&p, cg), comp_len(&p, cg));
    let seg = |from, to, lane| CompSegment { from, to, lane };
    p.set_comp_segments(
        cg,
        &[
            seg(rgn0, rgn0 + rgn_len / 2, 0),
            seg(rgn0 + rgn_len / 2, rgn0 + rgn_len, 1),
        ],
    );
    let seg_before = p.comp_segments(cg);
    assert_eq!(seg_before.len(), 2, "a splice map across the comp");
    assert_eq!(
        seg_before.last().unwrap().to,
        rgn0 + rgn_len,
        "covering it exactly"
    );

    // A tempo ramp BEFORE the comp: its start beat no longer lands on its start sample.
    p.add_tempo_point(0.0, 90.0, true);
    p.add_tempo_point(8.0, 150.0, true);
    assert_eq!(
        take_span(&p, cg, takes[0]).0,
        comp_start(&p, cg),
        "the first take still starts exactly at the region, no gap"
    );
    let seg_after = p.comp_segments(cg);
    assert_eq!(
        seg_after.len(),
        seg_before.len(),
        "the splice map is still there"
    );
    assert_ne!(
        seg_after.last().unwrap().to,
        seg_before.last().unwrap().to,
        "and it moved with the region ({} -> {})",
        seg_before.last().unwrap().to,
        seg_after.last().unwrap().to
    );
    let end = comp_start(&p, cg) + comp_len(&p, cg);
    println!(
        "splice end {} against region end {end}",
        seg_after.last().unwrap().to
    );
    assert!(
        (seg_after.last().unwrap().to - end).abs() < 300,
        "reaching its end, so no tail plays nothing"
    );
    assert_eq!(seg_after[0].from, comp_start(&p, cg), "and starting at it");

    // Off leaves it where it plays, and stops following.
    p.set_comp_follow_tempo(cg, false).unwrap();
    let held = comp_len(&p, cg);
    p.set_tempo(200.0);
    assert_eq!(
        comp_len(&p, cg),
        held,
        "switched off, a tempo change moves it no more"
    );
}

/// C++ "a comp and its take measure the SAME beats the same way" (`Tests_FollowTempoTakes.cpp:305`).
#[test]
fn a_comp_and_its_take_measure_the_same_beats_the_same_way() {
    // From comptest.zproj: anchors 3.999995 and 29.9221 on both the comp and the take.
    let pts = vec![
        tp(0.0, 120.0, true),
        tp(10.964285714285714, 115.0, true),
        tp(16.0, 192.68817204301075, true),
        tp(22.964285714285715, 104.28571428571428, true),
    ];
    let map = TempoMap::new(pts);
    let (start_beat, beats) = (3.999995028612913, 29.92210297691625);
    let region_start_sec = 96737.0 / SR as f64;
    let comp_span = ((map.beat_to_time(start_beat + beats) - map.beat_to_time(start_beat))
        * SR as f64)
        .round() as i64;
    let beat_of_sample = map.time_to_beat(region_start_sec);
    let take_span =
        ((map.beat_to_time(beat_of_sample + beats) - region_start_sec) * SR as f64).round() as i64;
    println!("comp span {comp_span}, take span {take_span}");
    assert!(comp_span > 0 && take_span > 0, "both spans are real");
    assert!(
        (comp_span - take_span).abs() < 500,
        "the SAME beats from the SAME start come out the same length ({comp_span} vs {take_span})"
    );

    // The file's numbers cannot both be right: a take dragged shorter by hand, then a tempo move.
    let (mut p, t) = fx();
    let c1 = clip(&mut p, t, "a.wav", 0, 96000);
    let cg = p.clips_to_comp(&[c1]);
    let takes = p.take_ids(cg);
    p.set_comp_follow_tempo(cg, true).expect("follow on");
    let len0 = take_len(&p, cg, takes[0]);

    p.set_take_edit(takes[0], 0, 0, 24000);
    let shortened = take_len(&p, cg, takes[0]);
    assert!(
        (shortened - (len0 - 24000)).abs() < 200,
        "a take dragged shorter is shorter ({shortened})"
    );

    p.set_tempo(60.0);
    let after = take_len(&p, cg, takes[0]);
    println!("take {len0} -> {shortened} -> {after}");
    assert!(
        (after - shortened * 2).abs() < 400,
        "the tempo change doubles THAT, not the length it used to be ({after} vs {})",
        shortened * 2
    );
    let region = comp_len(&p, cg);
    assert!(
        (region - len0 * 2).abs() < 600,
        "the region doubled by its own beats, untouched by the take's trim ({region} vs {})",
        len0 * 2
    );
}

/// C++ "a TRIMMED take keeps its length across a tempo change" (`Tests_FollowTempoTakes.cpp:377`).
/// The render path's half (what Rubber Band produced) is in the engine's test.
#[test]
fn a_trimmed_take_keeps_its_length_across_a_tempo_change() {
    let (mut p, t) = fx();
    p.set_follow_tempo_realtime(false);
    let c1 = clip(&mut p, t, "a.wav", 0, 96000);
    let cg = p.clips_to_comp(&[c1]);
    let takes = p.take_ids(cg);
    assert_eq!(takes.len(), 1, "a comp with one take");

    p.set_take_edit(takes[0], 0, 8000, 12000);
    let vis0 = take_len(&p, cg, takes[0]);
    assert!(
        (vis0 - (96000 - 8000 - 12000)).abs() < 200,
        "it plays what is left of it ({vis0})"
    );

    p.set_comp_follow_tempo(cg, true).expect("follow on");
    assert_eq!(
        take_len(&p, cg, takes[0]),
        vis0,
        "switching it on changes nothing"
    );

    // Warped, where the two measures part company.
    let wm = p.add_warp_marker_at_output(takes[0], 8000 + vis0 / 3);
    assert!(wm >= 0, "a warp marker on it");
    let dst = p.warp_markers(takes[0])[wm as usize].dst;
    p.move_warp_marker(takes[0], wm, dst + 9000);
    assert!(
        p.is_clip_warped(takes[0]),
        "dragged, so the take is genuinely bent"
    );
    let vis_bent = take_len(&p, cg, takes[0]);
    assert!(
        (vis_bent - vis0).abs() < 400,
        "bending it does not change how long it is ({vis_bent})"
    );

    p.set_tempo(60.0);
    let w = p.take_window(takes[0], comp_start(&p, cg)).unwrap();
    println!("trimmed take {vis0} -> {}", w.length);
    assert!(
        (w.length - vis0 * 2).abs() < 400,
        "it doubles, trims and all ({} vs {})",
        w.length,
        vis0 * 2
    );
    assert!(
        w.offset + w.length <= p.played_media_length_of(takes[0]),
        "without running off the end of what the stretch produces"
    );

    let mut worst = 0i64;
    for bpm in [90.0, 144.0, 75.0, 200.0, 60.0, 110.0, 120.0] {
        p.set_tempo(bpm);
        let want = (vis0 as f64 * 120.0 / bpm).round() as i64;
        let got = take_len(&p, cg, takes[0]);
        worst = worst.max((got - want).abs());
    }
    println!("seven tempo changes, worst {worst} samples off");
    assert!(
        worst < 400,
        "seven tempo changes and it is still the right length (worst {worst})"
    );
    let back = take_len(&p, cg, takes[0]);
    assert!(
        (back - vis0).abs() < 200,
        "and back at 120 it is what it was ({back} vs {vis0})"
    );
}

/// C++ "the reported comp sequence - warp markers, then move a tempo point"
/// (`Tests_FollowTempoTakes.cpp:470`), the document half; the audible half is the engine's.
#[test]
fn the_reported_comp_sequence_restretches_the_takes_and_the_marker_holds_its_beat() {
    let (mut p, t) = fx();
    let c1 = clip(&mut p, t, "a.wav", 0, 192000);
    let c2 = clip(&mut p, t, "b.wav", 192000, 192000);
    let cg = p.clips_to_comp(&[c1, c2]);
    let takes = p.take_ids(cg);
    assert_eq!(takes.len(), 2, "a comp of two takes");
    p.set_comp_follow_tempo(cg, true).expect("follow on");

    p.add_tempo_point(4.0, 120.0, true);
    p.add_tempo_point(8.0, 120.0, true);
    p.add_tempo_point(12.0, 120.0, true);

    for id in &takes {
        let w = p.take_window(*id, comp_start(&p, cg)).unwrap();
        let mid = w.offset + w.length / 2;
        assert!(
            p.add_warp_marker(*id, mid) >= 0,
            "a warp marker on it at {mid}"
        );
    }
    let marker_before: Vec<WarpMarker> = p
        .warp_markers(takes[0])
        .into_iter()
        .filter(|m| !m.automatic)
        .collect();
    assert_eq!(
        marker_before.len(),
        1,
        "one hand-placed marker on the first take"
    );

    let (ratio0, ratio1) = (
        p.clip_stretch_ratio(takes[0]),
        p.clip_stretch_ratio(takes[1]),
    );
    let len0 = take_len(&p, cg, takes[0]);

    p.set_tempo_point_bpm(2, 180.0); // the middle point

    let (n0, n1) = (
        p.clip_stretch_ratio(takes[0]),
        p.clip_stretch_ratio(takes[1]),
    );
    println!("ratios {ratio0:.4} -> {n0:.4} / {ratio1:.4} -> {n1:.4}");
    assert!(
        (n0 - ratio0).abs() > 0.01 || (n1 - ratio1).abs() > 0.01,
        "moving a tempo point restretches the takes"
    );
    let len_now = take_len(&p, cg, takes[0]);
    assert_ne!(
        len_now, len0,
        "and it really plays a different length ({len_now} vs {len0})"
    );

    let after = p.warp_markers(takes[0]);
    let mine = manual(&after).expect("the hand-placed marker is still there");
    assert_eq!(
        after[mine].src, marker_before[0].src,
        "pinned to the same audio"
    );
    assert!(
        marker_before[0].beat >= 0.0,
        "the marker knows its beat straight away ({:.4})",
        marker_before[0].beat
    );
    let beat_now = after[mine].beat;
    assert!(
        (beat_now - marker_before[0].beat).abs() < 1.0e-6,
        "and the tempo move leaves it there ({beat_now:.4})"
    );

    p.set_tempo_point_bpm(1, 75.0);
    let later = p.warp_markers(takes[0]);
    let mine_later = manual(&later).expect("the marker is still hand-placed");
    assert!(
        (later[mine_later].beat - beat_now).abs() < 1.0e-6,
        "still on its beat after a second tempo move ({:.4})",
        later[mine_later].beat
    );
    assert_ne!(
        later[mine_later].dst, after[mine].dst,
        "with its output position following that beat ({} -> {})",
        after[mine].dst, later[mine_later].dst
    );

    // The tempo's own markers are in there, and they bend the take inside itself.
    let gen_n = after.iter().filter(|m| m.automatic).count();
    assert!(
        gen_n >= 3,
        "the tempo generated markers inside the take ({gen_n})"
    );
    let mut worst = (0.0f64, 0.0f64, 0.0f64);
    for i in 1..after.len() - 1 {
        let a = p.warp_segment_rate(takes[0], &after, i as i32 - 1);
        let b = p.warp_segment_rate(takes[0], &after, i as i32);
        if a > 0.0 && b > 0.0 && (a - b).abs() > worst.0 {
            worst = ((a - b).abs(), a, b);
        }
    }
    assert!(
        worst.0 > 0.01,
        "and the take really bends inside itself ({:.4} / {:.4})",
        worst.1,
        worst.2
    );
}
