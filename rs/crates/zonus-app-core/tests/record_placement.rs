//! A finished recording placed (C++ `handleStop`, `finishMidiTake`): a clip from the record point
//! with its head hidden and cut at the punch-out, a take per loop pass in a new comp group, a take
//! appended to the comp the setting picks, and MIDI as a new clip or overdubbed into one.

use zonus_app_core::record_placement::{Placed, StopContext, place_audio, place_midi_take};
use zonus_box::Uuid;
use zonus_engine::live_record::RecordedTake;
use zonus_engine::midi_recorder::RecordedEvent;
use zonus_model::boxtime;
use zonus_model::project::{ImportedFile, Project};

const RATE: f64 = 48000.0;

fn take(track: Uuid, start: i64, head: i64, visible: i64) -> RecordedTake {
    RecordedTake {
        track,
        file: Some("/tmp/rec.wav".into()),
        start_sample: start,
        stop_sample: start + 96000,
        visible_length: visible,
        source_offset: head,
        frames: 0,
        dropped_frames: 0,
        midi_events: Vec::new(),
        midi_overflowed: false,
    }
}

fn media(length: i64) -> ImportedFile {
    ImportedFile {
        name: "Vox".into(),
        length,
        source_file: String::new(),
        source_rate: RATE,
        media: "rec_0123456789ab_Vox.wav".into(),
    }
}

fn ctx() -> StopContext {
    StopContext {
        rate: RATE,
        comp_mode: 0, // the same region only
        ..Default::default()
    }
}

fn project() -> (Project, Uuid) {
    let mut p = Project::new();
    p.prepare_for_engine(RATE);
    let t = p.add_track("Vox", Uuid::nil());
    (p, t)
}

#[test]
fn a_take_becomes_a_clip_from_the_record_point_its_head_hidden_and_cut_at_the_punch_out() {
    let (mut p, t) = project();
    // 0.5 s of pre-roll and latency in front, 2 s of file, punched out after 1 s.
    let placed = place_audio(&mut p, &take(t, 96000, 24000, 48000), &media(96000), &ctx());
    let Placed::Clip(c) = placed else {
        panic!("a clip: {placed:?}");
    };
    let tc = p.time_conv();
    let b = p.graph().get_box(c).unwrap();
    let got = (
        boxtime::start(b, &tc),
        boxtime::offset(b, &tc),
        boxtime::length(b, &tc),
    );
    assert_eq!(
        got,
        (96000, 24000, 48000),
        "start, hidden head, punched length"
    );

    // No punch: everything after the head. Stopped before the record point: nothing.
    let placed = place_audio(&mut p, &take(t, 400000, 24000, 0), &media(96000), &ctx());
    let Placed::Clip(c) = placed else {
        panic!("{placed:?}")
    };
    let len = boxtime::length(p.graph().get_box(c).unwrap(), &tc);
    assert_eq!(len, 72000);
    let none = place_audio(&mut p, &take(t, 0, 24000, 0), &media(20000), &ctx());
    assert_eq!(none, Placed::Nothing);
}

#[test]
fn a_loop_recording_becomes_a_take_per_pass_the_newest_active_and_one_undo_step() {
    let (mut p, t) = project();
    let mut c = ctx();
    c.looping = Some((48000, 48000)); // a one-second loop
    // The head, then two whole passes and a 0.6 s third.
    let depth = p.graph().history_mark().depth;
    let placed = place_audio(
        &mut p,
        &take(t, 48000, 12000, 0),
        &media(12000 + 48000 * 2 + 28800),
        &c,
    );
    let Placed::Takes { comp, count } = placed else {
        panic!("takes: {placed:?}");
    };
    assert_eq!(count, 3);
    assert_eq!(p.graph().history_mark().depth, depth + 1, "one undo step");
    let takes = p.take_ids(comp);
    let windows: Vec<(i64, i64, i64)> = takes
        .iter()
        .map(|k| {
            let w = p.take_window(*k, 48000).unwrap();
            (w.start, w.offset, w.length)
        })
        .collect();
    assert_eq!(
        windows,
        [
            (48000, 12000, 48000),
            (48000, 60000, 48000),
            (48000, 108000, 28800)
        ],
        "every pass at the loop start, windowed into the one recording"
    );
    assert_eq!(p.active_take(comp), 2, "the newest pass is active");

    // The one recording holds the count-in before the first pass: a take's left edge pulled back
    // past the loop's start (its trim, as the take's own trim gesture writes it) reveals the
    // count-in on the first pass, and the first pass's end on the second (C++ ROADMAP: "trims past
    // the loop boundary reveal count-in / pre-roll audio").
    let tc = p.time_conv();
    let revealed: Vec<(i64, i64, i64)> = (takes.iter())
        .take(2)
        .map(|k| {
            let b = p.graph().get_box(*k).unwrap();
            let (slide, l, r) = (
                boxtime::slide(b, &tc),
                boxtime::trim_l(b, &tc),
                boxtime::trim_r(b, &tc),
            );
            p.set_take_edit(*k, slide, l - 6000, r);
            let w = p.take_window(*k, 48000).unwrap();
            (w.start, w.offset, w.length)
        })
        .collect();
    assert_eq!(
        revealed,
        [(42000, 6000, 54000), (42000, 54000, 54000)],
        "the count-in shown before the first pass, the first pass's end before the second"
    );
    p.undo();
    p.undo();

    // A second loop pass over the same region appends to that comp (Record-into-comp: same region).
    let placed = place_audio(&mut p, &take(t, 48000, 12000, 0), &media(12000 + 48000), &c);
    assert_eq!(placed, Placed::Takes { comp, count: 1 });
    assert_eq!(p.take_ids(comp).len(), 4);
    assert_eq!(p.active_take(comp), 3);
}

#[test]
fn a_recording_over_a_comp_the_setting_picks_is_appended_to_it_where_it_was_recorded() {
    let (mut p, t) = project();
    let cg = p.add_comp_group(t, 0, 192000);
    let mut c = ctx();
    c.comp_mode = 2; // any overlap
    let placed = place_audio(&mut p, &take(t, 96000, 0, 48000), &media(48000), &c);
    assert_eq!(placed, Placed::Takes { comp: cg, count: 1 });
    let k = *p.take_ids(cg).last().unwrap();
    let w = p.take_window(k, 0).unwrap();
    assert_eq!(
        (w.start, w.length),
        (96000, 48000),
        "inside the region, where it was played"
    );
}

fn note(at: i64, on: bool, key: u8) -> RecordedEvent {
    RecordedEvent {
        timeline_sample: at,
        status: if on { 0x90 } else { 0x80 },
        data1: key,
        data2: if on { 100 } else { 0 },
    }
}

#[test]
fn a_midi_take_makes_a_clip_then_overdubs_it() {
    let (mut p, t) = project();
    let mut tk = take(t, 0, 0, 0);
    tk.file = None;
    tk.stop_sample = 96000;
    tk.midi_events = vec![note(12000, true, 60), note(24000, false, 60)];
    let first = place_midi_take(&mut p, &tk, &ctx());
    assert!(!first.is_nil(), "a new clip");
    assert_eq!(p.midi_clip(first).unwrap().notes().len(), 1);
    tk.midi_events = vec![note(36000, true, 64), note(48000, false, 64)];
    let second = place_midi_take(&mut p, &tk, &ctx());
    assert_eq!(second, first, "overdubbed into the clip under it");
    assert_eq!(p.midi_clip(first).unwrap().notes().len(), 2);
    tk.midi_events.clear();
    assert!(
        place_midi_take(&mut p, &tk, &ctx()).is_nil(),
        "nothing played: nothing made"
    );
}
