//! FM Six 2, phase F: the custom algorithm, the morph, MPE and the tuning, through the Rust bundle.

use crate::fm_features::{frequency, key, render, rms, tone_at};

const SECOND: usize = 48_000;

fn play(patch: &[(&str, f64)], midi: &[(usize, [u8; 3])], total: usize) -> Vec<f32> {
    render(patch, &[], midi, total).0
}

fn held(note: i16) -> Vec<crate::fm_features::Key> {
    vec![key(0, SECOND, note, 100)]
}

/// Algorithm 1 written out as a custom one: 2 on 1, 3 a carrier with 4 on it, 5 on 4, 6 on 5.
const ALGO1: [(&str, f64); 6] = [
    ("cm12", 1.0),
    ("cm34", 1.0),
    ("cm45", 1.0),
    ("cm56", 1.0),
    ("co1", 1.0),
    ("co3", 1.0),
];

const LEVELS: [(&str, f64); 5] = [
    ("op2level", 80.0),
    ("op3level", 90.0),
    ("op4level", 70.0),
    ("op5level", 60.0),
    ("op6level", 50.0),
];

#[test]
fn a_custom_algorithm_written_as_algorithm_one_is_algorithm_one() {
    let fixed = render(&LEVELS, &held(57), &[], SECOND / 2).0;
    let custom: Vec<(&str, f64)> = LEVELS
        .iter()
        .chain(ALGO1.iter())
        .chain([("algomode", 1.0)].iter())
        .copied()
        .collect();
    let mine = render(&custom, &held(57), &[], SECOND / 2).0;
    assert_eq!(fixed, mine);
}

#[test]
fn a_custom_algorithm_lets_operator_one_modulate_operator_two() {
    // No fixed algorithm has 1 modulating 2: here 2 is the carrier and 1 brightens it.
    let base = [
        ("algomode", 1.0),
        ("co1", 0.0),
        ("co2", 1.0),
        ("op2level", 99.0),
    ];
    let plain = render(&base, &held(57), &[], SECOND / 2).0;
    let with: Vec<(&str, f64)> = base.iter().copied().chain([("cm21", 1.0)]).collect();
    let bright = render(&with, &held(57), &[], SECOND / 2).0;
    let second = |x: &[f32]| tone_at(&x[4800..24000], 440.0);
    println!(
        "2nd harmonic {:.5} plain, {:.5} with 1 on 2",
        second(&plain),
        second(&bright)
    );
    assert!(second(&plain) < 1e-3 && second(&bright) > 0.02);
}

#[test]
fn the_morph_draws_between_the_patch_and_its_corners() {
    // Corner B has operator 1 silent: at X 1 the sound is gone, at X 0.5 the level is between.
    let at = |x: f64| {
        rms(&render(
            &[("morphbop1level", 0.0), ("morphx", x)],
            &held(69),
            &[],
            SECOND / 2,
        )
        .0[4800..])
    };
    let (a, half, b) = (at(0.0), at(0.5), at(1.0));
    println!("level at X 0 {a:.4}, 0.5 {half:.4}, 1 {b:.6}");
    assert!(b < 1e-4 && half > b && half < a);
}

#[test]
fn mpe_bends_only_the_note_on_its_channel() {
    // Notes on channels 2 and 3; channel 2 bends up the whole range (12 semitones here).
    let midi = [
        (0, [0x91, 57, 100]),
        (0, [0x92, 64, 100]),
        (0, [0xE1, 0x7F, 0x7F]),
    ];
    let patch = [("mpe", 1.0), ("mpebend", 12.0)];
    let bent = play(&patch, &midi[..2], SECOND / 2);
    let both = play(&patch, &midi, SECOND / 2);
    let at = |x: &[f32], hz: f64| tone_at(&x[4800..24000], hz);
    println!(
        "A3 {:.4} -> {:.4}, A4 {:.4} -> {:.4}, E4 {:.4} -> {:.4}",
        at(&bent, 220.0),
        at(&both, 220.0),
        at(&bent, 440.0),
        at(&both, 440.0),
        at(&bent, 329.63),
        at(&both, 329.63)
    );
    assert!(
        at(&both, 220.0) < 0.1 * at(&bent, 220.0),
        "channel 2's note left 220 Hz"
    );
    assert!(at(&both, 440.0) > 0.1, "for 440 Hz, an octave up");
    assert!(
        (at(&both, 329.63) / at(&bent, 329.63) - 1.0).abs() < 0.05,
        "channel 3's stayed"
    );
}

#[test]
fn without_a_tuning_master_the_tuning_is_equal() {
    let x = render(&[("tuning", 1.0)], &held(69), &[], SECOND / 2).0;
    let f = frequency(&x, 4800, 24000);
    println!("{f:.2} Hz");
    assert!((f - 440.0).abs() < 0.1);
}
