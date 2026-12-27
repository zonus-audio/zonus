//! FM Six 2, phase D: the arpeggiator inside the instrument, played through the Rust bundle, free
//! running and on the host's grid, with its lane's accent reaching the matrix.

use crate::fm_features::{Key, frequency, key, rms, run};
use crate::null::{BLOCK, apply, open, rust_bundle};

const SECOND: usize = 48_000;

/// Renders `patch` with `keys`, the host at 120 BPM and its timeline from `position` (running) or
/// none.
fn play(
    patch: &[(&'static str, f64)],
    keys: &[Key],
    position: Option<f64>,
    total: usize,
) -> Vec<f32> {
    let lib = rust_bundle();
    let mut fm = open(&lib, "fmsix");
    apply(&mut fm, &patch.to_vec());
    fm.set_tempo(120.0);
    if let Some(p) = position {
        fm.set_transport(p, true);
    }
    run(&mut fm, keys, &[], &[], total).0
}

/// Where each note of the figure begins: the first loud 5 ms window after a quiet one.
fn onsets(x: &[f32]) -> Vec<usize> {
    const W: usize = 240;
    let r: Vec<f64> = x.chunks(W).map(rms).collect();
    let top = r.iter().cloned().fold(0.0, f64::max);
    let mut out = Vec::new();
    for i in 0..r.len() {
        if r[i] > 0.3 * top && (i == 0 || r[i - 1] <= 0.3 * top) {
            out.push(i * W);
        }
    }
    out
}

fn chord() -> Vec<Key> {
    [60, 64, 67].map(|n| key(0, SECOND * 2, n, 100)).to_vec()
}

const ARP: [(&str, f64); 1] = [("arpon", 1.0)];

#[test]
fn the_arpeggiator_plays_the_chord_as_eighths_upwards() {
    let x = play(&ARP, &chord(), None, SECOND);
    let on = onsets(&x);
    println!("onsets {on:?}");
    assert_eq!(on.len(), 4, "four eighths in a second at 120");
    for w in on.windows(2) {
        assert!(
            (w[1] - w[0]).abs_diff(12000) <= 240,
            "a quarter second apart"
        );
    }
    let pitches: Vec<f64> = on
        .iter()
        .take(4)
        .map(|o| frequency(&x, o + 480, o + 5000))
        .collect();
    println!("pitches {pitches:?}");
    for (f, n) in pitches.iter().zip([60, 64, 67, 60]) {
        let want = 440.0 * 2.0f64.powf(f64::from(n - 69) / 12.0);
        assert!((f / want - 1.0).abs() < 0.01, "{f} for note {n}");
    }
}

#[test]
fn on_a_running_transport_the_steps_fall_on_the_songs_grid() {
    // At beat 10.25 the next eighth is a quarter beat (6000 frames) away.
    let x = play(&ARP, &chord(), Some(10.25), SECOND);
    // The step in progress sounds at once (C), the next begins on the grid at beat 10.5 (E): its
    // pitch changes there, a quarter beat in. The first step's gate runs into it, so no gap shows.
    let hz = |from: usize| frequency(&x, from, from + 4000);
    let (first, second) = (hz(500), hz(6500));
    println!("{first:.1} Hz then {second:.1} Hz");
    assert!((first / 261.63 - 1.0).abs() < 0.01 && (second / 329.63 - 1.0).abs() < 0.01);
    let on = onsets(&x);
    println!("onsets {on:?}");
    assert!(
        on.iter().any(|o| o.abs_diff(18000) <= 240),
        "beat 11 after a gap"
    );
}

#[test]
fn off_it_plays_the_keys_as_they_are() {
    let x = play(&[], &[key(0, SECOND * 2, 60, 100)], None, SECOND);
    assert_eq!(onsets(&x).len(), 1, "one key held, no figure");
}

#[test]
fn all_notes_off_ends_the_arpeggio_when_the_transport_halts() {
    let lib = rust_bundle();
    let mut fm = open(&lib, "fmsix");
    apply(&mut fm, &vec![("arpon", 1.0), ("arphold", 1.0)]);
    fm.set_tempo(120.0);
    fm.set_transport(0.0, true);
    let halt = SECOND.div_ceil(BLOCK) * BLOCK;
    let (playing, _) = run(&mut fm, &[], &[(0, [0x90, 60, 100])], &[], halt);
    assert!(rms(&playing) > 1e-3);

    fm.set_transport(halt as f64 * 2.0 / SECOND as f64, false);
    let (paused, _) = run(
        &mut fm,
        &[],
        &[(0, [0xb0, 64, 0]), (0, [0xb0, 123, 0])],
        &[],
        SECOND * 3,
    );
    assert!(rms(&paused[SECOND * 2..]) < 1e-5, "the held arp must end");
}

#[test]
fn the_lanes_accent_drives_the_matrix() {
    // Two lane steps, the first at level 0 and the second at 1; Arp Accent to Amp at full doubles the
    // second's level.
    let patch: [(&'static str, f64); 7] = [
        ("arpon", 1.0),
        ("arplane", 2.0),
        ("arpst1level", 0.0),
        ("arpst2level", 1.0),
        ("mm1src", 15.0),
        ("mm1dst", 19.0),
        ("mm1amt", 1.0),
    ];
    let x = play(&patch, &[key(0, SECOND * 2, 60, 100)], None, SECOND);
    let on = onsets(&x);
    let level = |o: usize| rms(&x[o + 480..o + 4800]);
    let db = 20.0 * (level(on[1]) / level(on[0])).log10();
    println!("the accented step is {db:.2} dB over the plain one");
    assert!((db - 6.02).abs() < 0.3);
}
