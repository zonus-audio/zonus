//! MIDI in the live engine (`Tests_MidiRecording` and the engine half of `Tests_MidiInput`), with the
//! allocation guard installed: a port's events placed in the block by their host time, the routing
//! by name, a virtual source, MIDI out to a port, a MIDI-only take, and the rules that turn a take
//! into a clip.

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::engine::Engine;
use zonus_engine::live_callback::{EngineHandle, split};
use zonus_engine::live_midi::VIRTUAL_KEYBOARD;
use zonus_engine::live_record::RecordOptions;
use zonus_engine::midi_recorder::{RecordedEvent, midi_recorder};
use zonus_engine::midi_take::{Bounds, build, make_clip, merge_into};
use zonus_engine::rt_guard::thread_violations as violations;
use zonus_engine::track::Track;
use zonus_engine::transport::Transport;
use zonus_io_api::fake::{FakeAudioBackend, FakeDevice, FakeMidiBackend};
use zonus_io_api::{AudioBackend, AudioStream, DeviceId, MidiDirection, MidiPortId, StreamConfig};
use zonus_model::midi_clip::MidiClip;
use zonus_model::tempo_map::PPQN;
use zonus_plugin_api::{Event, EventKind, EventList};

const PQ: i64 = PPQN as i64;

// --- the take becomes a clip (120 bpm at 48 kHz: a beat is 24000 samples and PPQN ticks) ---------

fn to_ticks(s: i64) -> i64 {
    (s as f64 / 24000.0 * PQ as f64).round() as i64
}
fn beats(b: f64) -> i64 {
    (b * 24000.0).round() as i64
}
fn on(at: f64, key: u8, vel: u8) -> RecordedEvent {
    RecordedEvent {
        timeline_sample: beats(at),
        status: 0x90,
        data1: key,
        data2: vel,
    }
}
fn off(at: f64, key: u8) -> RecordedEvent {
    RecordedEvent {
        timeline_sample: beats(at),
        status: 0x80,
        data1: key,
        data2: 0,
    }
}
fn cc(at: f64, n: u8, v: u8) -> RecordedEvent {
    RecordedEvent {
        timeline_sample: beats(at),
        status: 0xb0,
        data1: n,
        data2: v,
    }
}
fn plain(start: f64, end: f64) -> Bounds {
    Bounds {
        record_start: beats(start),
        record_end: beats(end),
        ..Bounds::default()
    }
}

#[test]
fn notes_are_paired_closed_and_counted_in_as_playback_would() {
    let t = build(&[on(1.0, 60, 90), off(1.5, 60)], plain(0.0, 4.0), &to_ticks);
    assert_eq!(t.notes.len(), 1, "one note out of two messages");
    let n = t.notes[0];
    assert_eq!((n.start_tick, n.length_ticks, n.velocity), (PQ, PQ / 2, 90));

    let t = build(&[on(1.0, 60, 90)], plain(0.0, 3.0), &to_ticks);
    assert_eq!(
        t.notes[0].end_tick(),
        3 * PQ,
        "a note held at the stop ends AT the stop"
    );

    let t = build(
        &[on(0.0, 60, 90), on(1.0, 60, 40), off(2.0, 60)],
        plain(0.0, 4.0),
        &to_ticks,
    );
    assert_eq!(t.notes.len(), 2, "two strikes, two notes");
    assert_eq!(
        (t.notes[0].length_ticks, t.notes[1].velocity),
        (PQ, 40),
        "a re-strike ends the first"
    );

    let t = build(
        &[
            on(0.0, 48, 90),
            off(0.5, 48),
            on(1.0, 55, 90),
            off(3.0, 55),
            on(2.5, 60, 90),
            off(3.0, 60),
        ],
        plain(2.0, 4.0),
        &to_ticks,
    );
    assert_eq!(
        t.notes.len(),
        2,
        "the note over before the record point is gone"
    );
    assert_eq!(
        (
            t.notes[0].note_number,
            t.notes[0].start_tick,
            t.notes[0].end_tick()
        ),
        (55, 2 * PQ, 3 * PQ),
        "one still sounding there is clipped to it, its end intact"
    );

    let t = build(
        &[cc(0.0, 64, 127), cc(1.0, 64, 100), on(3.0, 60, 90)],
        plain(2.0, 4.0),
        &to_ticks,
    );
    assert_eq!(
        t.events.len(),
        1,
        "only the last pedal position before the point"
    );
    assert_eq!(
        (t.events[0].b, t.events[0].tick),
        (100, 2 * PQ),
        "pinned to the record point"
    );

    assert!(build(&[], plain(0.0, 4.0), &to_ticks).is_empty());
}

#[test]
fn punch_and_loop_bound_the_take() {
    let t = build(
        &[
            on(1.0, 60, 90),
            off(1.5, 60),
            on(2.5, 62, 90),
            off(5.0, 62),
            on(6.0, 64, 90),
        ],
        plain(0.0, 3.0),
        &to_ticks,
    );
    assert_eq!(t.notes.len(), 2, "after the punch-out: not in the take");
    assert_eq!(
        t.notes[1].end_tick(),
        3 * PQ,
        "held across it: closed at it"
    );

    let looping = Bounds {
        record_start: 0,
        record_end: beats(4.0),
        loop_start: 0,
        loop_end: beats(4.0),
    };
    let t = build(
        &[
            on(0.5, 60, 90),
            off(3.5, 60),
            on(3.9, 62, 90),
            on(0.2, 67, 90),
            off(0.7, 67),
            off(1.0, 62),
        ],
        looping,
        &to_ticks,
    );
    assert_eq!(t.notes.len(), 3);
    assert!(
        t.notes.iter().all(|n| n.length_ticks > 0),
        "no negative length across the wrap"
    );
    let held = t.notes.iter().find(|n| n.note_number == 62).unwrap();
    assert_eq!(
        held.end_tick(),
        4 * PQ,
        "held across the wrap: ends at the loop end"
    );

    let t = build(
        &[
            on(1.0, 36, 100),
            off(1.2, 36),
            on(1.0, 42, 70),
            off(1.2, 42),
        ],
        looping,
        &to_ticks,
    );
    assert_eq!(
        t.notes[0].start_tick, t.notes[1].start_tick,
        "every pass lands on the same beat"
    );
}

#[test]
fn a_take_makes_a_clip_or_overdubs_one() {
    let take = build(&[on(0.0, 60, 90), off(0.5, 60)], plain(0.0, 8.0), &to_ticks);
    let clip = make_clip(&take, 0, 8 * PQ, "Take");
    assert_eq!(
        clip.window_length_ticks,
        8 * PQ,
        "eight beats recorded, an eight-beat clip"
    );

    let first = build(
        &[on(0.0, 36, 100), off(0.5, 36)],
        plain(0.0, 4.0),
        &to_ticks,
    );
    let mut clip = make_clip(&first, 0, 4 * PQ, "Kick");
    merge_into(
        &mut clip,
        &build(&[on(1.0, 42, 70), off(1.5, 42)], plain(0.0, 4.0), &to_ticks),
    );
    let keys: Vec<i32> = clip.notes().iter().map(|n| n.note_number).collect();
    assert_eq!(
        (keys, clip.window_length_ticks),
        (vec![36, 42], 4 * PQ),
        "merged, sorted, window kept"
    );

    let first = build(
        &[on(0.0, 36, 100), off(0.5, 36)],
        plain(0.0, 2.0),
        &to_ticks,
    );
    let mut clip = make_clip(&first, 0, 2 * PQ, "Kick");
    merge_into(
        &mut clip,
        &build(&[on(5.0, 42, 70), off(5.5, 42)], plain(1.0, 6.0), &to_ticks),
    );
    let n = clip.notes()[1];
    assert!(
        MidiClip::note_sounds(&n, clip.window_offset_tick, clip.window_end_tick()),
        "past the end: the window grew"
    );

    let mut clip = MidiClip::default();
    clip.timeline_start_tick = 8 * PQ;
    clip.window_offset_tick = 2 * PQ;
    clip.window_length_ticks = 4 * PQ;
    merge_into(
        &mut clip,
        &build(
            &[on(9.0, 64, 90), off(9.5, 64)],
            plain(8.0, 12.0),
            &to_ticks,
        ),
    );
    assert_eq!(
        clip.notes()[0].start_tick,
        3 * PQ,
        "rebased through a moved, trimmed clip"
    );
}

#[test]
fn the_recorder_keeps_what_a_clip_holds_and_the_earliest_when_full() {
    let (rec, mut input) = midi_recorder(4);
    let mut block = EventList::with_capacity(16);
    let midi = |time, bytes| Event {
        time,
        kind: EventKind::Midi { port: 0, bytes },
    };
    block.push(midi(0, [0xf8, 0, 0])); // clock: not part of the performance
    block.push(midi(5, [0xb0, 1, 64]));
    block.push(midi(9, [0xe0, 0, 64]));
    input.push(&block, 96000);
    let ev = rec.events();
    assert_eq!(
        ev.len(),
        2,
        "the clock is dropped, the CC and the bend kept"
    );
    assert_eq!((ev[0].timeline_sample, ev[1].status), (96005, 0xe0));
    block.clear();
    for k in 0..4 {
        block.push(midi(k, [0xb0, k as u8, 1]));
    }
    input.push(&block, 0);
    assert!(
        rec.overflowed() && rec.len() == 4,
        "full: the earliest are kept, and it says so"
    );
}

// --- the live engine ---------------------------------------------------------------------------

const BLOCK: u32 = 480; // 10 ms at 48 kHz

struct Rig {
    audio: FakeAudioBackend,
    dev: DeviceId,
    _stream: Box<dyn AudioStream>,
    midi: FakeMidiBackend,
    handle: EngineHandle,
}

fn keys() -> MidiPortId {
    MidiPortId("Keys".into())
}
fn synth() -> MidiPortId {
    MidiPortId("Synth".into())
}

fn rig(tracks: Vec<Track>) -> Rig {
    let device = FakeDevice::interface("fake", 0, 2);
    let dev = device.info.id.clone();
    let audio = FakeAudioBackend::new(vec![device]);
    let mut e = Engine::new(Arc::new(Transport::new()));
    e.prepare(48000.0, BLOCK as usize);
    e.set_tracks(tracks);
    let (cb, mut handle) = split(e);
    let config = StreamConfig {
        sample_rate: 48000,
        buffer_frames: BLOCK,
        input_channels: vec![],
        output_channels: vec![0, 1],
    };
    let mut stream = audio.open(&dev, &config, Box::new(cb)).unwrap();
    stream.start().unwrap();
    let midi = FakeMidiBackend::new(vec![
        FakeMidiBackend::port("Keys", MidiDirection::Input),
        FakeMidiBackend::port("Synth", MidiDirection::Output),
    ]);
    assert!(handle.open_midi_inputs(&midi, &["Keys".into()]).is_empty());
    handle
        .open_midi_outputs(Arc::new(midi.clone()), &["Synth".into()])
        .unwrap();
    Rig {
        audio,
        dev,
        _stream: stream,
        midi,
        handle,
    }
}

fn ms(x: f64) -> u64 {
    (x * 1.0e6) as u64
}

fn thru(source: &str) -> Track {
    let mut t = Track::new(1, "Thru");
    t.set_box_id(Uuid::from_u128(1));
    t.set_midi_source_name(source);
    t.set_midi_output_name("Synth");
    t
}

/// What reached the Synth port, waiting for the MIDI-out thread.
fn sent(m: &FakeMidiBackend, want: usize) -> Vec<(u64, Vec<u8>)> {
    for _ in 0..500 {
        let s: Vec<(u64, Vec<u8>)> = m
            .sent()
            .into_iter()
            .filter(|(p, _, _)| *p == synth())
            .map(|(_, t, b)| (t, b))
            .collect();
        if s.len() >= want {
            return s;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    Vec::new()
}

#[test]
fn a_port_reaches_a_track_one_block_late_with_its_timing_and_leaves_for_a_port() {
    let t = thru("Keys");
    t.params().set_monitoring(true);
    let r = rig(vec![t]);
    r.audio.pump(&r.dev, 2); // blocks 0 and 1, at 0 and 10 ms
    // Played 5 ms into block 1's span, so they arrive before block 2 (at 20 ms) and are placed
    // 5 ms into it.
    r.midi.inject(&keys(), ms(15.0), &[0x90, 60, 100]);
    r.midi.inject(&keys(), ms(17.5), &[0x80, 60, 0]);
    let before = violations();
    r.audio.pump(&r.dev, 1);
    assert_eq!(
        violations() - before,
        0,
        "MIDI in and out allocated on the audio thread"
    );
    let s = sent(&r.midi, 2);
    assert_eq!(
        s,
        vec![
            (ms(25.0), vec![0x90, 60, 100]),
            (ms(27.5), vec![0x80, 60, 0])
        ],
        "a block late, the spacing kept"
    );
}

#[test]
fn releasing_an_editor_note_survives_replacing_its_track_before_the_next_block() {
    let track = thru("Keys");
    let params = Arc::clone(track.params());
    let mut r = rig(vec![track]);
    params.preview_note_on(60, 100, 3);
    r.audio.pump(&r.dev, 1);
    assert_eq!(sent(&r.midi, 1)[0].1, [0x92, 60, 100]);

    // Resizing a note queues its audition release and immediately rebuilds the tracks.
    params.preview_note_off();
    r.handle.set_tracks(vec![thru("Keys")]).unwrap();
    r.handle.set_tracks(vec![thru("Keys")]).unwrap();
    let before = violations();
    r.audio.pump(&r.dev, 2);
    assert_eq!(violations() - before, 0);

    let messages: Vec<_> = sent(&r.midi, 2)
        .into_iter()
        .map(|(_, bytes)| bytes)
        .collect();
    assert_eq!(messages, [[0x92, 60, 100], [0x82, 60, 0]]);
}

#[test]
fn routing_by_name_arm_and_monitoring_decide_who_hears_a_source() {
    let t = thru("Elsewhere");
    let p = Arc::clone(t.params());
    p.set_monitoring(true);
    let mut r = rig(vec![t]);
    r.midi.inject(&keys(), ms(1.0), &[0x90, 60, 100]);
    r.audio.pump(&r.dev, 2);
    assert!(
        sent(&r.midi, 1).is_empty(),
        "routed to a source that is not there: silent"
    );

    // The on-screen keyboard is a source by name, like a port.
    let kbd = r.handle.virtual_midi_source(VIRTUAL_KEYBOARD).unwrap();
    let mut t = thru(VIRTUAL_KEYBOARD);
    t.params().set_monitoring(false);
    let p = Arc::clone(t.params());
    t.set_box_id(Uuid::from_u128(2));
    r.handle.set_tracks(vec![t]).unwrap();
    r.audio.pump(&r.dev, 1);
    assert!(r.handle.inject_midi(kbd, ms(25.0), &[0x90, 64, 80]));
    r.audio.pump(&r.dev, 2);
    assert!(
        sent(&r.midi, 1).is_empty(),
        "neither armed nor monitoring: it hears nothing"
    );
    p.set_armed(true);
    assert!(r.handle.inject_midi(kbd, ms(45.0), &[0x90, 65, 80]));
    r.audio.pump(&r.dev, 2);
    assert_eq!(sent(&r.midi, 1).len(), 1, "armed: the keyboard reaches it");
}

#[test]
fn an_armed_midi_track_records_a_take_with_no_audio_input() {
    let mut t = thru("Keys");
    t.set_midi_output_name("");
    t.params().set_armed(true);
    t.params().set_input_none();
    let mut r = rig(vec![t]);
    let dir = std::env::temp_dir();
    let opts = RecordOptions {
        count_in_bars: 0,
        bit_depth: 24,
        dir,
        input_offset: 0,
        output_offset: 0,
        satellite_input_offsets: Vec::new(),
    };
    r.handle
        .start_recording(&opts)
        .expect("a MIDI take needs no audio input");
    assert!(r.handle.transport().is_recording());
    r.audio.pump(&r.dev, 2);
    r.midi.inject(&keys(), ms(12.0), &[0x90, 60, 100]);
    r.midi.inject(&keys(), ms(15.0), &[0xf8]); // a clock: dropped
    r.midi.inject(&keys(), ms(18.0), &[0x80, 60, 0]);
    r.audio.pump(&r.dev, 1);
    r.handle.stop_recording().unwrap();
    r.audio.pump(&r.dev, 1);
    let tk = r.handle.finish_recording().unwrap().unwrap().remove(0);
    assert!(tk.file.is_none() && tk.frames == 0, "no file was opened");
    let at: Vec<(i64, u8)> = tk
        .midi_events
        .iter()
        .map(|e| (e.timeline_sample, e.status))
        .collect();
    // Played at 12 and 18 ms, heard a block later at the same place in the block: block 2 (from
    // sample 960), 2 and 8 ms in.
    assert_eq!(
        at,
        vec![(960 + 96, 0x90), (960 + 384, 0x80)],
        "stamped on the timeline"
    );
}

/// The control surface's gate on a port (C++ `ControlInput`, `Tests_ControlSurface`'s claim and
/// queue): a claimed address is withheld from the tracks and queued with its source, the mod wheel
/// passes until it is mapped, the same address on another source is not claimed, monitoring shows
/// everything without changing where it goes, and the waker is told.
#[test]
fn a_claimed_message_goes_to_the_surface_and_never_to_a_track() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use zonus_model::control_surface::claim_key_of;

    let t = thru("Keys");
    t.params().set_monitoring(true);
    let mut r = rig(vec![t]);
    let slot = r.handle.midi_source_index("Keys") as usize;
    let woken = Arc::new(AtomicUsize::new(0));
    let w = Arc::clone(&woken);
    let input = r.handle.control_input();
    input.set_waker(Some(Box::new(move || {
        w.fetch_add(1, Ordering::Relaxed);
    })));
    let fader = [0xb0u8, 7, 100];
    input.claim(slot, claim_key_of(&fader), true);
    assert!(input.is_claimed(slot, claim_key_of(&fader)));
    assert!(
        !input.is_claimed(slot + 1, claim_key_of(&fader)),
        "claims are per source"
    );

    r.audio.pump(&r.dev, 2);
    r.midi.inject(&keys(), ms(15.0), &fader);
    r.midi.inject(&keys(), ms(16.0), &[0xb0, 1, 100]); // the mod wheel, unmapped
    r.audio.pump(&r.dev, 1);
    let s = sent(&r.midi, 1);
    assert_eq!(
        s.iter().map(|(_, b)| b.clone()).collect::<Vec<_>>(),
        vec![vec![0xb0u8, 1, 100]],
        "only the unmapped message reached the track"
    );
    let input = r.handle.control_input();
    assert_eq!(
        input.pop().map(|e| (e.source, e.bytes)),
        Some((slot, fader)),
        "the claimed one arrived on the queue, with its source"
    );
    assert!(input.pop().is_none(), "and only it did");
    assert_eq!(woken.load(Ordering::Relaxed), 1, "the waker was told once");

    input.set_monitoring(true);
    r.midi.inject(&keys(), ms(35.0), &[0xb0, 1, 64]);
    r.audio.pump(&r.dev, 1);
    assert_eq!(
        sent(&r.midi, 2).len(),
        2,
        "monitoring claims nothing: it still reached the track"
    );
    let input = r.handle.control_input();
    assert_eq!(
        input.pop().map(|e| e.bytes),
        Some([0xb0, 1, 64]),
        "...and the panel sees it"
    );
    input.clear_claims();
    assert!(!input.is_claimed(slot, claim_key_of(&fader)));
    assert_eq!(input.take_dropped(), 0);
}

/// Panic reaches the hardware too (C++ `AudioEngine::panic` -> `midiOut.panicAll`): an external
/// synth told to play keeps playing until it is told otherwise.
#[test]
fn a_panic_silences_every_open_midi_output() {
    let mut r = rig(Vec::new());
    r.handle.panic().unwrap();
    let got = sent(&r.midi, 32);
    assert_eq!(
        got.len(),
        32,
        "sustain up and all notes off on all 16 channels: {got:?}"
    );
    assert_eq!(got[0].1, [0xb0, 64, 0], "sustain up first");
}
