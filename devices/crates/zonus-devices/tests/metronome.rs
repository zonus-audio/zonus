//! Wave 2f: the metronome's C++ tests (`Tests_Metronome.cpp`) through the Rust bundle, and the
//! port plan's criterion 4 for it: over a running transport at several tempos and meters, sample
//! for sample against the frozen C++ device, a parameter move splitting the blocks.

use zonus_device_testkit::{Input, Instance, Library, MidiMsg, ParamEvent};
use zonus_devices::metronome::{beats_per_bar, quarters_per_beat};

use crate::null::{BLOCK, Patch, RATE, apply, open, rust_bundle};

/// What the host's transport says for a run.
#[derive(Clone, Copy)]
struct Song {
    bpm: f64,
    ppq: f64,
    num: u16,
    den: u16,
    playing: bool,
}

const BAR_LINE_120: Song = Song {
    bpm: 120.0,
    ppq: 0.0,
    num: 4,
    den: 4,
    playing: true,
};

fn instance(lib: &Library, patch: &Patch, song: Song) -> Instance {
    let mut d = open(lib, "metronome");
    apply(&mut d, patch);
    d.set_tempo(song.bpm);
    d.set_transport(song.ppq, song.playing);
    d.set_time_signature(Some((song.num, song.den)));
    d
}

/// `frames` of silence through `d`, a block at a time, with raw MIDI at absolute frames and
/// parameter moves (absolute frame, parameter id, value); the left channel out.
fn render(
    d: &mut Instance,
    frames: usize,
    midi: &[(usize, [u8; 3])],
    moves: &[(usize, u32, f64)],
) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames);
    let mut at = 0;
    while at < frames {
        let len = BLOCK.min(frames - at);
        let input = [vec![0.0f32; len], vec![0.0f32; len]];
        let m: Vec<MidiMsg> = midi
            .iter()
            .filter(|(f, _)| (at..at + len).contains(f))
            .map(|(f, data)| MidiMsg {
                time: (f - at) as u32,
                data: *data,
            })
            .collect();
        let p: Vec<ParamEvent> = moves
            .iter()
            .filter(|(f, _, _)| (at..at + len).contains(f))
            .map(|&(f, id, value)| ParamEvent {
                time: (f - at) as u32,
                id,
                value,
            })
            .collect();
        let o = d.run(&Input {
            main: &input,
            sidechains: &[],
            params: &p,
            notes: &[],
            midi: &m,
        });
        out.extend_from_slice(&o.main[0]);
        at += len;
    }
    out
}

/// A click found in a rendered channel: where it starts and its peak over the window after.
#[derive(Clone, Copy, Debug)]
struct Click {
    at: usize,
    peak: f32,
}

/// Every click, as the C++ test finds them: a rise out of silence, ended only by a run of 32
/// silent samples (a sine crosses zero every half cycle).
fn clicks_in(d: &[f32], window: usize) -> Vec<Click> {
    let mut out = Vec::new();
    let mut in_click = false;
    for i in 0..d.len() {
        let sounding = d[i].abs() > 1.0e-6;
        if sounding && !in_click {
            let peak = d[i..(i + window).min(d.len())]
                .iter()
                .fold(0.0f32, |m, x| m.max(x.abs()));
            out.push(Click { at: i, peak });
            in_click = true;
        } else if !sounding && in_click {
            let quiet = d[i..(i + 32).min(d.len())]
                .iter()
                .all(|x| x.abs() <= 1.0e-6);
            if quiet {
                in_click = false;
            }
        }
    }
    out
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

fn note_on(channel: u8, key: u8, velocity: u8) -> [u8; 3] {
    [0x90 | channel, key, velocity]
}

#[test]
fn a_felt_beat_is_a_dotted_one_in_a_compound_meter() {
    let cases = [
        ((4, 4), 1.0, 4),
        ((3, 4), 1.0, 3),
        ((6, 8), 1.5, 2),
        ((12, 8), 1.5, 4),
        ((7, 8), 0.5, 7),
        ((3, 8), 0.5, 3),
        ((2, 2), 2.0, 2),
    ];
    for ((n, d), qpb, per_bar) in cases {
        println!(
            "{n}/{d}: {} quarters x {}",
            quarters_per_beat(n, d),
            beats_per_bar(n, d)
        );
        assert_eq!(quarters_per_beat(n, d), qpb, "{n}/{d}");
        assert_eq!(beats_per_bar(n, d), per_bar, "{n}/{d}");
    }
}

#[test]
fn the_tempo_source_clicks_on_the_beat_and_accents_the_bar() {
    let mut d = instance(&rust_bundle(), &vec![], BAR_LINE_120);
    let out = render(&mut d, RATE as usize, &[], &[]);
    let clicks = clicks_in(&out, 64);
    println!("{clicks:?}");
    assert_eq!(clicks.len(), 2, "one second at 120 BPM holds two beats");
    // One sample of slack, the detector's: a burst's first sample is sin(0) = 0.
    assert!(clicks[0].at <= 1, "on the bar line: {}", clicks[0].at);
    assert!(
        clicks[1].at.abs_diff(24000) <= 1,
        "a beat later: {}",
        clicks[1].at
    );
    assert!(
        clicks[0].peak > clicks[1].peak * 1.3,
        "the downbeat is the louder: {} against {}",
        clicks[0].peak,
        clicks[1].peak
    );
}

#[test]
fn a_stopped_transport_is_silent() {
    let song = Song {
        playing: false,
        ..BAR_LINE_120
    };
    let mut d = instance(&rust_bundle(), &vec![], song);
    let out = render(&mut d, RATE as usize, &[], &[]);
    assert!(peak(&out) <= 1.0e-9, "peak {}", peak(&out));
}

#[test]
fn the_midi_source_plays_what_it_is_sent_its_accent_from_the_note_and_shaped_by_velocity() {
    let lib = rust_bundle();
    // Short clicks, the notes further apart: the voice is monophonic on purpose.
    let short: Patch = vec![("source", 1.0), ("lengthMs", 5.0)];
    let mut d = instance(&lib, &short, BAR_LINE_120);
    let out = render(
        &mut d,
        2048,
        &[(0, note_on(9, 76, 127)), (800, note_on(9, 77, 127))],
        &[],
    );
    let c = clicks_in(&out, 64);
    println!("76 then 77: {c:?}");
    assert_eq!(c.len(), 2);
    assert!(
        c[0].at <= 1 && c[1].at.abs_diff(800) <= 1,
        "where the notes were"
    );
    assert!(
        c[0].peak > c[1].peak * 1.3,
        "note 76 is the downbeat, the louder"
    );

    let mut d = instance(&lib, &short, BAR_LINE_120);
    let out = render(
        &mut d,
        2048,
        &[(0, note_on(9, 76, 127)), (800, note_on(9, 76, 40))],
        &[],
    );
    let c = clicks_in(&out, 64);
    println!("velocities 127 and 40: {c:?}");
    assert!(
        c.len() == 2 && c[0].peak > c[1].peak * 2.0,
        "a quiet note, a quiet click"
    );

    // Long clicks read before their decay: 76, 75 and 77 are the downbeat, the accent and a beat.
    let long: Patch = vec![
        ("source", 1.0),
        ("lengthMs", 200.0),
        ("accentLevel", 0.9),
        ("downLevel", 0.5),
        ("beatLevel", 0.3),
    ];
    let mut d = instance(&lib, &long, BAR_LINE_120);
    let out = render(
        &mut d,
        36000,
        &[
            (0, note_on(9, 76, 127)),
            (12000, note_on(9, 75, 127)),
            (24000, note_on(9, 77, 127)),
        ],
        &[],
    );
    let c = clicks_in(&out, 64);
    println!("76, 75, 77: {c:?} (set 0.5, 0.9, 0.3)");
    assert_eq!(c.len(), 3);
    assert!((c[0].peak - 0.5).abs() < 0.03);
    assert!((c[1].peak - 0.9).abs() < 0.04);
    assert!((c[2].peak - 0.3).abs() < 0.02);
}

#[test]
fn the_subdivision_has_a_level_of_its_own() {
    // Beat 2 of a 4/4 bar, two clicks a beat; the subdivision set louder than the beat, which was
    // impossible at 45 % of it. Long clicks, so the level is read before the decay.
    let patch: Patch = vec![
        ("subdiv", 1.0),
        ("beatLevel", 0.3),
        ("subLevel", 0.6),
        ("lengthMs", 200.0),
    ];
    let song = Song {
        ppq: 1.0,
        ..BAR_LINE_120
    };
    let mut d = instance(&rust_bundle(), &patch, song);
    let out = render(&mut d, 24000, &[], &[]);
    let c = clicks_in(&out, 64);
    println!("{c:?} (set 0.3, 0.6)");
    assert_eq!(c.len(), 2);
    assert!((c[0].peak - 0.3).abs() < 0.02 && (c[1].peak - 0.6).abs() < 0.03);
}

#[test]
fn the_two_sources_do_not_leak_into_each_other() {
    let lib = rust_bundle();
    let stopped = Song {
        playing: false,
        ..BAR_LINE_120
    };
    let mut d = instance(&lib, &vec![], stopped);
    let out = render(&mut d, BLOCK, &[(0, note_on(9, 76, 127))], &[]);
    assert!(peak(&out) <= 1.0e-9, "the Tempo source ignores notes");
    let mut d = instance(&lib, &vec![("source", 1.0)], BAR_LINE_120);
    let out = render(&mut d, BLOCK, &[], &[]);
    assert!(
        peak(&out) <= 1.0e-9,
        "the MIDI source clicks nothing on its own"
    );
}
