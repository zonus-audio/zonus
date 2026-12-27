//! FM Six 2, phase B: the modulation matrix, the modulation envelopes and the macros, played through
//! the Rust bundle against analytic expectations. A patch without routes is held to C++ by `null.rs`.

use crate::fm_features::{Key, frequency, key, render, rms};

const A440: i16 = 69;
const SECOND: usize = 48_000;

fn held_a() -> Vec<Key> {
    vec![key(0, SECOND * 2, A440, 100)]
}

/// Slot `n`'s four parameters (source, via, destination by their list indices, and amount).
fn slot(n: usize, src: f64, via: f64, dst: f64, amt: f64) -> [(String, f64); 4] {
    [
        (format!("mm{n}src"), src),
        (format!("mm{n}via"), via),
        (format!("mm{n}dst"), dst),
        (format!("mm{n}amt"), amt),
    ]
}

fn patch(fixed: &[(&str, f64)], slots: &[[(String, f64); 4]]) -> Vec<(String, f64)> {
    fixed
        .iter()
        .map(|(k, v)| (k.to_string(), *v))
        .chain(slots.iter().flatten().cloned())
        .collect()
}

fn play(p: &[(String, f64)], keys: &[Key], midi: &[(usize, [u8; 3])], total: usize) -> Vec<f32> {
    let refs: Vec<(&str, f64)> = p.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    render(&refs, keys, midi, total).0
}

// The list indices (`MOD_SOURCES`, `MOD_DESTS`).
const SRC_LFO1: f64 = 1.0;
const SRC_ENV1: f64 = 3.0;
const SRC_WHEEL: f64 = 7.0;
const SRC_MACRO1: f64 = 10.0;
const DST_PITCH: f64 = 1.0;
const DST_OP1_LEVEL: f64 = 2.0;
const DST_ENV_TIME: f64 = 22.0;
const DST_REVERB: f64 = 29.0;

#[test]
fn a_modulation_envelope_moves_the_pitch_by_its_amount() {
    // An envelope straight to a sustain of 1, to the pitch at full amount: an octave up.
    let p = patch(
        &[("menv1atk", 0.0), ("menv1sus", 1.0)],
        &[slot(1, SRC_ENV1, 0.0, DST_PITCH, 1.0)],
    );
    let x = play(&p, &held_a(), &[], SECOND);
    let f = frequency(&x, 4_800, 24_000);
    println!("{f:.2} Hz, want 880");
    assert!((f - 880.0).abs() < 1.0);
    // Half the amount, half an octave.
    let p = patch(
        &[("menv1atk", 0.0), ("menv1sus", 1.0)],
        &[slot(1, SRC_ENV1, 0.0, DST_PITCH, 0.5)],
    );
    let f = frequency(&play(&p, &held_a(), &[], SECOND), 4_800, 24_000);
    let want = 440.0 * 2.0f64.sqrt();
    println!("{f:.2} Hz, want {want:.2}");
    assert!((f - want).abs() < 1.0);
}

#[test]
fn a_macro_turns_an_operator_down_by_its_amount_in_decibels() {
    // Macro 1 at full, to OP1's level at -0.5: twelve decibels down, a quarter of the amplitude.
    let routed = [slot(1, SRC_MACRO1, 0.0, DST_OP1_LEVEL, -0.5)];
    let loud = play(&patch(&[], &routed), &held_a(), &[], SECOND);
    let quiet = play(&patch(&[("macro1", 1.0)], &routed), &held_a(), &[], SECOND);
    let ratio = rms(&quiet[4_800..40_000]) / rms(&loud[4_800..40_000]);
    let db = 20.0 * ratio.log10();
    println!("{db:.2} dB, want -12");
    assert!((db + 12.0).abs() < 0.3);
}

#[test]
fn an_lfo_via_the_wheel_is_vibrato_only_with_the_wheel_up() {
    // LFO 1 at 4 Hz, to the pitch at a twelfth (one semitone), via the wheel.
    let p = patch(
        &[("lfo1rate", 4.0)],
        &[slot(1, SRC_LFO1, SRC_WHEEL, DST_PITCH, 1.0 / 12.0)],
    );
    let swing = |x: &[f32]| {
        let f: Vec<f64> = (0..60)
            .map(|i| frequency(x, 2_000 + i * 1_200, 3_200 + i * 1_200))
            .collect();
        let (lo, hi) = f
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        hi - lo
    };
    let still = swing(&play(&p, &held_a(), &[], SECOND * 2));
    let moving = swing(&play(&p, &held_a(), &[(0, [0xB0, 1, 127])], SECOND * 2));
    let want = 440.0 * (2.0f64.powf(1.0 / 12.0) - 2.0f64.powf(-1.0 / 12.0));
    println!("wheel down {still:.2} Hz, up {moving:.2} Hz (want {want:.2})");
    assert!(still < 0.5);
    assert!((moving - want).abs() < want * 0.05);
}

#[test]
fn env_time_stretches_a_new_notes_envelopes() {
    // A release of rate 50; a macro at full routed to "Env Time" at a third: three octaves times a
    // third is one, every stage twice as long.
    let fixed = [("op1r4", 50.0)];
    let routed = [slot(1, SRC_MACRO1, 0.0, DST_ENV_TIME, 1.0 / 3.0)];
    let keys = [key(0, 9_600, A440, 100)];
    let tail = |x: &[f32]| {
        let peak = rms(&x[4_800..9_600]);
        x.chunks(240)
            .enumerate()
            .skip(9_600 / 240)
            .find(|(_, w)| rms(w) < peak * 0.1)
            .map_or(x.len(), |(i, _)| i * 240)
            - 9_600
    };
    let plain = tail(&play(&patch(&fixed, &routed), &keys, &[], SECOND * 4));
    let stretched = tail(&play(
        &patch(&[("op1r4", 50.0), ("macro1", 1.0)], &routed),
        &keys,
        &[],
        SECOND * 4,
    ));
    println!("release to -20 dB: {plain} frames, {stretched} with Env Time");
    let ratio = stretched as f64 / plain as f64;
    assert!((ratio - 2.0).abs() < 0.1, "{ratio}");
}

#[test]
fn a_macro_opens_an_effect_whose_mix_is_zero() {
    let routed = [slot(1, SRC_MACRO1, 0.0, DST_REVERB, 0.5)];
    let keys = [key(0, 4_800, A440, 100)];
    let after = |x: &[f32]| rms(&x[24_000..48_000]);
    let dry = after(&play(&patch(&[], &routed), &keys, &[], SECOND));
    let wet = after(&play(
        &patch(&[("macro1", 1.0)], &routed),
        &keys,
        &[],
        SECOND,
    ));
    println!("after the note: {dry:.6} dry, {wet:.6} with the macro up");
    assert!(dry < 1e-6, "the reverb is silent with the macro down");
    assert!(wet > 1e-3, "and rings with it up");
}

/// A host rounds the amount to its step from -1, so its zero arrives as 1e-16; that is no route.
#[test]
fn a_route_at_no_amount_changes_nothing_to_the_bit() {
    let plain = play(&patch(&[], &[]), &held_a(), &[], SECOND / 2);
    let zero = play(
        &patch(
            &[("macro1", 1.0)],
            &[slot(1, SRC_MACRO1, 0.0, DST_PITCH, 0.0)],
        ),
        &held_a(),
        &[],
        SECOND / 2,
    );
    assert_eq!(plain, zero);
}
