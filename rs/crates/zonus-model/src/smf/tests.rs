//! Hand-built files for each reading rule, and what the writer produces.

use std::path::Path;

use super::*;
use crate::midi_clip::{ClipEvent, EventType, Note};
use crate::timeline::TimeSignature;

pub fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(data);
    out
}

pub fn file(kind: u8, division: u16, tracks: &[&[u8]]) -> Vec<u8> {
    let [high, low] = division.to_be_bytes();
    let mut out = chunk(b"MThd", &[0, kind, 0, tracks.len() as u8, high, low]);
    for track in tracks {
        out.extend(chunk(b"MTrk", track));
    }
    out
}

/// One track at the application's own resolution.
fn read_track(track: &[u8]) -> Song {
    read(&file(0, 960, &[track])).unwrap()
}

/// Start, length and velocity of the only track's notes.
fn notes(track: &[u8]) -> Vec<(i64, i64, i32)> {
    let song = read_track(track);
    let notes = song.tracks[0].notes.iter();
    notes
        .map(|n| (n.start_tick, n.length_ticks, n.velocity))
        .collect()
}

pub fn note(start: i64, length: i64, key: i32, velocity: i32, channel: i32) -> Note {
    Note {
        start_tick: start,
        length_ticks: length,
        note_number: key,
        velocity,
        channel,
    }
}

pub fn event(tick: i64, kind: EventType, channel: i32, a: i32, b: i32) -> ClipEvent {
    ClipEvent {
        tick,
        kind,
        channel,
        a,
        b,
    }
}

const NOT_MIDI: &str = "this is not a Standard MIDI File";

#[test]
fn extensions_match_in_any_case() {
    assert!(is_midi_file(Path::new("a/b.mid")));
    assert!(is_midi_file(Path::new("b.MiDi")));
    assert!(!is_midi_file(Path::new("mid")));
    assert!(!is_midi_file(Path::new("b.mid.wav")));
}

#[test]
fn timing_is_any_of_tempo_meter_marker() {
    let mut song = Song::default();
    assert_eq!(song.file_type, 1);
    assert!(!song.has_timing());
    let name = String::new();
    song.markers.push(Marker { tick: 0, name });
    assert!(song.has_timing());
}

#[test]
fn ticks_are_rounded_to_nearest() {
    // 7 per quarter: 1 tick = 137.14, 4 ticks = 548.57.
    let song = read(&file(0, 7, &[&[1, 0x90, 60, 5, 3, 0x80, 60, 0]])).unwrap();
    assert_eq!(song.tracks[0].notes, [note(137, 412, 60, 5, 1)]);
    assert_eq!(song.tracks[0].end_tick, 549);
    // 1920 per quarter: an exact half goes up.
    let song = read(&file(0, 1920, &[&[1, 0xC0, 9]])).unwrap();
    assert_eq!(song.tracks[0].events[0].tick, 1);
}

#[test]
fn header_errors() {
    let smpte = read(&file(0, 0xE728, &[])).unwrap_err();
    let text = "this MIDI file is timed in SMPTE frames, which Zonus does not read";
    assert_eq!(smpte, text);
    let mut trailing = file(0, 96, &[&[0, 0xC0, 1]]);
    trailing.push(0);
    let mut undeclared = file(0, 96, &[]);
    undeclared.extend(chunk(b"MTrk", &[]));
    let mut missing = file(0, 96, &[&[]]);
    missing.truncate(14);
    for bytes in [
        Vec::new(),
        b"hello, world, this is text".to_vec(),
        chunk(b"MThd", &[0, 0, 0, 0]),
        file(0, 0, &[]),
        file(3, 96, &[]),
        trailing,
        undeclared,
        missing,
    ] {
        assert_eq!(read(&bytes).unwrap_err(), NOT_MIDI);
    }
}

#[test]
fn longer_header_and_unknown_chunks() {
    let mut bytes = chunk(b"MThd", &[0, 1, 0, 1, 3, 0xC0, 9, 9, 9]);
    bytes.extend(chunk(b"XFIH", &[1, 2, 3]));
    bytes.extend(chunk(b"MTrk", &[0, 0xC0, 1]));
    assert_eq!(read(&bytes).unwrap().tracks.len(), 1);
}

#[test]
fn fewer_tracks_than_declared() {
    let mut bytes = chunk(b"MThd", &[0, 1, 0, 3, 3, 0xC0]);
    bytes.extend(chunk(b"XFIH", &[1, 2, 3]));
    assert_eq!(read(&bytes).unwrap_err(), NOT_MIDI, "no track at all");
    bytes.extend(chunk(b"MTrk", &[0, 0xC0, 1]));
    assert_eq!(read(&bytes).unwrap().tracks.len(), 1);
    bytes.extend(chunk(b"XFIH", &[1, 2, 3]));
    assert_eq!(read(&bytes).unwrap().tracks.len(), 1);
    bytes.extend(b"MTr");
    assert_eq!(read(&bytes).unwrap_err(), NOT_MIDI, "cut inside a chunk");
}

#[test]
fn riff_wrapping() {
    let inner = file(0, 960, &[&[0, 0xC0, 1]]);
    let mut bytes = b"RIFF\0\0\0\0RMID".to_vec();
    bytes.extend(b"LIST\x03\0\0\0abc\0data");
    bytes.extend((inner.len() as u32).to_le_bytes());
    bytes.extend(&inner);
    assert_eq!(read(&bytes), read(&inner));
    for end in 0..bytes.len() {
        assert_eq!(read(&bytes[..end]).unwrap_err(), NOT_MIDI);
    }
    bytes[8..12].copy_from_slice(b"WAVE");
    assert_eq!(read(&bytes).unwrap_err(), NOT_MIDI);
}

#[test]
fn running_status_and_long_deltas() {
    let track = [0, 0x90, 60, 100, 10, 62, 90, 0x81, 0, 60, 0, 0, 62, 0];
    assert_eq!(notes(&track), [(0, 138, 100), (10, 128, 90)]);
    let song = read_track(&[0xFF, 0xFF, 0xFF, 0x7F, 0xC0, 1]);
    assert_eq!(song.tracks[0].events[0].tick, 0x0FFF_FFFF);
}

#[test]
fn a_track_is_kept_up_to_nonsense() {
    let bad: [&[u8]; 9] = [
        &[0, 0xF8],                               // a real-time message
        &[0, 0xFF, 1, 0, 0, 5, 5],                // running status after a meta event
        &[0, 0xF0, 1, 0xF7, 0, 5, 5],             // and after SysEx
        &[0, 0xB0, 0x80, 0],                      // a status byte as data
        &[0, 0xB0, 7, 0x80],                      // and as the second data byte
        &[0x80, 0x80, 0x80, 0x80, 0, 0xC0, 1],    // a delta of five bytes
        &[0, 0xFF, 1, 50, 0],                     // a length past the chunk
        &[0, 0xFF, 0x80, 0],                      // no such meta type
        &[0, 0xF0, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F], // a length of five bytes
    ];
    for tail in bad {
        let mut track = vec![0, 0xC0, 1];
        track.extend(tail);
        track.extend([0, 0xC0, 2]);
        let song = read_track(&track);
        assert_eq!(song.tracks[0].events.len(), 1, "{tail:x?}");
    }
    // No running status to begin with.
    assert!(read_track(&[0, 60, 100]).tracks.is_empty());
}

#[test]
fn nothing_after_the_end_of_track() {
    let song = read_track(&[0, 0xC0, 1, 0, 0xFF, 0x2F, 0, 0, 0xC0, 2]);
    assert_eq!(song.tracks[0].events.len(), 1);
}

#[test]
fn note_pairing() {
    // Struck again: the earlier note ends there.
    let track = [0, 0x90, 60, 1, 10, 60, 2, 10, 60, 0];
    assert_eq!(notes(&track), [(0, 10, 1), (10, 10, 2)]);
    // Touching notes, note-off first and note-on first.
    let track = [0, 0x90, 60, 1, 10, 60, 0, 0, 60, 2, 10, 60, 0];
    assert_eq!(notes(&track), [(0, 10, 1), (10, 10, 2)]);
    let track = [0, 0x90, 60, 1, 10, 60, 2, 0, 60, 0, 10, 60, 0];
    assert_eq!(notes(&track), [(0, 10, 1), (10, 10, 2)]);
    // On and off at one tick, alone and touching an earlier note.
    let track = [5, 0x90, 60, 1, 0, 60, 0, 10, 0xC0, 1];
    assert_eq!(notes(&track), [(5, 1, 1)]);
    let track = [0, 0x90, 60, 1, 10, 60, 2, 0, 60, 0, 0, 60, 0, 10, 0xC0, 1];
    assert_eq!(notes(&track), [(0, 10, 1), (10, 1, 2)]);
    // A stray note-off before a note-on at one tick is not that note's.
    let track = [5, 0x90, 60, 0, 0, 60, 1, 10, 60, 0];
    assert_eq!(notes(&track), [(5, 10, 1)]);
}

#[test]
fn keys_and_channels_pair_separately() {
    let track = [
        0, 0x90, 60, 1, 0, 0x91, 60, 2, 5, 0x81, 60, 0, 5, 0x80, 60, 0,
    ];
    assert_eq!(notes(&track), [(0, 10, 1), (0, 5, 2)]);
}

#[test]
fn an_open_note_lasts_to_the_end_of_track() {
    assert_eq!(notes(&[0, 0x90, 60, 1, 50, 0xFF, 0x2F, 0]), [(0, 50, 1)]);
    assert_eq!(notes(&[7, 0x90, 60, 1]), [(7, 1, 1)]);
}

#[test]
fn distinct_file_ticks_pair_before_rounding() {
    let track = [0, 0x90, 60, 1, 1, 60, 0, 1, 60, 2, 1, 60, 0];
    let song = read(&file(0, 9600, &[&track])).unwrap();
    let expected = [note(0, 1, 60, 1, 1), note(0, 1, 60, 2, 1)];
    assert_eq!(song.tracks[0].notes, expected);
}

#[test]
fn channel_events() {
    let song = read_track(&[
        0, 0xB2, 119, 5, 1, 0xE2, 1, 2, 1, 0xC2, 9, 1, 0xD2, 8, 1, 0xA2, 60, 7, 1, 0xB2, 120, 0, 0,
        127, 0,
    ]);
    use EventType::*;
    assert_eq!(
        song.tracks[0].events,
        [
            event(0, Controller, 3, 119, 5),
            event(1, PitchBend, 3, 0, 257),
            event(2, ProgramChange, 3, 9, 0),
            event(3, ChannelPressure, 3, 0, 8),
            event(4, PolyPressure, 3, 60, 7),
        ]
    );
    assert_eq!(song.tracks[0].end_tick, 4);
    let line = "2 channel-mode messages (all notes off, reset...) were not imported";
    assert_eq!(song.report, [line]);
}

#[test]
fn names_and_the_conductor() {
    let conductor = b"\0\xFF\x03\x02\xC3\xA9\0\xFF\x03\x01x";
    let part = b"\0\xFF\x03\x01\xE9\0\xC0\x01";
    let second = b"\0\xFF\x03\x01z";
    let song = read(&file(1, 96, &[conductor, part, second])).unwrap();
    assert_eq!(song.name, "é");
    assert_eq!(song.tracks.len(), 1);
    assert_eq!(song.tracks[0].name, "é", "Latin-1");
    let song = read(&file(1, 96, &[b"", second])).unwrap();
    assert_eq!(song.name, "", "only the first conductor names the song");
}

#[test]
fn timing_comes_from_all_tracks_in_order() {
    let first = [
        10, 0xFF, 0x51, 3, 0x07, 0xA1, 0x20, 0, 0xFF, 0x51, 3, 0, 0, 0, 0, 0xFF, 6, 1, b'a',
    ];
    let second = [
        5, 0xFF, 0x51, 3, 0x0F, 0x42, 0x40, 0, 0xFF, 0x58, 4, 6, 3, 24, 8, 5, 0xFF, 7, 1, b'b', 0,
        0xFF, 0x58, 4, 0, 0, 24, 8, 0, 0xC0, 1,
    ];
    let song = read(&file(1, 960, &[&first, &second])).unwrap();
    let tempo: Vec<_> = song.tempo.iter().map(|t| (t.tick, t.bpm)).collect();
    assert_eq!(tempo, [(5, 60.0), (10, 120.0)]);
    let markers: Vec<_> = song.markers.iter().map(|m| (m.tick, &*m.name)).collect();
    assert_eq!(markers, [(10, "a"), (10, "b")]);
    let meter: Vec<_> = song
        .meter
        .iter()
        .map(|m| (m.tick, m.sig.numerator, m.sig.denominator))
        .collect();
    assert_eq!(meter, [(5, 6, 8), (10, 1, 1)]);
}

#[test]
fn report_texts() {
    let one: &[u8] = &[
        0, 0xFF, 0x20, 1, 0, 0, 0xFF, 0x7F, 0, 0, 0xFF, 0x54, 0, 0, 0xFF, 0x59, 0, 0, 0xFF, 1, 0,
        0, 0xFF, 5, 0, 0, 0xB0, 123, 0, 0, 0xF0, 1, 0xF7,
    ];
    let singular = [
        "1 SysEx message was not imported",
        "1 channel-mode message (all notes off, reset...) was not imported",
        "1 lyric was not imported",
        "1 text event (text, copyright, instrument name) was not imported",
        "1 key signature was not imported",
        "1 SMPTE offset was not imported",
        "1 sequencer-specific event was not imported",
        "1 other meta event was not imported",
    ];
    assert_eq!(read(&file(1, 96, &[one])).unwrap().report, singular);
    let plural = [
        "2 SysEx messages were not imported",
        "2 channel-mode messages (all notes off, reset...) were not imported",
        "2 lyrics were not imported",
        "2 text events (text, copyright, instrument name) were not imported",
        "2 key signatures were not imported",
        "2 SMPTE offsets were not imported",
        "2 sequencer-specific events were not imported",
        "2 other meta events were not imported",
        "the file is type 2: its patterns were laid side by side as parts",
    ];
    assert_eq!(read(&file(2, 96, &[one, one])).unwrap().report, plural);
}

#[test]
fn sysex_packets_are_one_message() {
    let song = read_track(&[
        0, 0xF0, 1, 1, 5, 0xF7, 1, 2, 5, 0xF7, 1, 0xF7, // one message in three packets
        0, 0xF7, 1, 0xF3, // an escape
    ]);
    assert_eq!(song.report, ["2 SysEx messages were not imported"]);
}

#[test]
fn writes_the_expected_bytes() {
    let song = Song {
        name: "S".into(),
        tempo: vec![
            TempoChange {
                tick: 0,
                bpm: 120.0,
            },
            TempoChange { tick: 1, bpm: 0.0 },
            TempoChange {
                tick: 1,
                bpm: f64::NAN,
            },
        ],
        meter: vec![MeterChange {
            tick: 200,
            sig: TimeSignature {
                numerator: 7,
                denominator: 12,
            },
        }],
        tracks: vec![Track {
            notes: vec![note(0, 10, 60, 100, 1), note(10, 5, 60, 200, 1)],
            events: vec![event(10, EventType::Controller, 1, 7, 300)],
            ..Track::default()
        }],
        ..Song::default()
    };
    let conductor = [
        0, 0xFF, 3, 1, b'S', 0, 0xFF, 0x51, 3, 0x07, 0xA1, 0x20, 0x81, 0x48, 0xFF, 0x58, 4, 7, 3,
        12, 8, 0, 0xFF, 0x2F, 0,
    ];
    let part = [
        0, 0x90, 60, 100, 10, 0x80, 60, 64, 0, 0xB0, 7, 127, 0, 0x90, 60, 127, 5, 0x80, 60, 64, 0,
        0xFF, 0x2F, 0,
    ];
    assert_eq!(write(&song), file(1, 960, &[&conductor, &part]));
}

#[test]
fn event_bytes_are_clamped() {
    use EventType::*;
    let cases: [(ClipEvent, &[u8]); 6] = [
        (event(0, Controller, 0, -1, 128), &[0xB0, 0, 127]),
        (event(0, PitchBend, 17, 0, 99_999), &[0xEF, 127, 127]),
        (event(0, PitchBend, 2, 0, 8192), &[0xE1, 0, 64]),
        (event(0, ProgramChange, 2, 200, 0), &[0xC1, 127]),
        (event(0, ChannelPressure, 2, 0, 5), &[0xD1, 5]),
        (event(0, PolyPressure, 2, 60, -5), &[0xA1, 60, 0]),
    ];
    for (e, bytes) in cases {
        assert_eq!(event_bytes(&e), bytes);
    }
}
