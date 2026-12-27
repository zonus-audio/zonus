//! Hand-placed warp markers under a moving tempo (TS-3): the marker half of
//! `tests/Tests_FollowTempoTakes.cpp` -- a marker keeps its bend and holds its beat, a drag passes a
//! generated marker, the generated ones belong to the tempo. The comps and takes are
//! `follow_tempo_takes.rs`, whose fixtures these use.

use super::follow_tempo_takes::{SR, clip, fx, manual, tp};
use zonus_model::project::WarpMarker;

/// C++ "a hand-placed marker keeps its place when the tempo moves" (`Tests_FollowTempoTakes.cpp:11`).
#[test]
fn a_hand_placed_marker_keeps_its_bend_when_the_tempo_moves() {
    let (mut p, t) = fx();
    let id = clip(&mut p, t, "c.wav", 0, 192000);
    let mine = p.add_warp_marker_at_output(id, 96000);
    assert!(mine >= 0, "a hand-placed marker");
    p.move_warp_marker(id, mine, 120000);
    assert!(
        p.is_clip_warped(id),
        "dragged, so the clip is genuinely bent"
    );

    let before = p.warp_markers(id);
    let rate0 = p.warp_segment_rate(id, &before, -1);
    let rate1 = p.warp_segment_rate(id, &before, mine);
    assert!(
        rate0 > 0.0 && rate1 > 0.0 && (rate0 - rate1).abs() > 0.1,
        "the two sides run at different rates ({rate0:.3}x / {rate1:.3}x)"
    );

    p.set_clip_follow_tempo(id, true).expect("follow on");
    p.set_tempo(60.0);

    // Found by its source point's kind, not the index it had: follow-tempo pinned the window edges.
    let after = p.warp_markers(id);
    let now = manual(&after).expect("the hand-placed marker is still there") as i32;
    let n0 = p.warp_segment_rate(id, &after, now - 1);
    let n1 = p.warp_segment_rate(id, &after, now);
    println!(
        "bend {:.4} -> {:.4}; slowed by {:.3} / {:.3}",
        rate0 / rate1,
        n0 / n1,
        n0 / rate0,
        n1 / rate1
    );
    assert!(
        (n0 / n1 - rate0 / rate1).abs() < 0.02,
        "the bend it describes survives the tempo change ({:.4} -> {:.4})",
        rate0 / rate1,
        n0 / n1
    );
    assert!(
        (n0 / rate0 - 2.0).abs() < 0.05 && (n1 / rate1 - 2.0).abs() < 0.05,
        "both sides slowed by the factor the clip did ({:.3} / {:.3})",
        n0 / rate0,
        n1 / rate1
    );
}

/// C++ "a hand-placed marker drags PAST a generated one" (`Tests_FollowTempoTakes.cpp:61`).
#[test]
fn a_hand_placed_marker_drags_past_a_generated_one() {
    let (mut p, t) = fx();
    let id = clip(&mut p, t, "c.wav", 0, 192000); // 8 beats at 120
    p.set_clip_follow_tempo(id, true).expect("follow on");
    p.add_tempo_point(3.0, 100.0, false);
    p.add_tempo_point(6.0, 140.0, false);

    let with_tempo = p.warp_markers(id);
    let generated_inside = with_tempo.iter().filter(|m| m.automatic).count();
    assert!(
        generated_inside >= 3,
        "generated markers across the clip ({generated_inside})"
    );

    let mine = p.add_warp_marker_at_output(id, 24000);
    assert!(
        mine >= 0,
        "a hand-placed marker before the first tempo point"
    );
    let my_src = p.warp_markers(id)[mine as usize].src;

    let fence = p
        .warp_markers(id)
        .iter()
        .find(|m| m.automatic && m.dst > 24000)
        .map_or(-1, |m| m.dst);
    assert!(
        fence > 24000,
        "with a generated marker beyond it at {fence}"
    );

    let target = fence + 20000;
    let landed = p.move_warp_marker(id, mine, target);
    assert!(
        (landed - target).abs() < 2,
        "it lands where it was dragged, not at the fence (asked {target}, got {landed})"
    );

    let out = p.warp_markers(id);
    assert!(
        out.windows(2)
            .all(|w| w[1].src > w[0].src && w[1].dst > w[0].dst),
        "every segment still runs forwards ({} markers)",
        out.len()
    );
    let still = out.iter().rposition(|m| !m.automatic).expect("mine");
    assert!(
        out[still].src == my_src && out[still].dst == landed,
        "still the marker the user placed, on the same audio"
    );

    // The whole span moves: with no hand-placed neighbour either side only the window edges stay.
    p.undo();
    let preview = p.warp_markers_after_move(id, mine, target);
    assert_eq!(
        p.warp_markers(id).len(),
        with_tempo.len() + 1,
        "asking for the preview changed nothing"
    );
    p.move_warp_marker(id, mine, target);
    let auto_left = preview.iter().filter(|m| m.automatic).count();
    assert_eq!(
        auto_left, 2,
        "the drag clears the span down to the window's own edges"
    );

    // Releasing puts the generated ones back ON the mapping the drag left, bending nothing.
    let end = *out.last().unwrap();
    let expect = my_src + (end.src - my_src) / 2;
    let actual = p.warp_output_to_source(id, &out, (landed + end.dst) / 2);
    println!("halfway source {actual} vs {expect}");
    assert!(
        (actual - expect).abs() < 200,
        "the markers it puts back bend nothing ({actual} vs {expect})"
    );

    let mut worst = 0i64;
    let mut o = out[0].dst;
    while o < end.dst {
        worst = worst.max(
            (p.warp_output_to_source(id, &preview, o) - p.warp_output_to_source(id, &out, o)).abs(),
        );
        o += 4800;
    }
    println!("preview against release, worst {worst} samples");
    assert!(
        worst < 200,
        "the drag preview placed the audio where the release did (worst {worst} samples)"
    );

    // The span is bounded by the hand-placed markers, not by the clip.
    p.undo();
    p.add_warp_marker_at_output(id, 110000);
    let two = p.warp_markers(id);
    let manual_idx: Vec<usize> = (0..two.len()).filter(|i| !two[*i].automatic).collect();
    assert!(manual_idx.len() == 2, "two hand-placed markers now");
    let (left, right) = (manual_idx[0], manual_idx[1]);
    let beyond: Vec<WarpMarker> = (right + 1..two.len() - 1)
        .filter(|i| two[*i].automatic)
        .map(|i| two[i])
        .collect();
    let inside: Vec<WarpMarker> = (left + 1..right)
        .filter(|i| two[*i].automatic)
        .map(|i| two[i])
        .collect();
    assert!(
        !beyond.is_empty(),
        "generated markers beyond it ({})",
        beyond.len()
    );
    assert!(!inside.is_empty(), "and between them ({})", inside.len());

    let bounded = p.warp_markers_after_move(id, left as i32, 92000);
    for b in &inside {
        assert!(
            !bounded.contains(b),
            "a generated marker inside gives way (src {})",
            b.src
        );
    }
    for b in &beyond {
        assert!(
            bounded.contains(b),
            "a generated marker past the other is untouched (src {})",
            b.src
        );
    }
    assert!(
        bounded.contains(&two[right]),
        "and so is the hand-placed marker itself"
    );

    // One undo takes back the drag AND the recalculation.
    p.undo();
    let back = p.warp_markers(id);
    assert_eq!(
        back.iter().filter(|m| m.automatic).count(),
        generated_inside,
        "one undo brings them all back"
    );
    for m in back.iter().filter(|m| !m.automatic) {
        assert_eq!(m.dst, 24000, "and puts the manual one back where it was");
    }
}

/// C++ "a hand-placed marker holds its beat when a tempo point moves"
/// (`Tests_FollowTempoTakes.cpp:628`).
#[test]
fn a_hand_placed_marker_holds_its_beat_when_a_tempo_point_moves() {
    let (mut p, t) = fx();
    p.add_tempo_point(4.0, 120.0, false);
    p.add_tempo_point(8.0, 120.0, false);
    let id = clip(&mut p, t, "c.wav", 0, 480000);
    p.set_clip_follow_tempo(id, true).expect("follow on");

    let at_beat6 = 3 * SR; // beat 6 at 120 BPM
    let mine = p.add_warp_marker_at_output(id, at_beat6);
    assert!(mine >= 0, "a hand-placed marker between two tempo points");
    let placed = p.warp_markers(id)[mine as usize];
    assert!(!placed.automatic, "hand-placed, not generated");

    p.set_tempo_point_bpm(0, 60.0);

    let after = p.warp_markers(id);
    let now = after.iter().find(|m| !m.automatic).expect("still there");
    assert_eq!(now.src, placed.src, "pinned to the same audio");
    let expected = 5 * SR; // beats 0-4 at 60 BPM = 4 s, beats 4-6 at 120 = 1 s
    println!("beat 6 lands at {} (expected {expected})", now.dst);
    assert!(
        (now.dst - expected).abs() < 2000,
        "it lands where beat 6 now is ({} vs {expected})",
        now.dst
    );

    let prev = after
        .iter()
        .filter(|m| m.src < now.src)
        .max_by_key(|m| m.src);
    let next = after
        .iter()
        .filter(|m| m.src > now.src)
        .min_by_key(|m| m.src);
    assert!(
        matches!((prev, next), (Some(a), Some(b)) if a.dst < now.dst && now.dst < b.dst),
        "still in order between its neighbours"
    );
}

/// C++ "hand-placed markers survive, generated ones do not" (`Tests_FollowTempoTakes.cpp:687`).
#[test]
fn hand_placed_markers_survive_and_generated_ones_do_not() {
    let (mut p, t) = fx();
    let id = clip(&mut p, t, "c.wav", 0, 192000);
    let mine = p.add_warp_marker_at_output(id, 30000);
    assert!(mine >= 0, "a hand-placed marker");
    assert!(
        !p.warp_markers(id)[0].automatic,
        "is not marked as generated"
    );

    p.set_clip_follow_tempo(id, true).expect("follow on");
    p.set_tempo_points(vec![tp(0.0, 120.0, false), tp(4.0, 60.0, false)]);

    let markers = p.warp_markers(id);
    let autos = markers.iter().filter(|m| m.automatic).count();
    let hand = markers.len() - autos;
    assert!(
        hand == 1 && autos >= 1,
        "the tempo adds its own beside it ({hand} hand-placed, {autos} generated)"
    );

    // A generated marker does not move: it belongs to a tempo point.
    let auto_idx = markers
        .iter()
        .position(|m| m.automatic)
        .expect("a generated marker");
    let was_at = markers[auto_idx].dst;
    assert!(
        p.move_warp_marker(id, auto_idx as i32, was_at + 8000) < 0,
        "dragging it is refused"
    );
    assert_eq!(
        p.warp_markers(id)[auto_idx].dst,
        was_at,
        "and it did not move"
    );
    assert!(
        p.warp_markers(id)[auto_idx].automatic,
        "nor stop being the tempo's"
    );

    let manual_idx = markers.iter().position(|m| !m.automatic).unwrap();
    assert!(
        p.move_warp_marker(id, manual_idx as i32, markers[manual_idx].dst + 4000) >= 0,
        "while the hand-placed one still drags"
    );

    p.set_clip_follow_tempo(id, false).expect("follow off");
    let markers = p.warp_markers(id);
    assert_eq!(
        markers.iter().filter(|m| m.automatic).count(),
        0,
        "switching follow off drops every generated marker"
    );
    assert_eq!(markers.len(), 1, "and keeps the hand-placed one");
}
