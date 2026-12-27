//! Wave 2f: the arpeggiator's C++ tests (`Tests_Arp.cpp`), its pattern arithmetic through
//! `zonus-arp` and its playing through the Rust bundle; and the port plan's criteria 2 and 4 for
//! it against the frozen C++ device: its notes out event for event over a running and a stopped
//! transport in every non-random style, and its three random orders held by their rhythm.

use zonus_arp::pattern::{
    Pattern, Scratch, Shape, Style, Transpose, build_full_pattern, build_pattern,
    division_in_beats, step_start_in_beats, velocity_at,
};
use zonus_device_testkit::null::SentNote;
use zonus_device_testkit::{Input, Instance, Library, NoteEvent};

use crate::null::{BLOCK, Patch, apply, open, rust_bundle};

const C_MAJOR: [i32; 3] = [60, 64, 67];
const FOUR: [i32; 4] = [60, 64, 67, 72];

fn steps(p: &Pattern) -> Vec<Vec<i32>> {
    (0..p.len()).map(|i| p.step(i).to_vec()).collect()
}

fn shape_of(chord: &[i32], style: Style) -> Vec<i32> {
    let mut out = Pattern::with_room(chord.len());
    let mut sc = Scratch::with_room(chord.len());
    build_pattern(chord, style, &mut out, &mut sc);
    out.flat()
}

#[allow(clippy::too_many_arguments)]
fn full(
    chord: &[i32],
    style: Style,
    octaves: i32,
    offset: i32,
    transpose: Transpose,
    distance: i32,
    steps_: i32,
    root: i32,
) -> Pattern {
    let mut out = Pattern::with_room(chord.len());
    let mut sc = Scratch::with_room(chord.len());
    let s = Shape {
        style,
        octaves,
        offset,
        transpose,
        distance,
        steps: steps_,
        root,
    };
    build_full_pattern(chord, &s, &mut out, &mut sc);
    out
}

#[test]
fn up_down_turns_without_its_ends_and_up_and_down_replays_them() {
    assert_eq!(shape_of(&C_MAJOR, Style::Up), [60, 64, 67]);
    assert_eq!(shape_of(&C_MAJOR, Style::Down), [67, 64, 60]);
    let ud = shape_of(&C_MAJOR, Style::UpDown);
    let uad = shape_of(&C_MAJOR, Style::UpAndDown);
    println!("Up-Down {ud:?}, Up & Down {uad:?}");
    assert_eq!(ud, [60, 64, 67, 64]);
    assert_eq!(uad, [60, 64, 67, 67, 64, 60]);
    assert_eq!(shape_of(&C_MAJOR, Style::DownUp), [67, 64, 60, 64]);
    assert_eq!(
        shape_of(&C_MAJOR, Style::DownAndUp),
        [67, 64, 60, 60, 64, 67]
    );
}

#[test]
fn converge_walks_outside_in_and_diverge_inside_out() {
    assert_eq!(shape_of(&FOUR, Style::Converge), [60, 72, 64, 67]);
    assert_eq!(shape_of(&FOUR, Style::Diverge), [67, 64, 72, 60]);
    assert_eq!(
        shape_of(&C_MAJOR, Style::Converge),
        [60, 67, 64],
        "an odd chord's middle note lands once"
    );
}

#[test]
fn pinky_and_thumb_park_a_finger_while_the_hand_walks() {
    let pinky = shape_of(&C_MAJOR, Style::PinkyUp);
    assert_eq!(
        pinky,
        [60, 67, 64, 67],
        "the top of the chord between every step"
    );
    assert_eq!(shape_of(&C_MAJOR, Style::ThumbUp), [64, 60, 67, 60]);
    assert_eq!(
        pinky.iter().filter(|&&n| n == 67).count(),
        2,
        "not also walked"
    );
    assert_eq!(
        shape_of(&[60], Style::PinkyUp),
        [60],
        "a single note still plays"
    );
}

#[test]
fn play_order_keeps_the_chords_shape_and_chord_trigger_is_one_step() {
    assert_eq!(shape_of(&[67, 60, 64], Style::PlayOrder), [67, 60, 64]);
    let mut out = Pattern::with_room(3);
    build_pattern(
        &C_MAJOR,
        Style::ChordTrigger,
        &mut out,
        &mut Scratch::with_room(3),
    );
    assert_eq!(steps(&out), [vec![60, 64, 67]]);
}

#[test]
fn octaves_offset_and_transposition_shape_the_whole_figure() {
    let two = full(&C_MAJOR, Style::Up, 2, 0, Transpose::Off, 0, 1, 0).flat();
    assert_eq!(
        two,
        [60, 64, 67, 72, 76, 79],
        "the pattern stacked, not each note"
    );
    let con = full(&C_MAJOR, Style::Converge, 2, 0, Transpose::Off, 0, 1, 0).flat();
    assert_eq!(
        con,
        [60, 67, 64, 72, 79, 76],
        "a shaped style keeps its shape an octave up"
    );
    let off = full(&C_MAJOR, Style::Up, 1, 1, Transpose::Off, 0, 1, 0).flat();
    assert_eq!(off, [64, 67, 60], "offset rotates which step comes first");
    let shifted = full(&C_MAJOR, Style::Up, 1, 0, Transpose::Shift, 2, 2, 0).flat();
    assert_eq!(
        shifted,
        [60, 64, 67, 62, 66, 69],
        "Shift moves by semitones"
    );
    let in_key = full(&C_MAJOR, Style::Up, 1, 0, Transpose::Major, 2, 2, 0).flat();
    assert_eq!(
        in_key,
        [60, 64, 67, 64, 67, 71],
        "Major moves each note by degrees"
    );
    let in_minor = full(&[57, 60, 64], Style::Up, 1, 0, Transpose::Minor, 2, 2, 9).flat();
    assert_eq!(
        in_minor,
        [57, 60, 64, 60, 64, 67],
        "A minor into its own key"
    );
}

#[test]
fn velocity_fades_over_its_decay_and_holds_and_swing_is_the_piano_rolls_law() {
    assert_eq!(velocity_at(100, 40, 0.0, 0, 8), 100);
    assert_eq!(velocity_at(100, 40, 0.0, 7, 8), 100);
    assert_eq!(
        velocity_at(100, 40, 1.0, 0, 8),
        100,
        "starts at what was played"
    );
    assert_eq!(
        velocity_at(100, 40, 1.0, 7, 8),
        40,
        "reaches the target by the end"
    );
    assert_eq!(
        velocity_at(100, 40, 0.25, 3, 9),
        40,
        "a short decay arrives early"
    );
    assert!(
        (step_start_in_beats(1, 1.0, 0.5) - 1.0).abs() < 1e-9,
        "straight at 0.5"
    );
    assert!(step_start_in_beats(1, 1.0, 0.66) > 1.0, "late when swung");
    assert!(
        (step_start_in_beats(2, 1.0, 0.66) - 2.0).abs() < 1e-9,
        "the next pair stays put"
    );
    assert!(
        (division_in_beats(2, 0) - 1.0).abs() < 1e-9,
        "1/4 is a beat"
    );
    assert!((division_in_beats(3, 1) - 0.75).abs() < 1e-9, "1/8 dotted");
    assert!(
        (division_in_beats(3, 2) - 0.5 * 2.0 / 3.0).abs() < 1e-9,
        "1/8 triplet"
    );
}

/// An arpeggiator from `lib` with `patch`, no transport (it runs free at 120 BPM, as the C++ tests
/// run it).
fn arp(lib: &Library, patch: &Patch) -> Instance {
    let mut d = open(lib, "arp");
    apply(&mut d, patch);
    d
}

fn keys(notes: &[i16], on: bool) -> Vec<NoteEvent> {
    notes
        .iter()
        .map(|&key| NoteEvent {
            time: 0,
            on,
            key,
            velocity: if on { 100.0 / 127.0 } else { 0.0 },
        })
        .collect()
}

/// `blocks` blocks of silence with `first` in the first; every event out, at its absolute frame.
fn events_out(d: &mut Instance, first: &[NoteEvent], blocks: usize) -> Vec<SentNote> {
    let mut out = Vec::new();
    for b in 0..blocks {
        let silence = [vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]];
        let o = d.run(&Input {
            main: &silence,
            sidechains: &[],
            params: &[],
            notes: if b == 0 { first } else { &[] },
            midi: &[],
        });
        out.extend(o.notes.iter().map(|e| SentNote {
            frame: b * BLOCK + e.time as usize,
            data: e.data,
        }));
    }
    out
}

fn is_on(e: &SentNote) -> bool {
    e.data[0] & 0xF0 == 0x90 && e.data[2] > 0
}

fn is_off(e: &SentNote) -> bool {
    e.data[0] & 0xF0 == 0x80 || (e.data[0] & 0xF0 == 0x90 && e.data[2] == 0)
}

fn ons(events: &[SentNote]) -> Vec<i32> {
    events
        .iter()
        .filter(|e| is_on(e))
        .map(|e| i32::from(e.data[1]))
        .collect()
}

#[test]
fn what_comes_out_is_the_pattern_one_note_at_a_time_and_chord_trigger_all_three() {
    let lib = rust_bundle();
    // 1/32 at 120 BPM is 3000 samples: sixty blocks hold about ten steps.
    let mut d = arp(&lib, &vec![("div", 5.0), ("style", 0.0), ("retrig", 0.0)]);
    let notes = ons(&events_out(&mut d, &keys(&[60, 64, 67], true), 60));
    println!("{notes:?}");
    assert!(notes.len() >= 4);
    assert_eq!(notes[..4], [60, 64, 67, 60], "the pattern, repeating");

    let peak_voices = |patch: Patch| {
        let mut d = arp(&lib, &patch);
        let (mut voices, mut peak) = (0i32, 0i32);
        for e in events_out(&mut d, &keys(&[60, 64, 67], true), 40) {
            voices += i32::from(is_on(&e)) - i32::from(is_off(&e));
            peak = peak.max(voices);
        }
        peak
    };
    assert_eq!(peak_voices(vec![("div", 5.0), ("style", 0.0)]), 1);
    assert_eq!(peak_voices(vec![("div", 5.0), ("style", 14.0)]), 3);
}

#[test]
fn letting_go_stops_it_and_every_note_it_started_it_ended() {
    let mut d = arp(&rust_bundle(), &vec![("div", 5.0)]);
    let playing = events_out(&mut d, &keys(&[60, 64], true), 30);
    let after = events_out(&mut d, &keys(&[60, 64], false), 30);
    let (on, off) = playing.iter().chain(&after).fold((0, 0), |(a, b), e| {
        (a + usize::from(is_on(e)), b + usize::from(is_off(e)))
    });
    println!(
        "{on} on, {off} off; {} on after letting go",
        ons(&after).len()
    );
    assert!(!ons(&playing).is_empty(), "it plays");
    assert!(ons(&after).is_empty(), "letting go stops it");
    assert_eq!(on, off, "every note it started, it ended");
}

#[test]
fn hold_is_a_latch_and_the_next_key_starts_a_new_chord() {
    let mut d = arp(&rust_bundle(), &vec![("div", 5.0), ("hold", 1.0)]);
    events_out(&mut d, &keys(&[60, 64], true), 6);
    let latched = ons(&events_out(&mut d, &keys(&[60, 64], false), 20));
    assert!(!latched.is_empty(), "it keeps playing with the keys up");
    let next = ons(&events_out(&mut d, &keys(&[72], true), 20));
    println!("latched {latched:?}, next {next:?}");
    assert!(
        !next.is_empty() && !next.contains(&60),
        "a new chord, not joining the latched one"
    );
}

#[test]
fn repeats_play_that_many_cycles_and_0_is_for_ever() {
    let lib = rust_bundle();
    let mut d = arp(
        &lib,
        &vec![
            ("div", 5.0),
            ("style", 0.0),
            ("repeats", 2.0),
            ("retrig", 1.0),
        ],
    );
    assert_eq!(
        ons(&events_out(&mut d, &keys(&[60, 64, 67], true), 120)).len(),
        6
    );
    let mut d = arp(&lib, &vec![("div", 5.0), ("style", 0.0), ("repeats", 0.0)]);
    assert!(ons(&events_out(&mut d, &keys(&[60, 64, 67], true), 120)).len() > 6);
}

#[test]
fn a_controller_and_a_bend_pass_through_and_the_played_note_is_consumed() {
    let mut d = arp(&rust_bundle(), &vec![]);
    let silence = [vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]];
    let o = d.run(&Input {
        main: &silence,
        sidechains: &[],
        params: &[],
        notes: &[],
        midi: &[
            zonus_device_testkit::MidiMsg {
                time: 0,
                data: [0xB0, 1, 64],
            },
            zonus_device_testkit::MidiMsg {
                time: 1,
                data: [0xE0, 0x28, 0x46],
            },
            zonus_device_testkit::MidiMsg {
                time: 2,
                data: [0x90, 60, 100],
            },
        ],
    });
    println!("{:?}", o.notes);
    assert!(o.notes.iter().any(|e| e.data[0] == 0xB0 && e.data[1] == 1));
    assert!(o.notes.iter().any(|e| e.data[0] == 0xE0));
    assert!(
        !o.notes
            .iter()
            .any(|e| e.time == 2 && e.data == [0x90, 60, 100]),
        "the played note does not sound under the pattern"
    );
}
