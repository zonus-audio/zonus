//! The piano roll's editing (C++ `PianoRollPanelMouse.cpp`, `PianoRollPanel`'s verbs): a note
//! drawn and shaped by its drag, moved, resized, two butted notes' boundary moved, a velocity
//! dragged on its line, the marquee, the selection toggled, the last note copied, a right-click's
//! delete and menu, the verbs and the lane. Each gesture is one write, on the release.

use zonus_app_core::midi_lane::{LaneKind, Spec};
use zonus_app_core::piano_roll::PianoRoll;
use zonus_app_core::piano_roll_edit::{RollMods, RollOutcome, commit_lists, commit_notes};
use zonus_app_core::piano_roll_scene::{LaneMark, RollCursor, cursor_at, lane_y_for, scene};
use zonus_box::Uuid;
use zonus_model::midi_clip::{MidiClip, Note};
use zonus_model::project::Project;
use zonus_model::tempo_map::PPQN;

const PQ: i64 = PPQN as i64;

fn note(start: i64, len: i64, pitch: i32) -> Note {
    Note {
        start_tick: start,
        length_ticks: len,
        note_number: pitch,
        velocity: 100,
        channel: 1,
    }
}

/// A clip of four bars holding C4 at 0 (a quarter) and E4 at 1 PQ (a quarter), butted against
/// nothing; the roll laid out with a 960 px grid over four quarters (240 px a quarter) and rows
/// 48..72, 16 px each.
fn fx() -> (Project, Uuid, PianoRoll) {
    let mut p = Project::new();
    let t = p.add_track("Keys", Uuid::nil());
    let mut c = MidiClip::default();
    c.window_length_ticks = 16 * PQ;
    c.add_note(note(0, PQ, 60));
    c.add_note(note(PQ, PQ, 64));
    let clip = p.add_midi_clip_box(t, &c);
    let mut r = PianoRoll::default();
    r.layout(59 + 960, 24 + 400 + 74 + 10);
    r.follow(&p, &[clip]);
    r.view.first_tick = 0;
    r.view.tick_span = 4 * PQ;
    r.view.lowest_note = 48;
    r.view.highest_note = 72;
    r.view.clamp_rows();
    assert_eq!(r.view.note_height_px(), 16.0);
    (p, clip, r)
}

/// The panel pixel of `tick` in `note`'s row, `dy` below its top.
fn at(r: &PianoRoll, tick: i64, note: i32, dy: f64) -> (f64, f64) {
    let g = r.areas.grid;
    (
        f64::from(g.x) + r.view.tick_to_x(tick),
        f64::from(g.y) + r.view.note_to_y(note) + dy,
    )
}

fn written(o: RollOutcome) -> Vec<Note> {
    match o {
        RollOutcome::Write(n) => n,
        other => panic!("expected a write, got {other:?}"),
    }
}

#[test]
fn a_press_on_empty_grid_draws_a_note_the_drag_shapes_and_the_release_writes() {
    let (mut p, clip, mut r) = fx();
    r.new_velocity = 90;
    let (x, y) = at(&r, 2 * PQ, 67, 8.0);
    let o = r.press(x, y, false, RollMods::default());
    assert_eq!(
        o,
        RollOutcome::Audition(67, 90, 1),
        "heard as it is written"
    );
    let (x2, y2) = at(&r, 3 * PQ, 69, 8.0);
    r.drag(x2, y2, false);
    assert_eq!(r.shown_notes().len(), 3, "the preview holds the new note");
    let notes = written(r.release());
    let n = notes.iter().find(|n| n.start_tick == 2 * PQ).unwrap();
    assert_eq!(
        (n.length_ticks, n.note_number, n.velocity),
        (PQ, 69, 90),
        "shaped by the drag"
    );
    assert!(commit_notes(&mut p, clip, &notes));
    assert_eq!(p.midi_clip(clip).unwrap().notes().len(), 3);
    p.undo();
    assert_eq!(p.midi_clip(clip).unwrap().notes().len(), 2, "one undo step");
}

#[test]
fn a_note_moves_resizes_and_a_still_click_writes_nothing() {
    let (_, _, mut r) = fx();
    // A click on C4 that does not move: selected, nothing written.
    let (x, y) = at(&r, PQ / 2, 60, 12.0);
    r.press(x, y, false, RollMods::default());
    assert_eq!(r.selection, [0]);
    assert_eq!(r.release(), RollOutcome::Nothing);
    // Dragged a quarter right and up a tone: one move.
    r.press(x, y, false, RollMods::default());
    let (x2, y2) = at(&r, 3 * PQ / 2, 62, 12.0);
    r.drag(x2, y2, false);
    let notes = written(r.release());
    assert!(
        notes
            .iter()
            .any(|n| n.start_tick == PQ && n.note_number == 62),
        "{notes:?}"
    );
    // E4's right edge pulled out to two quarters.
    let (_, _, mut r) = fx();
    let (x, y) = at(&r, 2 * PQ - 2, 64, 12.0);
    r.press(x, y, false, RollMods::default());
    let (x2, _) = at(&r, 3 * PQ, 64, 12.0);
    r.drag(x2, y, false);
    let notes = written(r.release());
    let e4 = notes.iter().find(|n| n.note_number == 64).unwrap();
    assert_eq!(e4.length_ticks, 2 * PQ, "resized from its end");
}

#[test]
fn the_line_two_butted_notes_share_moves_as_one() {
    let (mut p, clip, _) = fx();
    let mut c = p.midi_clip(clip).unwrap();
    c.clear_notes();
    c.add_note(note(0, PQ, 60));
    c.add_note(note(PQ, PQ, 60));
    p.set_midi_clip_content(clip, &c);
    let mut r = PianoRoll::default();
    r.layout(59 + 960, 24 + 400 + 74 + 10);
    r.follow(&p, &[clip]);
    r.view.first_tick = 0;
    r.view.tick_span = 4 * PQ;
    r.view.lowest_note = 48;
    r.view.highest_note = 72;
    let (x, y) = at(&r, PQ - 2, 60, 12.0);
    r.press(x, y, false, RollMods::default());
    let (x2, _) = at(&r, PQ + PQ / 2, 60, 12.0);
    r.drag(x2, y, false);
    let notes = written(r.release());
    assert_eq!(
        notes
            .iter()
            .map(|n| (n.start_tick, n.length_ticks))
            .collect::<Vec<_>>(),
        [(0, 3 * PQ / 2), (3 * PQ / 2, PQ / 2)],
        "the boundary moved, the outer edges stayed"
    );
}

#[test]
fn a_velocity_is_dragged_with_its_role_and_on_its_line() {
    let (_, _, mut r) = fx();
    let (x, y) = at(&r, PQ / 2, 60, 12.0);
    let vel = RollMods {
        velocity: true,
        ..RollMods::default()
    };
    r.press(x, y, false, vel);
    r.drag(x, y - 20.0, true);
    let notes = written(r.release());
    assert_eq!(notes[0].velocity, 110, "relative: half a step a pixel, up");
    // On its line: a vertical move sets the velocity where the pointer is.
    let (_, _, mut r) = fx();
    let line = zonus_app_core::midi_editor::velocity_line_y(100, r.view.note_to_y(60), 16.0);
    let (x, _) = at(&r, PQ / 2, 60, 0.0);
    let y = f64::from(r.areas.grid.y) + line;
    r.press(x, y, false, RollMods::default());
    let row_top = f64::from(r.areas.grid.y) + r.view.note_to_y(60);
    r.drag(x, row_top + 15.0, false);
    let notes = written(r.release());
    assert!(
        notes[0].velocity < 20,
        "near the row's bottom: soft ({})",
        notes[0].velocity
    );
}

#[test]
fn the_marquee_selects_and_the_marquee_role_toggles_a_note() {
    let (_, _, mut r) = fx();
    let m = RollMods {
        marquee: true,
        ..RollMods::default()
    };
    let (x, y) = at(&r, 3 * PQ, 72, 1.0);
    r.press(x, y, false, m);
    let (x2, y2) = at(&r, PQ / 4, 59, 1.0);
    r.drag(x2, y2, false);
    assert!(r.marquee().is_some(), "drawn while dragged");
    assert_eq!(r.selection, [0, 1], "both notes inside");
    assert_eq!(r.release(), RollOutcome::Nothing);
    let (x, y) = at(&r, PQ / 2, 60, 12.0);
    r.press(x, y, false, m);
    assert_eq!(r.selection, [1], "C4 taken out");
}

#[test]
fn the_copy_length_role_writes_the_last_note_again_and_a_right_click_deletes_or_opens_the_menu() {
    let (_, _, mut r) = fx();
    r.last_note = note(0, 3 * PQ, 0);
    r.last_note.velocity = 33;
    let (x, y) = at(&r, 2 * PQ, 70, 8.0);
    let copy = RollMods {
        copy_length: true,
        ..RollMods::default()
    };
    r.press(x, y, false, copy);
    let notes = written(r.release());
    let n = notes.iter().find(|n| n.note_number == 70).unwrap();
    assert_eq!((n.length_ticks, n.velocity), (3 * PQ, 33));
    let (x, y) = at(&r, PQ / 2, 60, 12.0);
    assert_eq!(r.press(x, y, true, RollMods::default()), RollOutcome::Menu);
    assert_eq!(r.selection, [0], "the note under the right-click selected");
    let del = RollMods {
        delete_note: true,
        ..RollMods::default()
    };
    let notes = written(r.press(x, y, true, del));
    assert!(!notes.iter().any(|n| n.note_number == 60), "deleted");
}

#[test]
fn the_verbs_and_the_grid_menu_act_on_the_selection_or_every_note() {
    let (_, _, mut r) = fx();
    let rows = r.grid_menu();
    assert!(
        matches!(&rows[0], zonus_app_core::menu_rows::MenuRow::Header(h) if h == "All 2 notes")
    );
    // Transpose an octave up: every note, nothing selected.
    let id = 0xF510_0000 + 20;
    let notes = written(r.grid_choice(id, 1));
    assert_eq!(
        notes.iter().map(|n| n.note_number).collect::<Vec<_>>(),
        [72, 76]
    );
    r.selection = vec![1];
    let notes = written(r.nudge(1, 0));
    assert_eq!(notes[1].start_tick, PQ + PQ / 4, "a sixteenth right");
    r.copy();
    r.edit_cursor = 8 * PQ;
    let notes = written(r.paste());
    assert_eq!(notes.len(), 3);
    assert!(notes.iter().any(|n| n.start_tick == 8 * PQ));
    r.edit_cursor = PQ / 2;
    r.selection.clear();
    assert!(r.can_split(), "the cursor passes through the first note");
    assert_eq!(written(r.split_at_cursor()).len(), 4);
}

#[test]
fn velocity_handles_prioritize_the_note_selected_in_the_roll() {
    let (mut p, clip, mut r) = fx();
    let mut c = p.midi_clip(clip).unwrap();
    c.add_note(note(PQ, PQ / 2, 67));
    c.add_note(Note {
        velocity: 94,
        ..note(PQ, PQ / 4, 71)
    });
    p.set_midi_clip_content(clip, &c);
    r.refresh(&p);

    let mods = RollMods::default();
    let s = scene(&r);
    let x = s.lane.x + r.view.tick_to_x(PQ) as f32;
    let y = lane_y_for(s.lane, 100, 127);
    assert_eq!(
        s.velocity_at(x, y).unwrap().note,
        2,
        "the top unselected handle"
    );

    let (gx, gy) = at(&r, PQ + PQ / 4, 64, 10.0);
    r.press(gx, gy, false, mods);
    assert_eq!(r.release(), RollOutcome::Nothing);
    assert_eq!(r.selection, vec![1]);

    let s = scene(&r);
    let nearby = lane_y_for(s.lane, 94, 127);
    assert_eq!(s.velocity_at(x, y).unwrap().note, 1, "the exact overlap");
    assert_eq!(
        s.velocity_at(x, nearby).unwrap().note,
        1,
        "the near overlap"
    );
    assert!(matches!(s.lane_marks.last(), Some(LaneMark::Velocity(m)) if m.note == 1 && m.picked));
    assert_eq!(cursor_at(&s, x, nearby), RollCursor::VelocityLine);

    let (x, y) = (f64::from(x), f64::from(nearby));
    r.press(x, y, false, mods);
    assert_eq!(r.release(), RollOutcome::Nothing, "a click only selects");
    r.press(x, y, false, mods);
    let drag_y = y + f64::from(lane_y_for(s.lane, 80, 127) - lane_y_for(s.lane, 100, 127));
    assert_eq!(
        r.drag(x + 240.0, drag_y, false),
        RollOutcome::Audition(64, 80, 1)
    );
    assert_eq!(r.shown_notes()[1].velocity, 80);
    let notes = written(r.release());
    assert_eq!(
        (notes[1].velocity, notes[2].velocity, notes[3].velocity),
        (80, 100, 94)
    );
    assert_eq!(r.release(), RollOutcome::Nothing);
    assert!(commit_notes(&mut p, clip, &notes));
}

#[test]
fn dragging_a_velocity_selection_preserves_the_notes_relative_values() {
    let (_, _, mut r) = fx();
    r.lists.notes[1].velocity = 70;
    r.select_all();
    let s = scene(&r);
    let x = f64::from(s.lane.x);
    let y = f64::from(lane_y_for(s.lane, 100, 127));
    let mid_note_x = x + r.view.tick_to_x(PQ / 2);
    r.press(mid_note_x, y, false, RollMods::default());
    r.drag(mid_note_x, y + 50.0, false);
    assert_eq!(
        r.release(),
        RollOutcome::Nothing,
        "empty space below a note's body"
    );

    r.press(x, y, false, RollMods::default());
    r.drag(x, y + 300.0, false);
    assert!(r.shown_notes().iter().all(|n| n.velocity == 1));
    r.drag(x, y, false);
    assert_eq!(r.shown_notes(), r.notes());
    assert_eq!(r.release(), RollOutcome::Nothing);

    r.press(x, y, false, RollMods::default());
    r.drag(x, f64::from(lane_y_for(s.lane, 80, 127)), false);
    let notes = written(r.release());
    assert_eq!((notes[0].velocity, notes[1].velocity), (80, 50));
}

#[test]
fn the_lane_draws_and_erases_a_controller() {
    let (mut p, clip, mut r) = fx();
    let l = r.areas.lane;
    let mid = f64::from(l.y) + f64::from(l.h) / 2.0;
    // CC 7 drawn, then erased with the erase role.
    r.lane = Spec::new(LaneKind::Controller, 7);
    let x = f64::from(l.x) + r.view.tick_to_x(2 * PQ);
    r.press(x, mid, false, RollMods::default());
    let lists = match r.release() {
        RollOutcome::WriteLists(l) => l,
        other => panic!("{other:?}"),
    };
    assert_eq!(lists.events.len(), 1, "a CC 7 point");
    assert!(commit_lists(&mut p, clip, &lists));
    let erase = RollMods {
        erase: true,
        ..RollMods::default()
    };
    r.press(x, mid, false, erase);
    let lists = match r.release() {
        RollOutcome::WriteLists(l) => l,
        other => panic!("{other:?}"),
    };
    assert!(lists.events.is_empty(), "erased");
}

/// C++ `mouseMove`'s cursors: the strip, a note's body, its ends, its velocity line.
#[test]
fn the_pointer_says_what_a_press_would_grab() {
    let (_, _, r) = fx();
    let s = scene(&r);
    let k = s.keys_area;
    assert_eq!(cursor_at(&s, k.x + 5.0, k.y + 5.0), RollCursor::Key);
    let (x, y) = at(&r, PQ / 2, 60, 12.0);
    assert_eq!(cursor_at(&s, x as f32, y as f32), RollCursor::Note);
    let (x, _) = at(&r, PQ, 60, 12.0);
    assert_eq!(cursor_at(&s, x as f32 - 2.0, y as f32), RollCursor::Edge);
    let line = s.notes[0].velocity_line.unwrap().0;
    let (x, _) = at(&r, PQ / 2, 60, 0.0);
    assert_eq!(cursor_at(&s, x as f32, line), RollCursor::VelocityLine);
    let (x, y) = at(&r, 3 * PQ, 50, 8.0);
    assert_eq!(cursor_at(&s, x as f32, y as f32), RollCursor::Default);
}

/// What the Edit menu reads while the roll has the focus, and its Quantize (C++ `setActive` with
/// `midiEditorHasFocus`, `quantiseNotes (1.0)`): every note when none is selected.
#[test]
fn the_edit_verbs_facts_and_quantize_follow_the_notes() {
    let (mut p, clip, mut r) = fx();
    let f = r.command_facts();
    assert!(
        f.has_notes && !f.has_selected_notes && !f.has_clipboard,
        "{f:?}"
    );
    assert!(!f.can_split_at_cursor, "the cursor at 0 cuts nothing");
    r.edit_cursor = PQ / 2;
    assert!(r.command_facts().can_split_at_cursor, "C4 runs through it");
    r.select_all();
    r.copy();
    let f = r.command_facts();
    assert!(f.has_selected_notes && f.has_clipboard, "{f:?}");
    // Off the grid by 7 ticks; Quantize puts it back.
    let mut c = p.midi_clip(clip).unwrap();
    c.clear_notes();
    c.add_note(note(7, PQ, 60));
    p.set_midi_clip_content(clip, &c);
    r.refresh(&p);
    r.selection.clear();
    let n = written(r.quantise());
    assert_eq!(n[0].start_tick, 0, "{n:?}");
}
