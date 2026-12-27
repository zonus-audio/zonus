//! MIDI in the engine: ticks into a block (`Tests_MidiSchedule`), what a clip plays and chases
//! (the render half of `Tests_MidiClip`), a track's MIDI and audition, and the output bus
//! (`Tests_MidiOutput`) on the fake MIDI backend.

use std::sync::Arc;
use std::time::{Duration, Instant};

use zonus_engine::midi_clip_plan::{ChaseScratch, ClipPlan};
use zonus_engine::midi_output_bus::{MidiOutputBus, NO_PORT, event_bytes, midiout};
use zonus_engine::midi_schedule::{
    ScheduledEvent, append_all_notes_off, note_off, note_on, schedule_block, scheduled_before,
};
use zonus_engine::track::Track;
use zonus_io_api::fake::FakeMidiBackend;
use zonus_io_api::{MidiDirection, MidiPortId};
use zonus_model::midi_clip::{ClipEvent, EventType, MidiClip, Note};
use zonus_model::tempo_map::{PPQN, TempoMap, beats_to_ticks, ticks_to_beats};
use zonus_model::timeline::TempoPoint;
use zonus_plugin_api::{EventKind, EventList};

const SR: f64 = 48000.0;
const BLOCK: usize = 512;
const Q: i64 = PPQN as i64;

fn flat(bpm: f64) -> TempoMap {
    TempoMap::new(vec![TempoPoint {
        beat: 0.0,
        bpm,
        ramp: false,
    }])
}

fn bytes(k: &EventKind) -> [u8; 3] {
    event_bytes(k).expect("a MIDI event")
}

/// Every event over `blocks` blocks, as (absolute sample, bytes).
fn run(events: &[ScheduledEvent], map: &TempoMap, blocks: usize) -> Vec<(i64, [u8; 3])> {
    let mut out = Vec::new();
    for b in 0..blocks {
        let start = (b * BLOCK) as i64;
        let mut dest = EventList::with_capacity(256);
        schedule_block(events, map, SR, start, BLOCK, &mut dest);
        for e in dest.as_slice() {
            assert!((e.time as usize) < BLOCK, "inside its block");
            out.push((start + e.time as i64, bytes(&e.kind)));
        }
    }
    out
}

#[test]
fn ticks_into_a_block() {
    const { assert!(Q % 3 == 0 && Q % 8 == 0 && Q % 5 == 0 && Q % 24 == 0) };
    assert_eq!(beats_to_ticks(ticks_to_beats(7 * Q + 13)), 7 * Q + 13);

    let map = flat(120.0); // one beat = 24000 samples
    let mut events: Vec<ScheduledEvent> = [(0, 60), (Q, 61), (2 * Q, 62), (Q / 2, 63)]
        .iter()
        .map(|(t, k)| ScheduledEvent {
            tick: *t,
            kind: note_on(1, *k, 100),
        })
        .collect();
    events.sort_by(scheduled_before);
    let got = run(&events, &map, 128);
    assert_eq!(got.len(), 4, "every note once");
    for (s, b) in got {
        let want = match b[1] {
            60 => 0,
            63 => 12000,
            61 => 24000,
            _ => 48000,
        };
        assert!((s - want).abs() <= 1, "note {} at {s}, want {want}", b[1]);
    }

    // On a block boundary: once, in the block that starts there (tick 512 = sample 12800 at 120).
    let edge = [ScheduledEvent {
        tick: 512,
        kind: note_on(1, 64, 100),
    }];
    let got = run(&edge, &map, 30);
    assert_eq!(got.iter().map(|g| g.0).collect::<Vec<_>>(), [12800]);
    let far = [ScheduledEvent {
        tick: 100 * Q,
        kind: note_on(1, 65, 100),
    }];
    assert!(run(&far, &map, 4).is_empty());

    // Over a ramp the map decides.
    let ramp = TempoMap::new(vec![
        TempoPoint {
            beat: 0.0,
            bpm: 120.0,
            ramp: true,
        },
        TempoPoint {
            beat: 4.0,
            bpm: 240.0,
            ramp: true,
        }, // the ramp INTO a point is the point's
    ]);
    let got = run(
        &[ScheduledEvent {
            tick: 4 * Q,
            kind: note_on(1, 66, 100),
        }],
        &ramp,
        512,
    );
    let secs = got[0].0 as f64 / SR;
    assert!(
        (secs - ramp.beat_to_time(4.0)).abs() < 0.001
            && (secs - 2.0).abs() > 0.01
            && (secs - 1.0).abs() > 0.01,
        "{secs}"
    );

    // An off and the on replacing it at one tick keep their order.
    let mut pair = vec![
        ScheduledEvent {
            tick: Q,
            kind: note_on(1, 67, 100),
        },
        ScheduledEvent {
            tick: Q,
            kind: note_off(1, 60),
        },
    ];
    pair.sort_by(scheduled_before);
    let mut dest = EventList::with_capacity(8);
    schedule_block(&pair, &map, SR, 0, SR as usize, &mut dest);
    let kinds: Vec<u8> = dest
        .as_slice()
        .iter()
        .map(|e| bytes(&e.kind)[0] & 0xf0)
        .collect();
    assert_eq!(kinds, [0x80, 0x90], "the off before the on");

    let mut flush = EventList::with_capacity(64);
    append_all_notes_off(&mut flush, 0);
    let all: Vec<[u8; 3]> = flush.as_slice().iter().map(|e| bytes(&e.kind)).collect();
    assert_eq!(all.len(), 32);
    assert!(
        all.iter().filter(|b| b[1] == 64 && b[2] == 0).count() == 16
            && all.iter().filter(|b| b[1] == 123).count() == 16
    );
    assert!(!all.iter().any(|b| b[1] == 120), "not All Sound Off");
}

fn clip(window_beats: i64, notes: &[(i64, i64, i32)]) -> MidiClip {
    let mut c = MidiClip::default();
    c.window_length_ticks = window_beats * Q;
    for (s, l, k) in notes {
        c.add_note(Note {
            start_tick: *s,
            length_ticks: *l,
            note_number: *k,
            velocity: 100,
            channel: 1,
        });
    }
    c
}

/// What a clip emits over `seconds` in 512-sample blocks.
fn render(c: &MidiClip, seconds: f64) -> Vec<(i64, [u8; 3])> {
    let (plan, map) = (ClipPlan::build(c), flat(120.0));
    let mut out = Vec::new();
    let mut at = 0;
    while at < (seconds * SR) as i64 {
        let mut dest = EventList::with_capacity(256);
        plan.render_block(&map, SR, at, BLOCK, &mut dest);
        out.extend(
            dest.as_slice()
                .iter()
                .map(|e| (at + e.time as i64, bytes(&e.kind))),
        );
        at += BLOCK as i64;
    }
    out
}

fn balanced(v: &[(i64, [u8; 3])]) -> bool {
    let mut bal = [0i32; 128];
    for (_, b) in v {
        match b[0] & 0xf0 {
            0x90 => bal[b[1] as usize] += 1,
            0x80 => bal[b[1] as usize] -= 1,
            _ => {}
        }
    }
    bal.iter().all(|b| *b == 0)
}

#[test]
fn a_clip_plays_on_off_pairs_and_cuts_at_its_end() {
    let out = render(
        &clip(4, &[(0, Q / 2, 60), (Q, Q, 64), (2 * Q, Q / 4, 67)]),
        4.0,
    );
    assert!(balanced(&out) && out.len() == 6);
    let long = render(&clip(2, &[(Q, 8 * Q, 72)]), 8.0);
    assert!(balanced(&long) && long.len() == 2);
    let off = long.iter().find(|e| e.1[0] == 0x80).unwrap().0;
    assert!((off - 48000).abs() <= 1, "cut at the clip's end: {off}");

    let mut muted = clip(4, &[(0, Q, 60)]);
    muted.muted = true;
    assert!(render(&muted, 2.0).is_empty(), "a muted clip plays nothing");

    let butted = ClipPlan::build(&clip(4, &[(0, Q, 60), (Q, Q, 60)]));
    let mut dest = EventList::with_capacity(16);
    butted.render_block(&flat(120.0), SR, 0, (SR * 3.0) as usize, &mut dest);
    let order: Vec<u8> = dest
        .as_slice()
        .iter()
        .map(|e| bytes(&e.kind)[0] & 0xf0)
        .collect();
    assert_eq!(
        order,
        [0x90, 0x80, 0x90, 0x80],
        "the shared tick carries the off first"
    );
}

#[test]
fn events_play_windowed_and_chase_as_state() {
    let ev = |tick, kind, a, b| ClipEvent {
        tick,
        kind,
        channel: 1,
        a,
        b,
    };
    let mut c = clip(4, &[]);
    c.add_event(ev(0, EventType::Controller, 7, 40));
    c.add_event(ev(2 * Q, EventType::Controller, 7, 100));
    c.add_event(ev(Q, EventType::PitchBend, 0, 10000));
    c.add_event(ev(9 * Q, EventType::Controller, 7, 10));
    let out = render(&c, 4.0);
    assert_eq!(out.iter().filter(|e| e.1[0] == 0xb0).count(), 2);
    let bend = out.iter().find(|e| e.1[0] == 0xe0).unwrap().1;
    assert_eq!(
        i32::from(bend[1]) | (i32::from(bend[2]) << 7),
        10000,
        "fourteen bits"
    );

    let mut s = clip(8, &[(0, 6 * Q, 60)]);
    s.add_event(ev(0, EventType::Controller, 7, 20));
    s.add_event(ev(Q, EventType::Controller, 7, 90));
    s.add_event(ev(Q / 2, EventType::Controller, 1, 64));
    s.add_event(ev(6 * Q, EventType::Controller, 7, 5));
    s.add_event(ev(Q, EventType::PolyPressure, 60, 80));
    let mut chased = EventList::with_capacity(64);
    ClipPlan::build(&s).chase_block(
        &flat(120.0),
        SR,
        SR as i64,
        &mut chased,
        &mut ChaseScratch::default(),
    );
    let got: Vec<[u8; 3]> = chased.as_slice().iter().map(|e| bytes(&e.kind)).collect();
    assert_eq!(
        got,
        [[0xb0, 7, 90], [0xb0, 1, 64], [0x90, 60, 100]],
        "the last value per controller, no poly pressure, then the note"
    );

    // A note starting exactly at the playhead is the render's own, not the chase's.
    let p = ClipPlan::build(&clip(
        8,
        &[(0, 4 * Q, 60), (2 * Q, Q / 4, 62), (6 * Q, Q, 64)],
    ));
    let mut chased = EventList::with_capacity(16);
    let mut scratch = ChaseScratch::default();
    p.chase_block(&flat(120.0), SR, SR as i64, &mut chased, &mut scratch);
    assert_eq!(
        chased
            .as_slice()
            .iter()
            .map(|e| bytes(&e.kind)[1])
            .collect::<Vec<_>>(),
        [60]
    );
    let mut again = EventList::with_capacity(16);
    p.chase_block(&flat(120.0), SR, SR as i64, &mut again, &mut scratch);
    assert_eq!(
        again.len(),
        1,
        "the scratch is left clean for the next chase"
    );
}

#[test]
fn a_track_renders_only_while_playing_and_auditions_one_note() {
    let mut t = Track::new(1, "MIDI");
    t.set_midi_clips(vec![clip(4, &[(0, Q, 60)])]);
    let map = flat(120.0);
    let mut dest = EventList::with_capacity(64);
    t.render_midi_clips(&map, SR, 0, BLOCK, false, &mut dest);
    assert!(dest.is_empty(), "stopped is silent");
    t.render_midi_clips(&map, SR, 0, BLOCK, true, &mut dest);
    assert_eq!(dest.len(), 1);
    assert!(
        !t.midi_went_inactive(true) && t.midi_went_inactive(false) && !t.midi_went_inactive(false)
    );

    let p = Arc::clone(t.params());
    p.preview_note_on(64, 0, 3);
    assert!(p.is_previewing_note());
    p.preview_note_on(65, 90, 3); // the second ends the first
    p.preview_note_off();
    p.preview_note_off(); // idempotent
    let mut au = EventList::with_capacity(16);
    t.drain_preview_into(&mut au);
    let got: Vec<[u8; 3]> = au.as_slice().iter().map(|e| bytes(&e.kind)).collect();
    assert_eq!(
        got,
        [[0x92, 64, 1], [0x82, 64, 0], [0x92, 65, 90], [0x82, 65, 0]],
        "velocity never 0"
    );
    assert!(!p.is_previewing_note());
}

/// What the fake backend has been sent, once it has `n` events (the sender is a thread).
fn wait_sent(fake: &FakeMidiBackend, n: usize) -> Vec<(MidiPortId, u64, Vec<u8>)> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let sent = fake.sent();
        if sent.len() >= n || Instant::now() > deadline {
            return sent;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_output_bus() {
    assert!(
        midiout::is_sendable(0x90)
            && midiout::is_sendable(0xe5)
            && !midiout::is_sendable(0xf8)
            && !midiout::is_sendable(0xf0)
    );
    assert_eq!(midiout::force_channel(0x91, 0), 0x91);
    assert_eq!(midiout::force_channel(0x91, 10), 0x99);
    assert_eq!(midiout::force_channel(0x91, 17), 0x91);

    let fake = FakeMidiBackend::new(vec![
        FakeMidiBackend::port("Synth", MidiDirection::Output),
        FakeMidiBackend::port("Keys", MidiDirection::Input),
    ]);
    let (mut bus, mut tx) = MidiOutputBus::new(Arc::new(fake.clone()));
    assert_eq!(bus.available_ports(), ["Synth"]);
    bus.open(&["Synth".to_string(), "Nope".to_string()]);
    assert_eq!(
        (bus.num_ports(), bus.index_of("Synth"), bus.index_of("Nope")),
        (1, 0, NO_PORT)
    );

    let mut block = EventList::with_capacity(16);
    block.push(zonus_plugin_api::Event {
        time: 0,
        kind: note_on(1, 60, 100),
    });
    block.push(zonus_plugin_api::Event {
        time: 480,
        kind: note_off(1, 60),
    });
    block.push(zonus_plugin_api::Event {
        time: 1,
        kind: EventKind::Midi {
            port: 0,
            bytes: [0xf8, 0, 0],
        },
    });
    block.push(zonus_plugin_api::Event {
        time: 2,
        kind: EventKind::Midi {
            port: 0,
            bytes: [0xc0, 5, 0],
        },
    });
    assert!(tx.send(0, &block, 1_000_000_000, SR, 3));
    assert!(
        tx.send(NO_PORT, &block, 0, SR, 0),
        "no port sends nothing and drops nothing"
    );
    let sent = wait_sent(&fake, 3);
    let got: Vec<(u64, Vec<u8>)> = sent.iter().map(|s| (s.1, s.2.clone())).collect();
    assert_eq!(
        got,
        [
            (1_000_000_000, vec![0x92, 60, 100]),
            (1_010_000_000, vec![0x82, 60, 0]),
            (1_000_041_666, vec![0xc2, 5]),
        ],
        "timed, channel forced, clock dropped, a program change two bytes"
    );

    bus.panic_all();
    let sent = wait_sent(&fake, 3 + 32);
    assert_eq!(sent.len(), 35, "panic silences every channel of every port");
    assert_eq!(sent[3].2, [0xb0, 64, 0], "sustain up first");
    bus.close_all();
    assert_eq!(
        fake.sent().len(),
        35 + 32,
        "a port being closed is silenced first"
    );
    assert!(!bus.take_overflowed());
}
