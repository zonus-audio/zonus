//! The piano roll's state (C++ `PianoRollPanel`): it follows the arrangement's selected MIDI clip,
//! frames its notes, reads a trim again, lays its parts out, keeps a lead-in reachable, and turns
//! the wheel into pitch, time and zoom.

use zonus_app_core::geometry::Rect;
use zonus_app_core::piano_roll::{
    HEADER_H, KEY_GUTTER, LANE_H, LEAD_IN_TICKS, PianoRoll, RollWheel, SCROLL_H,
};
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

/// A track with an audio clip box's sibling: one MIDI clip of two bars holding two notes.
fn fx() -> (Project, Uuid, Uuid) {
    let mut p = Project::new();
    let t = p.add_track("Keys", Uuid::nil());
    let mut c = MidiClip::default();
    c.window_length_ticks = 8 * PQ;
    c.add_note(note(0, PQ, 60));
    c.add_note(note(2 * PQ, PQ / 2, 64));
    let clip = p.add_midi_clip_box(t, &c);
    (p, t, clip)
}

#[test]
fn it_follows_the_selected_midi_clip_and_frames_its_notes() {
    let (p, t, clip) = fx();
    let mut r = PianoRoll::default();
    r.layout(800, 400);
    assert!(
        !r.follow(&p, &[t]),
        "a track is not a MIDI clip: nothing shown"
    );
    assert!(r.clip.is_nil());
    assert!(
        r.follow(&p, &[t, clip]),
        "the first MIDI clip of the selection"
    );
    assert_eq!(r.clip, clip);
    assert_eq!(r.notes().len(), 2);
    assert_eq!(r.window, (0, 8 * PQ));
    assert_eq!(r.view.first_tick, 0, "framed from the window's start");
    assert!(!r.follow(&p, &[clip]), "the same clip: nothing to do");
    assert!(!r.follow(&p, &[]), "nothing selected keeps the clip shown");
    assert_eq!(r.clip, clip);
}

#[test]
fn a_trim_in_the_arrangement_is_read_again_and_a_clip_gone_shows_nothing() {
    let (mut p, _, clip) = fx();
    let mut r = PianoRoll::default();
    r.follow(&p, &[clip]);
    r.selection = vec![1];
    let mut c = p.midi_clip(clip).unwrap();
    c.window_offset_tick = PQ;
    c.window_length_ticks = 2 * PQ;
    p.set_midi_clip_content(clip, &c);
    r.refresh(&p);
    assert_eq!(r.window, (PQ, 3 * PQ), "the trim, read again");
    assert_eq!(r.selection, [1], "the selection kept");
    p.remove_midi_clip(clip, 0);
    r.refresh(&p);
    assert!(
        r.clip.is_nil() && r.notes().is_empty(),
        "gone: nothing shown"
    );
}

#[test]
fn its_parts_are_laid_out_as_cpp_resized_does() {
    let mut r = PianoRoll::default();
    r.layout(800, 400);
    let a = r.areas;
    assert_eq!(a.header, Rect::new(0, 0, 800, HEADER_H));
    let grid_h = 400 - HEADER_H - LANE_H - SCROLL_H;
    assert_eq!(
        a.grid,
        Rect::new(KEY_GUTTER, HEADER_H, 800 - KEY_GUTTER, grid_h)
    );
    assert_eq!(a.keys, Rect::new(0, HEADER_H, 56, grid_h));
    assert_eq!(
        a.lane,
        Rect::new(KEY_GUTTER, HEADER_H + grid_h, 800 - KEY_GUTTER, LANE_H)
    );
    assert_eq!(a.scroll.y, 400 - SCROLL_H);
    assert_eq!((r.view.width_px, r.view.height_px), (a.grid.w, a.grid.h));
}

#[test]
fn the_scroll_keeps_a_lead_in_before_the_content_and_stops_at_its_end() {
    let (p, _, clip) = fx();
    let mut r = PianoRoll::default();
    r.layout(800, 400);
    r.follow(&p, &[clip]);
    let (lo, hi) = r.scroll_extent();
    assert_eq!((lo, hi), (-LEAD_IN_TICKS, 8 * PQ + LEAD_IN_TICKS));
    r.wheel(RollWheel::Time(-100 * PQ));
    assert_eq!(r.view.first_tick, -LEAD_IN_TICKS, "the lead-in, no further");
    r.wheel(RollWheel::Time(1000 * PQ));
    assert_eq!(
        r.view.first_tick + r.view.tick_span,
        hi,
        "the end, no further"
    );
}

#[test]
fn the_wheel_moves_pitch_and_zooms_rows_and_time() {
    let (p, _, clip) = fx();
    let mut r = PianoRoll::default();
    r.layout(800, 400);
    r.follow(&p, &[clip]);
    let (lo, rows) = (r.view.lowest_note, r.view.visible_rows());
    r.wheel(RollWheel::Pitch(3));
    assert_eq!((r.view.lowest_note, r.view.visible_rows()), (lo + 3, rows));
    r.wheel(RollWheel::Pitch(-200));
    assert_eq!(r.view.lowest_note, 0, "never below note 0");
    r.wheel(RollWheel::ZoomRows { up: true });
    assert!(r.view.visible_rows() < rows, "up: fewer, taller rows");
    let span = r.view.tick_span;
    let x = 100.0;
    let anchor = r.view.x_to_tick(x);
    r.wheel(RollWheel::ZoomTime { up: true, x });
    assert!(r.view.tick_span < span, "up: zoomed in");
    let moved = (r.view.x_to_tick(x) - anchor).abs();
    assert!(
        moved <= PQ / 8,
        "about the tick under the pointer: it moved {moved}"
    );
}

/// C++ `PianoRollPanelPaint`: the strip names its Cs, the grid has a band per black key, the notes
/// sit where the view says and carry their velocity, a note outside the window is faint, one past
/// its end is cut, the velocity lane has a handle per note, and no clip shows the notice.
#[test]
fn the_scene_draws_keys_rows_notes_the_window_and_the_velocity_lane() {
    use zonus_app_core::piano_roll_scene::{LaneMark, note_name, scene};
    assert_eq!(
        (note_name(60), note_name(61), note_name(0)),
        ("C4".into(), "C#4".into(), "C-1".into())
    );
    let (mut p, _, clip) = fx();
    let mut r = PianoRoll::default();
    r.layout(800, 400);
    assert!(scene(&r).empty, "no clip: the notice alone");
    // A note past the window's end, and one before its start.
    let mut c = p.midi_clip(clip).unwrap();
    c.add_note(note(7 * PQ, 2 * PQ, 67));
    c.add_note(note(-PQ, PQ / 2, 62));
    p.set_midi_clip_content(clip, &c);
    r.follow(&p, &[clip]);
    r.view.lowest_note = 48;
    r.view.highest_note = 72;
    r.view.clamp_rows();
    // The notes are kept sorted: the one at 2 PQ is the third.
    let picked = r
        .notes()
        .iter()
        .position(|n| n.start_tick == 2 * PQ)
        .unwrap();
    r.selection = vec![picked];
    let s = scene(&r);
    assert!(!s.empty);
    let c4 = s
        .keys
        .iter()
        .find(|k| k.label.as_deref() == Some("C4"))
        .expect("C4 named");
    assert!(!c4.black);
    assert_eq!(
        s.rows.iter().filter(|r| r.black).count(),
        s.keys.iter().filter(|k| k.black).count()
    );
    assert_eq!(s.notes.len(), 4, "every note in view");
    let at = |tick: i64| {
        s.notes
            .iter()
            .find(|n| (n.rect.x - (s.grid.x + r.view.tick_to_x(tick) as f32)).abs() < 0.5)
            .unwrap()
    };
    let first = at(0);
    assert!(first.sounds && first.velocity == 100 && first.velocity_line.is_some());
    assert_eq!(first.rect.y, s.grid.y + r.view.note_to_y(60) as f32 + 1.0);
    assert!(at(2 * PQ).picked, "the selected one");
    assert!(!at(-PQ).sounds, "before the window: faint");
    let past = at(7 * PQ);
    let end = s.grid.x + r.view.tick_to_x(8 * PQ) as f32;
    assert_eq!(past.cut_x, Some(end), "cut where the window ends");
    assert_eq!(s.window.map(|w| w.1), Some(end));
    let marks: Vec<_> = s
        .lane_marks
        .iter()
        .map(|mark| match mark {
            LaneMark::Velocity(m) => m,
            other => panic!("expected velocity, got {other:?}"),
        })
        .collect();
    assert_eq!(marks.len(), 4, "one velocity handle per note");
    for m in &marks {
        let n = &r.notes()[m.note];
        assert_eq!(m.x, s.lane.x + r.view.tick_to_x(n.start_tick) as f32);
    }
    assert_eq!(
        marks.last().unwrap().note,
        picked,
        "paint the selection last"
    );
    assert_eq!(s.lane_label, "Vel");
}

/// The wheel's roles (`gestures::Wheel`) turned into the roll's moves, and the lane picker's menu.
#[test]
fn the_wheels_roles_become_the_rolls_moves_and_the_lane_menu_picks_a_controller() {
    use zonus_app_core::gestures::Wheel;
    use zonus_app_core::midi_lane::LaneKind;
    use zonus_app_core::piano_roll::{lane_choice, lane_menu};
    let (p, _, clip) = fx();
    let mut r = PianoRoll::default();
    r.layout(800, 400);
    r.follow(&p, &[clip]);
    assert_eq!(
        r.wheel_of(Wheel::ZoomV, 1.0, 0.0, true),
        Some(RollWheel::ZoomRows { up: true })
    );
    assert!(matches!(
        r.wheel_of(Wheel::ZoomH, -1.0, KEY_GUTTER as f32 + 10.0, true),
        Some(RollWheel::ZoomTime { up: false, x }) if (x - 10.0).abs() < 1e-6
    ));
    assert_eq!(
        r.wheel_of(Wheel::Scroll { dx: 0.0, dy: 2.0 }, 2.0, 0.0, true),
        Some(RollWheel::Pitch(2))
    );
    let per = r.view.px_per_tick();
    assert_eq!(
        r.wheel_of(Wheel::Scroll { dx: 50.0, dy: 0.0 }, 0.0, 0.0, false),
        Some(RollWheel::Time(-((50.0 / per).round() as i64)))
    );
    let rows = lane_menu(&r.lane);
    let all = rows.iter().find_map(|m| match m {
        zonus_app_core::menu_rows::MenuRow::Submenu { title, rows }
            if title == "All Controllers" =>
        {
            Some(rows.len())
        }
        _ => None,
    });
    assert_eq!(all, Some(8), "128 controllers, sixteen to a group");
    let picked = lane_choice(0xF500_0000 + 1000 + 7).unwrap();
    assert_eq!((picked.kind, picked.cc), (LaneKind::Controller, 7));
}
