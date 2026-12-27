//! Wave 2f: the chord analyser's C++ tests (`Tests_Chord.cpp`). The audio passes through
//! bit-identical to the frozen C++ in every null case (`port.rs`). A test instance has no metering,
//! so the device is driven as `process` drives it once the channels are summed (`Chord::hear`), and
//! named as the editor names it (`chord_name` with CAPO's frets).

use zonus_device_sdk::Processor;
use zonus_device_testkit::Input;
use zonus_devices::chord::detector::{ChordResult, Quality, chord_name, pitch_class_name};
use zonus_devices::chord::{self, Chord};
use zonus_dsp::Lcg48;

use crate::null::{open, rust_bundle};

const SR: f64 = 48_000.0;
const BLOCK: usize = 256;
const E: i32 = 4;
const GS: usize = 8;
const B: usize = 11;

/// One plucked string: six partials, offset phases.
struct Str {
    inc: f64,
    phase: f64,
    a: f32,
}

impl Str {
    fn new(midi: i32, a: f32) -> Self {
        Self {
            inc: std::f64::consts::TAU * 440.0 * 2f64.powf(f64::from(midi - 69) / 12.0) / SR,
            phase: 0.0,
            a,
        }
    }

    fn next(&mut self) -> f32 {
        self.phase += self.inc;
        const H: [f32; 6] = [1.0, 0.9, 0.7, 0.4, 0.3, 0.2];
        let s: f32 = (0..6)
            .map(|k| H[k] * (self.phase * (k + 1) as f64 + 0.7 * k as f64).sin() as f32)
            .sum();
        self.a * s
    }
}

fn chord_of(midis: &[i32]) -> impl FnMut() -> f32 {
    let mut strings: Vec<Str> = midis.iter().map(|&m| Str::new(m, 0.25)).collect();
    move || {
        let n = strings.len().max(1) as f32;
        strings.iter_mut().map(Str::next).sum::<f32>() / n
    }
}

fn params(over: &[(usize, f64)]) -> Vec<f64> {
    let mut p: Vec<f64> = chord::DEF.params.iter().map(|s| s.default).collect();
    for &(i, v) in over {
        p[i] = v;
    }
    p
}

fn make() -> Chord {
    let mut d = Chord::default();
    d.activate(SR, BLOCK as u32);
    d
}

fn play(d: &mut Chord, p: &[f64], mut sample: impl FnMut() -> f32, seconds: f64) {
    let mut at = 0;
    while at < (seconds * SR) as usize {
        let buf: Vec<f32> = (0..BLOCK).map(|_| sample()).collect();
        d.hear(&buf, p);
        at += BLOCK;
    }
}

fn result(d: &Chord) -> ChordResult {
    d.detector().result()
}

fn describe(r: &ChordResult) -> String {
    let heard: Vec<&str> = (0..12)
        .filter(|&pc| r.chroma[pc] > 0.2)
        .map(|pc| pitch_class_name(pc as i32))
        .collect();
    format!(
        "name \"{}\" conf {:.2} explained {:.2} voices {} {heard:?}",
        chord_name(r, 0),
        r.confidence,
        r.explained,
        r.num_voices
    )
}

#[test]
fn a_power_chord_is_a_fifth_and_no_third_is_invented() {
    let mut d = make();
    let p = params(&[]);
    play(&mut d, &p, chord_of(&[40, 47, 52]), 1.5);
    let r = result(&d);
    println!("E5: {}", describe(&r));
    assert!(r.known && r.root_pc == E && r.quality == Quality::Fifth);
    assert!(r.chroma[GS] < 0.25);
    assert_eq!(chord_name(&r, 0), "E5");
}

#[test]
fn e_minor_and_e_major_are_told_apart() {
    let p = params(&[]);
    let mut d = make();
    play(&mut d, &p, chord_of(&[40, 47, 52, 55, 59, 64]), 1.5);
    let minor = result(&d);
    let mut d = make();
    play(&mut d, &p, chord_of(&[40, 47, 52, 56, 59, 64]), 1.5);
    let major = result(&d);
    println!("Em: {}\nE: {}", describe(&minor), describe(&major));
    assert!(minor.known && minor.root_pc == E && minor.quality == Quality::Minor);
    assert!(major.known && major.root_pc == E && major.quality == Quality::Major);
    assert_eq!(chord_name(&major, 0), "E");
}

#[test]
fn a_single_low_e_is_a_note_and_its_third_harmonic_no_fifth() {
    let mut d = make();
    let mut e2 = Str::new(40, 0.35);
    play(&mut d, &params(&[]), move || e2.next(), 1.5);
    let r = result(&d);
    println!("E2: {}", describe(&r));
    assert!(r.known && r.root_pc == E && r.quality == Quality::Single);
    assert!(r.chroma[B] < 0.25);
}

#[test]
fn a_bass_that_is_not_the_root_makes_a_slash_chord() {
    let p = params(&[]);
    let mut plain = make();
    play(&mut plain, &p, chord_of(&[48, 52, 55, 60, 64]), 1.5);
    let mut slash = make();
    play(&mut slash, &p, chord_of(&[40, 48, 52, 55, 60]), 1.5);
    let (a, b) = (result(&plain), result(&slash));
    println!("C: {}\nC/E: {}", describe(&a), describe(&b));
    assert_eq!(chord_name(&a, 0), "C");
    assert_eq!(chord_name(&b, 0), "C/E");
}

#[test]
fn broadband_noise_names_no_chord() {
    let mut named = 0;
    let mut worst = 0.0f32;
    for seed in 1..=6 {
        let mut d = make();
        let mut rng = Lcg48::new(seed * 977);
        play(&mut d, &params(&[]), || rng.next_float() * 0.4 - 0.2, 1.5);
        let r = result(&d);
        named += usize::from(!chord_name(&r, 0).is_empty());
        worst = worst.max(r.explained);
    }
    println!("{named} of 6 named; the best explained {worst:.2}");
    assert_eq!(named, 0);
}

#[test]
fn a_chord_that_stops_stops_being_shown() {
    let p = params(&[]);
    let mut d = make();
    play(&mut d, &p, chord_of(&[40, 47, 52, 55, 59, 64]), 1.5);
    let before = chord_name(&result(&d), 0);
    play(&mut d, &p, || 0.0, 0.5);
    let after = chord_name(&result(&d), 0);
    println!("before the silence {before:?}, after {after:?}");
    assert!(!before.is_empty() && after.is_empty());
}

#[test]
fn a_capo_names_the_shape_being_fingered() {
    let mut sounding = make();
    play(
        &mut sounding,
        &params(&[]),
        chord_of(&[51, 55, 58, 63]),
        1.5,
    );
    let p3 = params(&[(chord::CAPO, 3.0)]);
    let mut capoed = make();
    play(&mut capoed, &p3, chord_of(&[51, 55, 58, 63]), 1.5);
    let (a, b) = (
        chord_name(&result(&sounding), 0),
        chord_name(&result(&capoed), 3),
    );
    println!("no capo {a}, capo 3 {b}");
    assert!(a.starts_with("D#") && b.starts_with('C'));
}

#[test]
fn nothing_is_shown_before_steady_has_elapsed() {
    let p = params(&[(chord::STEADY, 600.0)]);
    let mut d = make();
    let mut emaj = chord_of(&[40, 47, 52, 56, 59, 64]);
    play(&mut d, &p, &mut emaj, 0.35);
    let early = chord_name(&result(&d), 0);
    play(&mut d, &p, &mut emaj, 1.2);
    let late = chord_name(&result(&d), 0);
    println!("at 0.35 s {early:?}, at 1.55 s {late:?}");
    assert!(early.is_empty() && late == "E");
}

#[test]
fn the_audio_comes_out_as_it_went_in() {
    let mut d = open(&rust_bundle(), "chord");
    let mut rng = Lcg48::new(5);
    let mut worst = 0.0f32;
    for _ in 0..(0.3 * SR) as usize / BLOCK {
        let sent: Vec<f32> = (0..BLOCK).map(|_| rng.next_float() * 0.8 - 0.4).collect();
        let o = d
            .run(&Input {
                main: &[sent.clone(), sent.clone()],
                sidechains: &[],
                params: &[],
                notes: &[],
                midi: &[],
            })
            .main;
        for (a, b) in o[0].iter().zip(&sent) {
            worst = worst.max((a - b).abs());
        }
    }
    println!("worst difference {worst}");
    assert_eq!(worst, 0.0);
}

#[test]
fn the_vocabulary_has_twelve_shapes_and_the_power_chord_is_two_notes() {
    let fifth = zonus_devices::chord::detector::chord_tones(0, Quality::Fifth);
    let shapes = Quality::ALL
        .iter()
        .filter(|q| !matches!(q, Quality::None | Quality::Single))
        .count();
    println!(
        "{shapes} shapes; C5 is {:?}",
        fifth.iter().filter(|&&t| t).count()
    );
    assert_eq!(shapes, 12);
    assert_eq!(fifth.iter().filter(|&&t| t).count(), 2);
    assert_eq!(chord::DEF.name, "Chord Analyser");
}
