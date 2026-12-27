//! The event list and the lane under the roll (the C++ `Tests_MidiEventList` and the lane-name part
//! of `Tests_MidiEditor`): rows, cells, what typing does, and what a rejected edit leaves behind.

use zonus_app_core::midi_event_list::{self as el, Column as Col, Lists, RowKind};
use zonus_app_core::midi_lane::{self as ml, LaneKind, Spec};
use zonus_model::meter_map::MeterMap;
use zonus_model::midi_clip::{ClipEvent, EventType, MidiClip, Note};
use zonus_model::tempo_map::PPQN;
use zonus_model::timeline::{MeterPoint, TimeSignature};

const Q: i64 = PPQN as i64;

fn n(start: i64, len: i64, pitch: i32, velocity: i32, channel: i32) -> Note {
    Note {
        start_tick: start,
        length_ticks: len,
        note_number: pitch,
        velocity,
        channel,
    }
}

fn ev(tick: i64, kind: EventType, channel: i32, a: i32, b: i32) -> ClipEvent {
    ClipEvent {
        tick,
        kind,
        channel,
        a,
        b,
    }
}

fn sample() -> Lists {
    Lists {
        notes: vec![n(0, Q, 60, 100, 1), n(2 * Q, Q / 2, 64, 90, 2)],
        events: vec![
            ev(Q, EventType::Controller, 1, 7, 100),
            ev(3 * Q, EventType::PitchBend, 1, 0, 12000),
        ],
    }
}

fn meter(num: i32, den: i32) -> MeterMap {
    MeterMap::new(vec![MeterPoint {
        bar: 0,
        sig: TimeSignature {
            numerator: num,
            denominator: den,
        },
    }])
}

#[test]
fn rows_interleave_the_two_lists_in_time_order() {
    let rows = el::build(&sample());
    assert_eq!(rows.len(), 4);
    assert!(rows.windows(2).all(|w| w[0].tick <= w[1].tick));
    assert_eq!(
        (rows[0].kind, rows[1].kind),
        (RowKind::Note, RowKind::Event)
    );

    let same = Lists {
        notes: vec![n(Q, Q, 60, 100, 1)],
        events: vec![ev(Q, EventType::Controller, 1, 7, 100)],
    };
    assert_eq!(el::build(&same), el::build(&same));
    assert_eq!(
        el::build(&same)[0].kind,
        RowKind::Note,
        "a tie keeps the order it was written in"
    );
}

#[test]
fn positions_read_as_bar_beat_tick_on_the_timeline_through_the_meter() {
    let m = MeterMap::default();
    assert_eq!(el::position_text(0, &m, 0), "001:1:000");
    assert_eq!(el::position_text(Q + 240, &m, 0), "001:2:240");
    assert_eq!(el::position_text(4 * Q, &m, 0), "002:1:000");
    let shift = 16 * Q;
    assert_eq!(el::position_text(0, &m, shift), "005:1:000");

    assert_eq!(el::parse_position("001:2:240", &m, 0), Some(Q + 240));
    assert_eq!(el::parse_position("005:1:000", &m, shift), Some(0));
    assert_eq!(el::parse_position("1920", &m, 0), Some(1920));
    assert_eq!(el::parse_position("soon", &m, 0), None);
    assert_eq!(el::parse_position("1::2", &m, 0), None);

    let three = meter(3, 4);
    assert_eq!(el::position_text(3 * Q, &three, 0), "002:1:000");
    assert_eq!(el::parse_position("002:1:000", &three, 0), Some(3 * Q));
    assert_eq!(
        el::parse_position("001:2:000", &meter(6, 8), 0),
        Some(Q + Q / 2),
        "a dotted quarter"
    );

    assert_eq!(el::duration_text(Q + 240), "1:240");
    assert_eq!(el::parse_duration("2:000"), Some(2 * Q));
    assert_eq!(el::parse_duration("480"), Some(480));
    assert_eq!(el::parse_duration("long"), None);
}

#[test]
fn note_names_both_ways() {
    assert_eq!(el::note_name(60), "C4");
    assert_eq!(el::note_name(0), "C-1");
    assert_eq!(el::note_name(128), "");
    assert_eq!(el::parse_note("C4"), Some(60));
    assert_eq!(el::parse_note("C#4"), Some(61));
    assert_eq!(el::parse_note("Db4"), Some(61));
    assert_eq!(el::parse_note("Db-1"), Some(1));
    assert_eq!(el::parse_note("Cb-1"), None, "below MIDI is refused");
    assert_eq!(el::parse_note("c-1"), Some(0));
    assert_eq!(el::parse_note("60"), Some(60));
    assert_eq!(el::parse_note("H4"), None);
    assert_eq!(el::parse_note("C99"), None);
}

#[test]
fn cells_say_what_the_row_means() {
    let l = sample();
    let rows = el::build(&l);
    let m = MeterMap::default();
    let ctx = el::PositionContext {
        meter: Some(&m),
        shift_ticks: 0,
    };
    let cell = |r: usize, c: Col| el::cell_text(&l, &rows[r], c, &ctx);
    assert_eq!(cell(0, Col::Position), "001:1:000");
    assert_eq!(
        (cell(0, Col::Type), cell(0, Col::DataA), cell(0, Col::DataB)),
        ("Note".into(), "C4".into(), "100".into())
    );
    assert_eq!(
        (cell(1, Col::Type), cell(1, Col::DataA), cell(1, Col::DataB)),
        ("CC".into(), "7".into(), "100".into())
    );
    assert_eq!(cell(3, Col::Type), "Pitch Bend");
    assert_eq!(
        (
            cell(3, Col::DataA),
            cell(3, Col::DataB),
            cell(3, Col::Length)
        ),
        ("".into(), "12000".into(), "".into())
    );
    assert!(!el::is_editable(&l, &rows[3], Col::DataA));
    assert!(!el::is_editable(&l, &rows[3], Col::Length));
    assert!(el::is_editable(&l, &rows[0], Col::Length));

    // Without a meter a position is a plain duration.
    let bare = el::PositionContext::default();
    assert_eq!(el::cell_text(&l, &rows[1], Col::Position, &bare), "1:000");
}

#[test]
fn typing_into_a_cell_and_a_rejected_edit_changes_nothing() {
    let m = MeterMap::default();
    let ctx = el::PositionContext {
        meter: Some(&m),
        shift_ticks: 0,
    };
    let mut l = sample();
    let rows = el::build(&l);
    assert!(el::set_cell(&mut l, &rows[0], Col::DataA, "G5", &ctx) && l.notes[0].note_number == 79);
    assert!(el::set_cell(&mut l, &rows[0], Col::DataB, "1", &ctx) && l.notes[0].velocity == 1);
    assert!(el::set_cell(&mut l, &rows[0], Col::DataB, "999", &ctx) && l.notes[0].velocity == 127);
    assert!(!el::set_cell(&mut l, &rows[0], Col::DataA, "wat", &ctx));
    assert_eq!(l.notes[0].note_number, 79);
    assert!(el::set_cell(&mut l, &rows[0], Col::Length, "0", &ctx) && l.notes[0].length_ticks == 1);
    assert!(
        el::set_cell(&mut l, &rows[0], Col::Position, "001:2:000", &ctx)
            && l.notes[0].start_tick == Q
    );
    assert!(!el::set_cell(
        &mut l,
        &rows[0],
        Col::Position,
        "later",
        &ctx
    ));
    assert_eq!(l.notes[0].start_tick, Q);

    let mut l2 = sample();
    let rows2 = el::build(&l2);
    assert!(el::set_cell(&mut l2, &rows2[3], Col::DataB, "16000", &ctx) && l2.events[1].b == 16000);
    assert!(el::set_cell(&mut l2, &rows2[1], Col::DataB, "16000", &ctx) && l2.events[0].b == 127);
}

#[test]
fn changing_a_rows_type_defaults_its_data() {
    let ctx = el::PositionContext::default();
    let mut l = sample();
    let rows = el::build(&l);
    let tick = rows[0].tick;
    assert!(el::set_cell(&mut l, &rows[0], Col::Type, "CC", &ctx));
    assert_eq!((l.notes.len(), l.events.len()), (1, 3));
    let made = l
        .events
        .iter()
        .find(|e| e.tick == tick && e.kind == EventType::Controller)
        .unwrap();
    assert_eq!((made.a, made.b), (1, 64), "defaulted, not reinterpreted");

    let mut l3 = sample();
    let rows3 = el::build(&l3);
    el::set_cell(&mut l3, &rows3[0], Col::Type, "Pitch Bend", &ctx);
    let bend = l3
        .events
        .iter()
        .find(|e| e.kind == EventType::PitchBend && e.tick == 0)
        .unwrap();
    assert_eq!(bend.b, 8192, "centre");

    // And back to a note: a C++ default note at the row's tick and channel.
    let mut l4 = sample();
    let rows4 = el::build(&l4);
    el::set_row_type(&mut l4, &rows4[1], "Note");
    let back = l4.notes.iter().find(|n| n.start_tick == Q).unwrap();
    assert_eq!(
        (
            back.note_number,
            back.velocity,
            back.length_ticks,
            back.channel
        ),
        (60, 100, Q / 4, 1)
    );
}

#[test]
fn adding_inserting_removing_and_the_clip_round_trip() {
    let mut l = sample();
    let at = el::add_row(&mut l, "CC", 5 * Q, 3, 100, Q).unwrap();
    assert_eq!(l.events.len(), 3);
    assert_eq!(el::build(&l)[at].tick, 5 * Q);
    // Pinned as the C++ does it: an added CC row is controller 0 at value 0 (see add_row).
    let added = l.events.iter().find(|e| e.tick == 5 * Q).unwrap();
    assert_eq!(
        (added.kind, added.channel, added.a, added.b),
        (EventType::Controller, 3, 0, 0)
    );
    assert_eq!(el::add_row(&mut l, "Sysex", 6 * Q, 1, 100, Q), None);

    let mut l2 = sample();
    el::remove_rows(&mut l2, vec![0, 1]);
    assert_eq!((l2.notes.len(), l2.events.len()), (1, 1));
    assert_eq!(
        (l2.notes[0].note_number, l2.events[0].kind),
        (64, EventType::PitchBend)
    );

    let mut clip = MidiClip::default();
    clip.window_length_ticks = 8 * Q;
    let rebuilt = sample().into_clip(clip);
    assert_eq!(
        (
            rebuilt.notes().len(),
            rebuilt.events().len(),
            rebuilt.window_length_ticks
        ),
        (2, 2, 8 * Q)
    );
    assert_eq!(Lists::from_clip(&rebuilt), sample());

    let rows = el::build(&Lists {
        notes: vec![n(0, Q, 60, 100, 1), n(4 * Q, Q, 62, 100, 1)],
        events: vec![],
    });
    assert_eq!(el::insert_tick(&rows, 1, true), 2 * Q);
    assert_eq!(el::insert_tick(&rows, 0, false), 2 * Q);
    assert_eq!(el::insert_tick(&rows, 0, true), -Q);
    assert_eq!(el::insert_tick(&rows, 1, false), 5 * Q);
    let tight = el::build(&Lists {
        notes: vec![n(0, Q, 60, 100, 1), n(1, Q, 62, 100, 1)],
        events: vec![],
    });
    assert_eq!(el::insert_tick(&tight, 1, true), 0);
}

#[test]
fn the_controller_lane_edits_only_matching_events_and_can_add_or_remove_them() {
    let l = Lists {
        notes: vec![n(0, Q, 60, 100, 1), n(2 * Q, Q, 64, 40, 1)],
        events: vec![
            ev(Q, EventType::Controller, 1, 7, 90),
            ev(Q, EventType::Controller, 1, 1, 20),
            ev(Q, EventType::Controller, 2, 7, 55),
        ],
    };
    let velocity = Spec::new(LaneKind::Velocity, 1);
    let cc7 = Spec::new(LaneKind::Controller, 7);

    let seven = ml::points(&l.events, &cc7);
    assert_eq!(seven.len(), 1);
    assert_eq!(seven[0].value, 90);

    let mut drawn = l.clone();
    assert!(ml::set_value_at(&mut drawn, &cc7, Q, 30, 10) && drawn.events[0].b == 30);
    assert_eq!(drawn.events.len(), 3);
    assert!(
        !ml::set_value_at(&mut drawn, &cc7, Q, 30, 10),
        "the same value writes nothing"
    );
    assert!(ml::set_value_at(&mut drawn, &cc7, 5 * Q, 64, 10) && drawn.events.len() == 4);
    let made = drawn.events.iter().find(|e| e.tick == 5 * Q).unwrap();
    assert_eq!((made.a, made.channel, made.b), (7, 1, 64));

    let mut trail = l.clone();
    for i in 0..20 {
        ml::set_value_at(&mut trail, &cc7, Q + i, 50 + i as i32, 60);
    }
    assert_eq!(
        trail.events.iter().filter(|e| cc7.matches(e)).count(),
        1,
        "one point, not a trail"
    );

    let mut cut = l.clone();
    assert!(ml::remove_at(&mut cut, &cc7, Q, 10) && cut.events.len() == 2);
    assert!(!ml::remove_at(&mut cut, &velocity, 0, 10));
    assert_eq!(cut.notes.len(), 2);

    let bend = Spec::new(LaneKind::PitchBend, 0);
    assert_eq!((bend.max_value(), cc7.max_value()), (16383, 127));
    let mut bent = l;
    ml::set_value_at(&mut bent, &bend, 0, 99999, 10);
    assert_eq!(
        bent.events
            .iter()
            .find(|e| e.kind == EventType::PitchBend)
            .unwrap()
            .b,
        16383
    );
}

#[test]
fn lane_names_fit_the_gutter_and_every_controller_is_nameable() {
    let shorts: Vec<String> = ml::default_lanes()
        .iter()
        .map(ml::short_lane_name)
        .collect();
    assert_eq!(
        shorts,
        [
            "Vel", "CC 1", "CC 7", "CC 10", "CC 11", "CC 64", "CC 74", "Bend", "Press"
        ]
    );
    assert!(shorts.iter().all(|s| s.chars().count() <= 5));

    assert_eq!(ml::controller_name(42), "CC 42  Pan (fine)");
    assert_eq!(ml::controller_name(3), "CC 3");
    assert_eq!(ml::controller_name(74), "CC 74  Brightness");
    assert_eq!(
        ml::controller_name(7),
        ml::lane_name(&Spec::new(LaneKind::Controller, 7))
    );
    assert_eq!(ml::controller_name(7), "CC 7  Volume");
    assert_eq!(ml::controller_name(127), "CC 127", "a command, not a controller");
    let mut all: Vec<String> = (0..128).map(ml::controller_name).collect();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 128);
    assert_eq!(
        (ml::controller_name(-5), ml::controller_name(999)),
        (ml::controller_name(0), ml::controller_name(127))
    );
}
