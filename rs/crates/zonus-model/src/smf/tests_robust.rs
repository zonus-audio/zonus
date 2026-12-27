//! Round trips, and damaged files.

use super::tests::{event, file, note};
use super::*;
use crate::midi_clip::EventType;
use crate::timeline::TimeSignature;

/// A small xorshift generator: the same sequence on every run.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % limit
    }
}

fn song() -> Song {
    use EventType::*;
    let sig = |numerator, denominator| TimeSignature {
        numerator,
        denominator,
    };
    let marker = |tick, name: &str| Marker {
        tick,
        name: name.into(),
    };
    Song {
        name: "Pieseň ♪".into(),
        tracks: vec![
            Track {
                name: "Bass".into(),
                notes: vec![
                    note(0, 480, 40, 100, 1),
                    note(0, 960, 52, 1, 1),
                    note(480, 1, 40, 127, 1),
                    note(481, 20_000, 40, 64, 1),
                    note(481, 20, 40, 64, 16),
                ],
                events: vec![
                    event(0, ProgramChange, 1, 33, 0),
                    event(0, Controller, 1, 119, 127),
                    event(480, PitchBend, 1, 0, 16_383),
                    event(480, PitchBend, 1, 0, 8192),
                    event(500, PolyPressure, 1, 52, 3),
                    event(500, ChannelPressure, 16, 0, 9),
                ],
                end_tick: 20_481,
            },
            Track {
                events: vec![event(3_000_000, Controller, 5, 1, 0)],
                end_tick: 3_000_000,
                ..Track::default()
            },
        ],
        tempo: vec![
            TempoChange {
                tick: 0,
                bpm: 120.0,
            },
            TempoChange { tick: 7, bpm: 93.7 },
        ],
        meter: vec![
            MeterChange {
                tick: 0,
                sig: sig(4, 4),
            },
            MeterChange {
                tick: 3840,
                sig: sig(255, 64),
            },
        ],
        markers: vec![marker(0, "Intro"), marker(0, ""), marker(9999, "Refrén")],
        ..Song::default()
    }
}

#[test]
fn round_trip() {
    let song = song();
    let mut back = read(&write(&song)).unwrap();
    for (a, b) in song.tempo.iter().zip(&back.tempo) {
        assert_eq!(a.tick, b.tick);
        assert!((60e6 / a.bpm - 60e6 / b.bpm).abs() <= 0.500_001);
    }
    assert_eq!(back.tempo.len(), song.tempo.len());
    // A second trip changes nothing, tempo included.
    assert_eq!(read(&write(&back)).unwrap(), back);
    back.tempo.clone_from(&song.tempo);
    assert_eq!(back, song);
}

#[test]
fn random_round_trips() {
    let mut random = Random(0x1234_5678_9ABC_DEF1);
    for _ in 0..200 {
        let mut notes = Vec::new();
        for key in 0..8 {
            let mut tick = 0;
            for _ in 0..random.below(20) {
                tick += random.below(3) as i64 * 100;
                let length = 1 + random.below(300) as i64;
                let velocity = 1 + random.below(127) as i32;
                notes.push(note(tick, length, 60 + key / 2, velocity, 1 + key % 2));
                tick += length;
            }
        }
        notes.push(note(0, 1, 0, 1, 1));
        notes.sort_by_key(|n| n.start_tick);
        let end_tick = notes.iter().map(|n| n.end_tick()).max().unwrap();
        let track = Track {
            notes,
            end_tick,
            ..Track::default()
        };
        let song = Song {
            tracks: vec![track],
            ..Song::default()
        };
        assert_eq!(read(&write(&song)).unwrap(), song);
    }
}

#[test]
fn overlapping_notes_of_one_key() {
    let mut song = Song::default();
    song.tracks.push(Track {
        notes: vec![
            note(10, 30, 60, 2, 1),
            note(0, 20, 60, 1, 1),
            note(50, 5, 60, 3, 1),
            note(50, 9, 60, 4, 1),
        ],
        ..Track::default()
    });
    let back = read(&write(&song)).unwrap();
    let expected = [
        note(0, 10, 60, 1, 1),
        note(10, 30, 60, 2, 1),
        note(50, 1, 60, 3, 1),
        note(50, 9, 60, 4, 1),
    ];
    assert_eq!(back.tracks[0].notes, expected);
}

#[test]
fn values_out_of_range_are_clamped() {
    let mut song = Song::default();
    song.tempo.push(TempoChange {
        tick: -5,
        bpm: 1e-9,
    });
    song.tempo.push(TempoChange {
        tick: 0,
        bpm: 1e300,
    });
    song.meter.push(MeterChange {
        tick: i64::MAX,
        sig: TimeSignature {
            numerator: 1000,
            denominator: i32::MAX,
        },
    });
    song.tracks.push(Track {
        notes: vec![
            note(-10, 20, 200, 0, 0),
            note(5, -3, 61, 500, 99),
            note(i64::MAX, i64::MAX, 62, 1, 1),
            note(i64::MIN, i64::MIN, 63, 1, 1),
        ],
        ..Track::default()
    });
    let back = read(&write(&song)).unwrap();
    assert_eq!(back.tempo[0].bpm, 60e6 / f64::from(0xFF_FFFF));
    assert_eq!((back.tempo[0].tick, back.tempo[1].bpm), (0, 60e6));
    let sig = back.meter[0].sig;
    assert_eq!((sig.numerator, sig.denominator), (255, 1 << 30));
    let expected = [
        note(0, 1, 63, 1, 1),
        note(0, 10, 127, 1, 1),
        note(5, 1, 61, 127, 16),
        note(0x0FFF_FFFE, 1, 62, 1, 1),
    ];
    assert_eq!(back.tracks[0].notes, expected);
}

#[test]
fn only_truncations_between_tracks_are_read() {
    let bytes = write(&song());
    let readable: Vec<_> = (0..bytes.len())
        .filter(|end| read(&bytes[..*end]).is_ok())
        .collect();
    // The second and third track chunks begin where the whole chunks before them end.
    let tracks = bytes.windows(4).enumerate().filter(|(_, w)| w == b"MTrk");
    let begins: Vec<_> = tracks.map(|(i, _)| i).skip(1).collect();
    assert_eq!(begins.len(), 2);
    assert_eq!(readable, begins);
}

#[test]
fn every_truncation_of_a_track_is_read() {
    let bytes = write(&song());
    // The first part's chunk begins at the third chunk identifier.
    let begin = bytes.windows(4).enumerate().filter(|(_, w)| w == b"MTrk");
    let begin = begin.map(|(i, _)| i).nth(1).unwrap() + 8;
    let track = &bytes[begin..];
    for end in 0..track.len() {
        assert!(read(&file(0, 960, &[&track[..end]])).is_ok());
    }
}

#[test]
fn huge_declared_sizes() {
    let mut bytes = b"MThd\0\0\0\x06\0\x01\xFF\xFF\x03\xC0MTrk\xFF\xFF\xFF\xFF".to_vec();
    assert!(read(&bytes).is_err());
    bytes[4..8].fill(0xFF);
    assert!(read(&bytes).is_err());
    assert!(read(b"RIFF\0\0\0\0RMIDdata\xFF\xFF\xFF\xFF").is_err());
}

#[test]
fn corruption_never_panics() {
    let valid = write(&song());
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut readable = 0;
    for _ in 0..50_000 {
        let mut bytes = valid.clone();
        for _ in 0..=random.below(8) {
            let at = random.below(bytes.len());
            bytes[at] = random.below(256) as u8;
        }
        if let Ok(song) = read(&bytes) {
            readable += 1;
            assert!(song.tracks.iter().flat_map(|t| &t.notes).all(|n| {
                n.length_ticks >= 1 && (1..=127).contains(&n.velocity) && n.start_tick >= 0
            }));
            assert!(read(&write(&song)).is_ok());
        }
    }
    assert!(readable > 1000, "the loop must reach the event parser");
}
