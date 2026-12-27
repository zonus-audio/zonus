//! MIDI clips, graph side: the box form (`Tests_MidiClipIo`), the split, and the project's verbs
//! (`ProjectMidiClips.cpp`). Rendering one is the engine's.

use zonus_box::Uuid;
use zonus_model::midi_clip::{ClipEvent, EventType, MidiClip, Note};
use zonus_model::midi_clip_io;
use zonus_model::project::{MidiClipPlacement, Project};
use zonus_model::schema::key;

fn note(t: i64, len: i64, n: i32) -> Note {
    Note {
        start_tick: t,
        length_ticks: len,
        note_number: n,
        velocity: 100,
        channel: 1,
    }
}

fn clip(start: i64, len: i64, notes: &[Note]) -> MidiClip {
    let mut c = MidiClip::default();
    c.timeline_start_tick = start;
    c.window_length_ticks = len;
    for n in notes {
        c.add_note(*n);
    }
    c
}

#[test]
fn the_box_form_round_trips_and_skips_what_is_broken() {
    let mut c = clip(960, 3840, &[note(480, 240, 64), note(0, 120, 60)]);
    c.name = "Riff".into();
    c.colour = 0xff11_2233;
    c.add_event(ClipEvent {
        tick: 10,
        kind: EventType::PitchBend,
        channel: 2,
        a: 0,
        b: 9000,
    });
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let id = p.add_midi_clip_box(t, &c);
    let back = p.midi_clip(id).unwrap();
    assert_eq!(
        back, c,
        "notes sorted on the way in, everything else as written"
    );
    assert_eq!(back.notes()[0].note_number, 60);

    let raw = zonus_box::json::parse(
        r#"[{"t": 5, "n": 200, "v": 0, "ch": 99}, {"n": 60}, {"t": 1, "n": 60, "len": 0}, {"t": 2, "n": 61}]"#,
    )
    .unwrap();
    let notes = midi_clip_io::notes_from_value(&raw);
    assert_eq!(
        notes,
        [
            Note {
                start_tick: 5,
                length_ticks: 240,
                note_number: 127,
                velocity: 1,
                channel: 16
            },
            note(2, 240, 61)
        ]
    );
    let ev = zonus_box::json::parse(
        r#"[{"t": 1, "type": "future"}, {"t": 2, "type": "cc", "a": 300, "b": 300}]"#,
    )
    .unwrap();
    assert_eq!(
        midi_clip_io::events_from_value(&ev),
        [ClipEvent {
            tick: 2,
            kind: EventType::Controller,
            channel: 1,
            a: 127,
            b: 127
        }]
    );
}

#[test]
fn a_split_cuts_what_sounds_and_keeps_what_a_trim_hid() {
    let mut c = clip(
        1000,
        1000,
        &[note(-100, 400, 59), note(100, 400, 60), note(700, 100, 61)],
    );
    c.window_offset_tick = 0;
    c.add_event(ClipEvent {
        tick: 600,
        kind: EventType::Controller,
        channel: 1,
        a: 1,
        b: 2,
    });
    let (l, r) = c.split_at_timeline_tick(1300).unwrap();
    assert!(
        l.window_length_ticks == 300
            && r.window_offset_tick == 300
            && r.window_length_ticks == 700
            && r.timeline_start_tick == 1300
    );
    assert_eq!(
        l.notes()
            .iter()
            .map(|n| (n.start_tick, n.length_ticks))
            .collect::<Vec<_>>(),
        [(-100, 400), (100, 200)]
    );
    assert_eq!(
        r.notes()
            .iter()
            .map(|n| (n.start_tick, n.length_ticks))
            .collect::<Vec<_>>(),
        [(300, 200), (700, 100)],
        "the hidden one does not come back"
    );
    assert!(l.events().is_empty() && r.events().len() == 1);
    assert!(c.split_at_timeline_tick(1000).is_none() && c.split_at_timeline_tick(2000).is_none());
}

#[test]
fn the_verbs() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let u = p.add_track("U", Uuid::nil());
    let v = p.add_vca_track("V");
    assert!(
        p.add_midi_clip_box(v, &MidiClip::default()).is_nil(),
        "a VCA takes no clips"
    );
    let a = p.add_midi_clip_box(t, &clip(0, 960, &[note(0, 960, 60)]));
    let b = p.add_midi_clip_box(t, &clip(2000, 960, &[]));
    let c = p.add_midi_clip_box(u, &clip(3000, 960, &[]));

    let d = p.duplicate_midi_clip(a);
    assert!(
        p.midi_clip(d).unwrap().timeline_start_tick == 960 && p.track_of_midi_clip(d) == t,
        "back to back"
    );
    let right = p.split_midi_clip(b, 2480);
    assert_eq!(p.midi_clip(right).unwrap().timeline_start_tick, 2480);
    assert!(
        p.split_midi_clips(&[a, c], 3100).len() == 1,
        "only the clip the tick is in"
    );

    p.remove_midi_clips(&[d], 1);
    assert_eq!(
        p.midi_clip(b).unwrap().timeline_start_tick,
        2000 - 960,
        "ripple on its own track"
    );
    assert_eq!(
        p.midi_clip(c).unwrap().timeline_start_tick,
        3000,
        "not on another"
    );
    p.undo();
    assert_eq!(
        p.midi_clip(b).unwrap().timeline_start_tick,
        2000,
        "one step"
    );

    p.set_midi_clip_fades(a, 800, 800);
    let ca = p.midi_clip(a).unwrap();
    assert!(
        ca.fade_in_ticks == 800 && ca.fade_out_ticks == 160,
        "the out gives way"
    );
    p.set_midi_clip_loop(a, 480);
    p.set_midi_clip_gain(a, 9.0);
    p.set_midi_clip_reversed(a, true);
    p.set_midi_clip_muted(a, true);
    let ca = p.midi_clip(a).unwrap();
    assert!(ca.loop_length_ticks == 480 && ca.gain == 4.0 && ca.reversed && ca.muted);
    assert!(
        p.graph()
            .get_box(a)
            .unwrap()
            .get(key::LOOP_ENABLED)
            .to_bool()
    );

    p.set_midi_clip_placement(MidiClipPlacement {
        clip: a,
        timeline_start_tick: -5,
        window_offset_tick: 10,
        window_length_ticks: 3,
        target_track: u,
    });
    let ca = p.midi_clip(a).unwrap();
    assert!(
        ca.timeline_start_tick == 0
            && ca.window_length_ticks == 120
            && p.track_of_midi_clip(a) == u,
        "clamped, moved across"
    );
    p.set_midi_clip_placement(MidiClipPlacement {
        clip: a,
        timeline_start_tick: 0,
        window_offset_tick: 0,
        window_length_ticks: 960,
        target_track: v,
    });
    assert_eq!(p.track_of_midi_clip(a), u, "a VCA is no target");

    assert_eq!(p.midi_clip_to_overdub(u, 50, 100), a);
    assert!(p.midi_clip_to_overdub(u, 5000, 6000).is_nil());
    let mut content = clip(0, 1920, &[note(10, 10, 70)]);
    content.window_offset_tick = 5;
    p.set_midi_clip_content(a, &content);
    let ca = p.midi_clip(a).unwrap();
    assert!(ca.window_offset_tick == 5 && ca.window_length_ticks == 1920 && ca.notes().len() == 1);
}

#[test]
fn glue_bakes_what_each_clip_plays_into_one_clip() {
    const P: i64 = 960;
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let u = p.add_track("U", Uuid::nil());
    // At half gain, with a note the window hides.
    let mut a = clip(0, 2 * P, &[note(0, P, 60), note(3 * P, P, 61)]);
    a.gain = 0.5;
    a.name = "left".into();
    a.colour = 0xff11_2233;
    // Trimmed by one beat and looped every beat: its note and its CC play twice.
    let mut b = clip(4 * P, 2 * P, &[note(P, P / 2, 62)]);
    b.window_offset_tick = P;
    b.loop_length_ticks = P;
    b.add_event(ClipEvent {
        tick: P,
        kind: EventType::Controller,
        channel: 1,
        a: 7,
        b: 90,
    });
    // Muted: it widens the span and plays nothing.
    let mut c = clip(8 * P, P, &[note(0, P, 63)]);
    c.muted = true;
    let (a, b, c) = (
        p.add_midi_clip_box(t, &a),
        p.add_midi_clip_box(t, &b),
        p.add_midi_clip_box(t, &c),
    );
    let other = p.add_midi_clip_box(u, &clip(0, P, &[note(0, P, 64)]));
    p.graph_mut().clear_history();

    let g = p.glue_midi_clips(t, &[a, b, c, other]);
    let glued = p.midi_clip(g).expect("a glued clip");
    let notes: Vec<(i64, i64, i32, i32)> = (glued.notes().iter())
        .map(|n| (n.start_tick, n.length_ticks, n.note_number, n.velocity))
        .collect();
    let events: Vec<(i64, i32, i32)> = (glued.events().iter())
        .map(|e| (e.tick, e.a, e.b))
        .collect();
    println!(
        "glued: start {} length {} notes {notes:?} events {events:?}",
        glued.timeline_start_tick, glued.window_length_ticks
    );
    assert_eq!(
        (
            glued.timeline_start_tick,
            glued.window_offset_tick,
            glued.window_length_ticks
        ),
        (0, 0, 9 * P),
        "from the leftmost start to the muted clip's end"
    );
    assert_eq!(
        notes,
        [
            (0, P, 60, 50),
            (4 * P, P / 2, 62, 100),
            (5 * P, P / 2, 62, 100)
        ],
        "the gain baked in, the hidden and the muted notes gone, the loop played out"
    );
    assert_eq!(
        events,
        [(4 * P, 7, 90), (5 * P, 7, 90)],
        "the CC looped too"
    );
    assert!(
        glued.gain == 1.0 && glued.loop_length_ticks == 0 && !glued.reversed && !glued.muted,
        "plays as it is: {glued:?}"
    );
    assert_eq!((glued.name.as_str(), glued.colour), ("left", 0xff11_2233));
    assert_eq!(p.midi_clip_ids(t), vec![g], "the three replaced");
    assert_eq!(
        p.midi_clip_ids(u),
        vec![other],
        "another track's clip untouched"
    );

    p.undo();
    assert_eq!(p.midi_clip_ids(t), vec![a, b, c], "one undo step");
    assert!(
        p.glue_midi_clips(t, &[a]).is_nil(),
        "one clip is nothing to glue"
    );
}
