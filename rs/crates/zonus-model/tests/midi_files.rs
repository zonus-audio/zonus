//! Standard MIDI Files: the reader and writer (`Tests_MidiFile`), placing a song in a project
//! (`Tests_MidiImport`) and gathering one from it (`Tests_MidiExport`). The oracle compares the
//! reader and the bytes with C++'s on built files, and the project half through round trips.

use zonus_box::Uuid;
use zonus_model::midi_clip::{ClipEvent, EventType, MidiClip, Note};
use zonus_model::project::{MidiDestination, MidiImportOptions, Project};
use zonus_model::smf::{self, MeterChange, Song, TempoChange, Track};
use zonus_model::timeline::TimeSignature;

fn note(start: i64, len: i64, n: i32) -> Note {
    Note {
        start_tick: start,
        length_ticks: len,
        note_number: n,
        velocity: 100,
        channel: 1,
    }
}

fn sig(n: i32, d: i32) -> TimeSignature {
    TimeSignature {
        numerator: n,
        denominator: d,
    }
}

fn song() -> Song {
    Song {
        name: "Song".into(),
        tracks: vec![Track {
            name: "Keys".into(),
            notes: vec![note(0, 480, 60), note(480, 480, 60), note(480, 960, 64)],
            events: vec![ClipEvent {
                tick: 100,
                kind: EventType::PitchBend,
                channel: 3,
                a: 0,
                b: 12000,
            }],
            end_tick: 1440,
        }],
        tempo: vec![TempoChange { tick: 0, bpm: 90.0 }],
        meter: vec![MeterChange {
            tick: 0,
            sig: sig(3, 4),
        }],
        markers: vec![smf::Marker {
            tick: 960,
            name: "B".into(),
        }],
        ..Song::default()
    }
}

#[test]
fn a_written_song_reads_back_as_itself() {
    let bytes = smf::write(&song());
    assert_eq!(&bytes[..4], b"MThd");
    let back = smf::read(&bytes).unwrap();
    assert_eq!(back.name, "Song");
    assert_eq!(back.tracks.len(), 1);
    let t = &back.tracks[0];
    assert_eq!(t.name, "Keys");
    assert_eq!(
        t.notes,
        song().tracks[0].notes,
        "butted notes of one key keep their lengths"
    );
    assert_eq!(t.events, song().tracks[0].events);
    // Through whole microseconds a quarter: 666667 us is 89.99995 BPM.
    assert_eq!(back.tempo[0].tick, 0);
    assert!((back.tempo[0].bpm - 90.0).abs() < 1e-4, "{:?}", back.tempo);
    assert_eq!(back.meter, song().meter);
    assert_eq!(back.markers, song().markers);
    assert!(back.report.is_empty());
}

#[test]
fn smpte_and_garbage_are_refused() {
    let mut bytes = smf::write(&song());
    bytes[12] = 0xE7; // -25 frames
    bytes[13] = 0x28;
    assert!(smf::read(&bytes).unwrap_err().contains("SMPTE"));
    assert!(smf::read(b"not a file").is_err());
    let mut longer = smf::write(&song());
    longer.push(0);
    assert!(smf::read(&longer).is_err(), "trailing bytes are refused");
}

fn project_with_clips() -> (Project, Uuid, Uuid) {
    let mut p = Project::new();
    let t = p.add_track("Keys", Uuid::nil());
    let mut c = MidiClip::default();
    c.timeline_start_tick = 960;
    c.window_length_ticks = 1920;
    c.add_note(note(0, 480, 60));
    c.add_note(note(960, 480, 62));
    let id = p.add_midi_clip_box(t, &c);
    (p, t, id)
}

#[test]
fn an_exported_clip_starts_at_its_own_start_and_carries_the_timing() {
    let (p, _, clip) = project_with_clips();
    let s = p.midi_song_of_clips(&[clip]);
    assert_eq!(s.tracks.len(), 1);
    let starts: Vec<i64> = s.tracks[0].notes.iter().map(|n| n.start_tick).collect();
    assert_eq!(starts, [0, 960]);
    assert_eq!(s.tempo[0].tick, 0);
    assert!((s.tempo[0].bpm - 120.0).abs() < 1e-9);
    assert_eq!(s.meter[0].sig, sig(4, 4));
    assert!(p.midi_song_of_clips(&[Uuid::new_v4()]).tracks.is_empty());
}

#[test]
fn an_import_asks_what_it_needs_and_lands_in_one_step() {
    let (mut p, keys, _) = project_with_clips();
    let mut two = song();
    two.tracks.push(Track {
        name: String::new(),
        notes: vec![note(0, 10, 40)],
        ..Track::default()
    });
    two.meter.push(MeterChange {
        tick: 1000,
        sig: sig(4, 4),
    });
    let q = p.midi_import_questions(&two, keys);
    assert!(q.ask_destination && q.offer_timing && !q.timing_by_default && q.any());

    let r = p.import_midi_song(
        &two,
        &MidiImportOptions {
            take_timing: true,
            file_name: "File".into(),
            ..MidiImportOptions::default()
        },
    );
    assert_eq!((r.tracks.len(), r.clips.len()), (2, 2));
    assert_eq!(
        p.track_name(r.tracks[1]),
        "File",
        "an unnamed part takes the file's name"
    );
    assert_eq!(
        r.report.len(),
        1,
        "the 4/4 change off a bar line was moved: {:?}",
        r.report
    );
    assert!((p.tempo_map().points()[0].bpm - 90.0).abs() < 1e-9);
    p.undo();
    assert!(p.track_box(r.tracks[0]).is_none(), "one undo step");
    assert!((p.tempo_map().points()[0].bpm - 120.0).abs() < 1e-9);

    let merged = p.import_midi_song(
        &two,
        &MidiImportOptions {
            destination: MidiDestination::MergedOnTarget,
            target_track: keys,
            file_name: "Merged".into(),
            ..MidiImportOptions::default()
        },
    );
    assert!(merged.tracks.is_empty());
    let clip = p.midi_clip(merged.clips[0]).unwrap();
    assert_eq!((clip.name.as_str(), clip.notes().len()), ("Merged", 4));
}
