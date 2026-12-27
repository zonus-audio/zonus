//! The piano roll's arithmetic without a window (the C++ `Tests_MidiEditor`): what a view would
//! draw and what an edit would do, answered as numbers.

use zonus_app_core::midi_editor::*;
use zonus_model::midi_clip::Note;
use zonus_model::tempo_map::PPQN;

const Q: i64 = PPQN as i64;

fn n(start: i64, len: i64, pitch: i32) -> Note {
    Note {
        start_tick: start,
        length_ticks: len,
        note_number: pitch,
        velocity: 100,
        channel: 1,
    }
}

fn nv(start: i64, len: i64, pitch: i32, velocity: i32, channel: i32) -> Note {
    Note {
        velocity,
        channel,
        ..n(start, len, pitch)
    }
}

fn default_view() -> PianoRollView {
    PianoRollView {
        first_tick: 0,
        tick_span: 4 * Q,
        lowest_note: 36,
        highest_note: 84,
        width_px: 960,
        height_px: 490, // 49 rows, 10 px each
    }
}

fn pitches_of(e: &Edit) -> Vec<i32> {
    let mut out: Vec<i32> = e
        .selection
        .iter()
        .map(|&i| e.notes[i].note_number)
        .collect();
    out.sort_unstable();
    out
}

#[test]
fn the_view_maps_pitch_up_and_ticks_across() {
    let v = default_view();
    assert!(
        v.note_to_y(v.highest_note) < v.note_to_y(v.lowest_note),
        "a high note draws above a low one"
    );
    assert!(
        v.note_to_y(v.highest_note).abs() < 0.001,
        "the top row starts at y = 0"
    );
    assert_eq!(v.y_to_note(v.note_to_y(60) + 1.0), 60);
    assert_eq!(
        (v.y_to_note(-50.0), v.y_to_note(99999.0)),
        (v.highest_note, v.lowest_note)
    );

    for t in [0, Q, 2 * Q + 137] {
        assert_eq!(
            v.x_to_tick(v.tick_to_x(t)),
            t,
            "tick {t} survives the trip to a pixel and back"
        );
    }
    assert!(v.tick_to_x(0).abs() < 0.001);
    assert!((v.tick_to_x(v.first_tick + v.tick_span) - f64::from(v.width_px)).abs() < 0.001);

    // Visibility is overlap, not the start: a long note from before the view still crosses it.
    let mut v = default_view();
    v.first_tick = 2 * Q;
    assert!(v.is_visible(&n(0, 4 * Q, 60)));
    assert!(!v.is_visible(&n(0, Q / 2, 60)));
    assert!(!v.is_visible(&n(0, 4 * Q, 12)));
}

#[test]
fn one_notes_space_is_bounded_on_both_axes() {
    let mut v = PianoRollView {
        width_px: 800,
        height_px: 400,
        ..Default::default()
    };
    let slot = |v: &PianoRollView, d: i64| d as f64 * v.px_per_tick();

    v.tick_span = 1;
    v.clamp_span(Q / 4);
    assert!(
        slot(&v, Q / 4) <= PianoRollView::MAX_SLOT_PX + 0.5,
        "{} px",
        slot(&v, Q / 4)
    );
    v.tick_span = 10000 * Q;
    v.clamp_span(Q / 4);
    assert!(
        slot(&v, Q / 4) >= PianoRollView::MIN_SLOT_PX - 0.5,
        "{} px",
        slot(&v, Q / 4)
    );

    v.tick_span = 1;
    v.clamp_span(Q / 4);
    let sixteenth = v.tick_span;
    v.tick_span = 1;
    v.clamp_span(Q / 8);
    assert!(
        v.tick_span < sixteenth,
        "a finer grid earns a closer zoom ({} vs {sixteenth})",
        v.tick_span
    );

    (v.lowest_note, v.highest_note) = (0, 127);
    v.clamp_rows();
    assert!(
        v.note_height_px() >= PianoRollView::MIN_ROW_PX - 0.01,
        "{} px",
        v.note_height_px()
    );
    (v.lowest_note, v.highest_note) = (60, 60);
    v.clamp_rows();
    assert!(
        v.note_height_px() <= PianoRollView::MAX_ROW_PX + 0.01,
        "{} px",
        v.note_height_px()
    );

    (v.lowest_note, v.highest_note) = (36, 84);
    v.clamp_rows();
    let before = v.note_height_px();
    v.zoom_rows(0.5);
    assert!(
        v.note_height_px() > before,
        "{before} -> {}",
        v.note_height_px()
    );
    v.zoom_rows(4.0);
    assert!(v.note_height_px() < before, "{} px", v.note_height_px());

    // A zoom is not a scroll.
    (v.lowest_note, v.highest_note) = (48, 72);
    v.clamp_rows();
    let anchored = v.lowest_note;
    v.zoom_rows(0.6);
    assert_eq!(v.lowest_note, anchored);

    (v.lowest_note, v.highest_note) = (120, 127);
    v.zoom_rows(10.0);
    assert!(
        v.lowest_note >= 0 && v.highest_note <= 127,
        "{}..{}",
        v.lowest_note,
        v.highest_note
    );
}

#[test]
fn snap_goes_to_the_nearest_line_and_swing_moves_only_the_off_beat() {
    let eighth = Q / 2;
    assert_eq!(snap(eighth - 1, eighth), eighth);
    assert_eq!(snap(1, eighth), 0);
    assert_eq!(snap(12345, 0), 12345);

    let triplet = 2.0 / 3.0;
    assert_eq!(snap_swung(10, eighth, STRAIGHT), snap(10, eighth));
    assert_eq!(snap_swung(0, eighth, triplet), 0);
    assert_eq!(snap_swung(620, eighth, triplet), 640);
    assert_eq!(snap_swung(960, eighth, triplet), 960);
    assert_eq!(
        snap_swung(950, eighth, triplet),
        960,
        "a hair early belongs to the next down-beat"
    );

    // The painter and the snap are the same grid.
    let lines = grid_lines(0, 4 * Q, eighth, triplet);
    assert!(lines.iter().all(|&t| snap_swung(t, eighth, triplet) == t));
    assert_eq!(lines.len(), 9);
    let straight = grid_lines(0, 4 * Q, eighth, STRAIGHT);
    assert_eq!(straight.len(), 9, "swing moves lines, it does not add them");
    assert_eq!((straight[1], lines[1]), (eighth, 640));
}

#[test]
fn snap_targets_are_two_switches() {
    let notes = vec![n(1000, 500, 60), n(8 * Q, 500, 62)];
    let grid = SnapOptions {
        to_grid: true,
        to_notes: false,
        division_ticks: Q,
        ..Default::default()
    };
    let edges = SnapOptions {
        to_grid: false,
        to_notes: true,
        tolerance_ticks: 100,
        ..Default::default()
    };
    let both = SnapOptions {
        to_grid: true,
        to_notes: true,
        division_ticks: Q,
        tolerance_ticks: 100,
        ..Default::default()
    };
    let free = SnapOptions {
        to_grid: false,
        to_notes: false,
        ..Default::default()
    };
    assert_eq!(snap_tick(1040, &notes, &grid, &[]), Q);
    assert_eq!(snap_tick(1040, &notes, &edges, &[]), 1000);
    assert_eq!(
        snap_tick(1040, &notes, &both, &[]),
        1000,
        "the nearer target wins"
    );
    assert_eq!(snap_tick(1040, &notes, &free, &[]), 1040);
    assert_eq!(
        snap_tick(4000, &notes, &edges, &[]),
        4000,
        "an edge out of reach does not pull"
    );
    assert_eq!(
        snap_tick(1010, &notes, &edges, &[0]),
        1010,
        "a note does not snap to itself"
    );
}

#[test]
fn quantise_has_a_strength_and_no_floor_at_the_origin() {
    let played = vec![n(Q + 100, Q / 2, 60), n(2 * Q - 60, Q / 2, 62)];
    let full = quantise(played.clone(), Q, 1.0, STRAIGHT);
    assert_eq!((full[0].start_tick, full[1].start_tick), (Q, 2 * Q));
    let half = quantise(played.clone(), Q, 0.5, STRAIGHT);
    assert_eq!(
        (half[0].start_tick, half[1].start_tick),
        (Q + 50, 2 * Q - 30)
    );
    let none = quantise(played.clone(), Q, 0.0, STRAIGHT);
    assert_eq!(none, played);

    assert_eq!(
        quantise(vec![n(10, Q / 2, 60)], Q, 1.0, STRAIGHT)[0].start_tick,
        0
    );
    assert_eq!(
        quantise(vec![n(-10, Q / 2, 60)], Q, 1.0, STRAIGHT)[0].start_tick,
        0
    );
    assert_eq!(
        quantise(vec![n(-3 * Q - 10, Q / 2, 60)], Q, 1.0, STRAIGHT)[0].start_tick,
        -3 * Q
    );

    // Ends: the start kept, the length on the grid, never zero.
    let out = quantise_ends(vec![n(0, 500, 60), n(0, 20, 62)], Q / 2, 1.0, STRAIGHT);
    assert_eq!((out[0].start_tick, out[0].length_ticks), (0, 480));
    assert!(out[1].length_ticks >= 1, "{}", out[1].length_ticks);
}

#[test]
fn transpose_clamps_and_legato_closes_only_gaps() {
    let notes = vec![n(0, Q, 120), n(0, Q, 5)];
    assert_eq!(transpose(notes.clone(), 24)[0].note_number, 127);
    assert_eq!(transpose(notes.clone(), -24)[1].note_number, 0);
    let normal = transpose(notes, 2);
    assert_eq!((normal[0].note_number, normal[1].note_number), (122, 7));

    let out = legato(vec![n(0, Q / 4, 60), n(Q, Q / 4, 62), n(2 * Q, Q / 4, 64)]);
    assert_eq!(
        (out[0].end_tick(), out[1].end_tick(), out[2].length_ticks),
        (Q, 2 * Q, Q / 4)
    );
    let out = legato(vec![n(0, 2 * Q, 60), n(Q, Q, 62)]);
    assert_eq!(out[0].length_ticks, 2 * Q, "an overlap is not shortened");
}

#[test]
fn hit_test_picks_the_note_on_top() {
    let v = default_view();
    let stack = vec![n(0, Q, 60), n(0, Q, 60)];
    assert_eq!(
        hit_test(&stack, &v, v.tick_to_x(Q / 2), v.note_to_y(60) + 2.0),
        Some(1)
    );
    assert_eq!(
        hit_test(&stack, &v, v.tick_to_x(3 * Q), v.note_to_y(60) + 2.0),
        None
    );
    assert_eq!(
        hit_test(&stack, &v, v.tick_to_x(Q / 2), v.note_to_y(72) + 2.0),
        None
    );
}

#[test]
fn the_selection_follows_the_notes_through_the_sort() {
    let notes = vec![n(0, Q, 60), n(Q, Q, 62), n(2 * Q, Q, 64)];
    let moved = move_selected(notes.clone(), &[2], -3 * Q, 0);
    assert_eq!(pitches_of(&moved), vec![64]);
    assert_eq!(moved.notes[0].note_number, 64);

    let both = move_selected(notes.clone(), &[0, 1], Q / 2, 12);
    assert_eq!(pitches_of(&both), vec![72, 74]);

    let pushed = move_selected(vec![n(0, Q, 120), n(0, Q, 127)], &[0, 1], 0, 20);
    assert_eq!(
        pitches_of(&pushed),
        vec![120, 127],
        "the interval is preserved"
    );

    let two = vec![n(2 * Q + 10, Q / 4, 60), n(10, Q / 4, 64)];
    let q = quantise_selected(two, &[0], Q, 1.0, STRAIGHT);
    assert_eq!(pitches_of(&q), vec![60]);
}

#[test]
fn bulk_length_and_velocity_are_relative_for_a_drag_and_absolute_for_a_verb() {
    let notes = vec![n(0, Q, 60), n(Q, Q / 2, 62)];
    let longer = resize_selected(notes.clone(), &[0, 1], Q / 4, Q / 8);
    assert_eq!(
        (longer.notes[0].length_ticks, longer.notes[1].length_ticks),
        (Q + Q / 4, Q / 2 + Q / 4)
    );
    let squashed = resize_selected(notes.clone(), &[0, 1], -10 * Q, Q / 8);
    assert_eq!(
        (
            squashed.notes[0].length_ticks,
            squashed.notes[1].length_ticks
        ),
        (Q / 8, Q / 8)
    );
    let exact = set_length_of_selected(notes.clone(), &[0, 1], Q / 3);
    assert_eq!(
        (exact.notes[0].length_ticks, exact.notes[1].length_ticks),
        (Q / 3, Q / 3)
    );

    let quiet_loud = vec![nv(0, Q, 60, 20, 1), nv(Q, Q, 62, 120, 1)];
    let nudged = nudge_velocity_of_selected(quiet_loud.clone(), &[0, 1], 10);
    assert_eq!(
        (nudged.notes[0].velocity, nudged.notes[1].velocity),
        (30, 127)
    );
    let set = set_velocity_of_selected(quiet_loud, &[0, 1], 0);
    assert_eq!(
        (set.notes[0].velocity, set.notes[1].velocity),
        (1, 1),
        "0 would be a note-off"
    );

    let one = vec![n(Q, 2 * Q, 60)];
    let pulled = resize_selected_from_start(one.clone(), &[0], -Q / 2, Q / 8);
    assert_eq!(
        (pulled.notes[0].start_tick, pulled.notes[0].end_tick()),
        (Q / 2, 3 * Q)
    );
    let squeezed = resize_selected_from_start(one, &[0], 10 * Q, Q / 8);
    assert_eq!(
        (squeezed.notes[0].length_ticks, squeezed.notes[0].end_tick()),
        (Q / 8, 3 * Q)
    );
}

#[test]
fn copy_rebases_paste_and_duplicate_select_the_copy_delete_selects_nothing() {
    let notes = vec![n(4 * Q, Q, 60), nv(5 * Q, Q, 64, 110, 2), n(9 * Q, Q, 67)];
    let clip = copy_selected(&notes, &[0, 1]);
    assert_eq!((clip[0].start_tick, clip[1].start_tick), (0, Q));
    assert_eq!((clip[1].velocity, clip[1].channel), (110, 2));

    let pasted = paste(notes.clone(), &clip, 20 * Q);
    assert_eq!((pasted.notes.len(), pasted.selection.len()), (5, 2));
    assert!(
        pasted
            .selection
            .iter()
            .all(|&i| pasted.notes[i].start_tick >= 20 * Q)
    );

    let dup = duplicate_selected(vec![n(0, Q, 60), n(Q, Q, 62)], &[0, 1]);
    assert_eq!((dup.notes.len(), dup.selection.len()), (4, 2));
    let first_copy = dup.selection.iter().map(|&i| dup.notes[i].start_tick).min();
    assert_eq!(first_copy, Some(2 * Q), "after itself, by its own span");

    let after = delete_selected(vec![n(0, Q, 60), n(Q, Q, 62), n(2 * Q, Q, 64)], &[0, 2]);
    assert_eq!(after.notes, vec![n(Q, Q, 62)]);
    assert!(after.selection.is_empty());
}

#[test]
fn the_marquee_needs_both_axes() {
    let v = PianoRollView {
        width_px: 800,
        height_px: 400,
        first_tick: 0,
        tick_span: 4 * Q,
        lowest_note: 48,
        highest_note: 72,
    };
    let notes = vec![n(0, Q, 60), n(2 * Q, Q, 60), n(0, Q, 50)];
    let (x0, x1) = (v.tick_to_x(0), v.tick_to_x(Q));
    let (y0, y1) = (v.note_to_y(62), v.note_to_y(58));
    let picked = notes_in_rect(&notes, &v, x0, y0, x1, y1);
    assert_eq!(picked, vec![0]);
    assert_eq!(notes_in_rect(&notes, &v, x1, y1, x0, y0), picked);
}

#[test]
fn split_cuts_through_never_at_the_ends() {
    let notes = vec![nv(0, 4 * Q, 60, 111, 3), n(2 * Q, Q, 62)];
    let cut = split_at(notes.clone(), &[], 2 * Q);
    assert_eq!(cut.notes.len(), 3);
    let halves: Vec<&Note> = cut.notes.iter().filter(|n| n.note_number == 60).collect();
    assert_eq!(halves.len(), 2);
    assert_eq!(halves.iter().map(|n| n.length_ticks).sum::<i64>(), 4 * Q);
    assert!(halves.iter().all(|n| n.velocity == 111 && n.channel == 3));
    assert_eq!(cut.selection.len(), 2, "the halves come back selected");

    let at_edge = split_at(notes, &[], 0);
    assert_eq!(at_edge.notes.len(), 2);
    assert!(at_edge.notes.iter().all(|n| n.length_ticks > 0));

    let scoped = split_at(vec![n(0, 4 * Q, 60), n(0, 4 * Q, 64)], &[0], 2 * Q);
    assert_eq!(scoped.notes.len(), 3);
}

#[test]
fn a_shared_boundary_moves_as_one_edit() {
    let notes = vec![n(0, 2 * Q, 60), n(2 * Q, 2 * Q, 60), n(2 * Q, 2 * Q, 64)];
    assert_eq!(butted_after(&notes, 0), Some(1));
    assert_eq!(butted_before(&notes, 1), Some(0));
    assert_eq!(
        butted_before(&notes, 2),
        None,
        "a third away is not a boundary"
    );

    let pair_of = |v: &[Note], pitch: i32| -> Vec<Note> {
        let mut out: Vec<Note> = v
            .iter()
            .filter(|n| n.note_number == pitch)
            .copied()
            .collect();
        out.sort_by_key(|n| n.start_tick);
        out
    };
    let rolled = move_boundary(notes.clone(), &[], Some(0), Some(1), 3 * Q, Q / 8);
    assert_eq!(rolled.notes.len(), 3);
    let pair = pair_of(&rolled.notes, 60);
    assert_eq!(
        (pair[0].end_tick(), pair[1].start_tick, pair[1].end_tick()),
        (3 * Q, 3 * Q, 4 * Q)
    );
    let third = pair_of(&rolled.notes, 64);
    assert_eq!((third[0].start_tick, third[0].end_tick()), (2 * Q, 4 * Q));

    let right = move_boundary(notes.clone(), &[], Some(0), Some(1), 99 * Q, Q / 8);
    assert!(right.notes.iter().all(|n| n.length_ticks >= Q / 8));
    let left = move_boundary(notes.clone(), &[], Some(0), Some(1), -99 * Q, Q / 8);
    assert!(left.notes.iter().all(|n| n.length_ticks >= Q / 8));

    // The selection comes back like every other edit's (C++ lost it on clang until 12ac0be4).
    let kept = move_boundary(notes.clone(), &[2], Some(0), Some(1), 3 * Q, Q / 8);
    assert_eq!(pitches_of(&kept), vec![64]);

    let lone = move_boundary(notes, &[], Some(2), None, 3 * Q, Q / 8);
    let only = pair_of(&lone.notes, 64);
    assert_eq!((only[0].start_tick, only[0].end_tick()), (2 * Q, 3 * Q));
}

#[test]
fn quantise_and_legato_scope_to_the_selection_or_everything() {
    let played = vec![
        n(40, Q / 4, 60),
        n(Q - 30, Q / 4, 62),
        n(2 * Q + 50, Q / 4, 64),
    ];
    let some = quantise_selected(played.clone(), &[0], Q, 1.0, STRAIGHT);
    let starts = |e: &Edit| e.notes.iter().map(|n| n.start_tick).collect::<Vec<_>>();
    assert_eq!(starts(&some), vec![0, Q - 30, 2 * Q + 50]);
    assert_eq!(
        starts(&quantise_selected(played.clone(), &[], Q, 1.0, STRAIGHT)),
        vec![0, Q, 2 * Q]
    );
    assert_eq!(
        quantise_selected(played, &[], Q, 0.5, STRAIGHT).notes[0].start_tick,
        20
    );

    let notes = vec![n(0, Q / 4, 60), n(Q, Q / 4, 62), n(2 * Q, Q / 4, 64)];
    let lens = |e: &Edit| e.notes.iter().map(|n| n.length_ticks).collect::<Vec<_>>();
    assert_eq!(
        lens(&legato_selected(notes.clone(), &[])),
        vec![Q, Q, Q / 4]
    );
    assert_eq!(
        lens(&legato_selected(notes.clone(), &[0])),
        vec![Q, Q / 4, Q / 4]
    );
    let skip = legato_selected(notes.clone(), &[0, 2]);
    assert!(skip.notes[0].end_tick() <= skip.notes[1].start_tick);

    let ends = quantise_ends_selected(
        vec![n(13, 240, 60), n(493, 240, 62)],
        &[],
        Q / 2,
        1.0,
        STRAIGHT,
    );
    assert!(ends.notes.iter().all(|n| n.length_ticks != 240));
}

#[test]
fn the_velocity_line() {
    let (top, h) = (100.0, 20.0);
    assert!((velocity_line_y(127, top, h) - top).abs() < 0.01);
    assert!((velocity_line_y(1, top, h) - (top + h)).abs() < 0.01);
    assert!((velocity_line_y(64, top, h) - (top + h * 0.5)).abs() < 0.2);
    for v in [1, 40, 100, 127] {
        assert_eq!(velocity_for_y(velocity_line_y(v, top, h), top, h), v);
    }
    assert_eq!(
        (
            velocity_for_y(top - 50.0, top, h),
            velocity_for_y(top + h + 50.0, top, h)
        ),
        (127, 1)
    );
    assert!(velocity_line_is_grabbable(8.0) && !velocity_line_is_grabbable(3.0));
    let g = velocity_line_grab(8.0);
    assert!((2.0..=3.0).contains(&g), "{g}");
    assert!(velocity_line_grab(40.0) <= 4.0);
}

#[test]
fn humanise_is_seeded_triangular_and_keeps_its_rules() {
    let notes: Vec<Note> = (0..16)
        .map(|i| n(i * 240, 240, 60 + (i % 5) as i32))
        .collect();
    let a = humanize(notes.clone(), HumanizeOptions::default(), 1234);
    assert_eq!(a, humanize(notes.clone(), HumanizeOptions::default(), 1234));
    assert_ne!(a, humanize(notes, HumanizeOptions::default(), 9999));

    let notes: Vec<Note> = (0..64).map(|i| nv(i * 120, 120, 60, 1, 1)).collect();
    let opt = HumanizeOptions {
        timing_ticks: 60,
        velocity: 40,
    };
    let mut lowest = 127;
    for seed in 0..200 {
        let out = humanize(notes.clone(), opt, seed);
        for (i, o) in out.iter().enumerate() {
            assert!((1..=127).contains(&o.velocity));
            assert_eq!(o.length_ticks, 120);
            assert!(i == 0 || out[i - 1].start_tick <= o.start_tick);
            lowest = lowest.min(o.velocity);
        }
    }
    assert_eq!(lowest, 1, "the floor was reached and held");

    let notes: Vec<Note> = (0..400).map(|i| n(i * 480, 240, 60)).collect();
    let opt = HumanizeOptions {
        timing_ticks: 100,
        velocity: 0,
    };
    let out = humanize(notes, opt, 4242);
    let near = out
        .iter()
        .enumerate()
        .filter(|(i, o)| (o.start_tick - *i as i64 * 480).abs() <= 50)
        .count();
    let fraction = near as f64 / out.len() as f64;
    assert!(
        fraction > 0.6,
        "{:.1}% within half the range; uniform gives 50%",
        fraction * 100.0
    );

    let pair = vec![n(13, 240, 60), n(493, 240, 62)];
    let opt = HumanizeOptions {
        timing_ticks: 30,
        velocity: 20,
    };
    let only = humanize_selected(pair, &[0], opt, 7);
    assert_eq!(
        (only.notes[1].start_tick, only.notes[1].velocity),
        (493, 100)
    );
}
