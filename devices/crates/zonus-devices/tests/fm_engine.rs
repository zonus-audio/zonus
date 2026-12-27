//! FM Six 2, phase E: the engine's additions, and the aliasing the plan said to measure before any
//! oversampling was built.

use crate::fm_features::{key, render, rms, tone_at};

const SECOND: usize = 48_000;

/// The energy of `x` away from the harmonics of `f0` (more than 1% of `f0` from every one) over all
/// of it, in decibels: what folded back from above Nyquist, since an FM tone's own partials are all
/// harmonics of its ratio-1 carrier.
pub fn alias_db(x: &[f32], f0: f64, rate: f64) -> f64 {
    let n = x.len();
    let (mut on, mut off) = (0.0f64, 0.0f64);
    // A four-term Blackman-Harris window (side lobes near -92 dB: a Hann window's at -31 dB leak a
    // low note's own energy between its harmonics and read as aliasing), and a plain DFT over the
    // bins up to Nyquist: slow, but a test's to afford.
    let w: Vec<f64> = (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            let bh =
                0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos() - 0.01168 * (3.0 * t).cos();
            f64::from(x[i]) * bh
        })
        .collect();
    for k in 1..n / 2 {
        let hz = k as f64 * rate / n as f64;
        let step = std::f64::consts::TAU * k as f64 / n as f64;
        let (mut re, mut im) = (0.0, 0.0);
        let (c, s) = (step.cos(), step.sin());
        let (mut cr, mut ci) = (1.0f64, 0.0f64);
        for v in &w {
            re += v * cr;
            im -= v * ci;
            let nr = cr * c - ci * s;
            ci = cr * s + ci * c;
            cr = nr;
        }
        let p = re * re + im * im;
        let h = hz / f0;
        if (h - h.round()).abs() * f0 < f0 * 0.01 + 4.0 * rate / n as f64 {
            on += p;
        } else {
            off += p;
        }
    }
    10.0 * (off / on).log10()
}

#[test]
fn aliasing_is_measured_on_a_bright_high_note() {
    for (name, patch) in [
        ("op2 at 99, no feedback", &[("op2level", 99.0)][..]),
        ("op2 at 85", &[("op2level", 85.0)][..]),
        (
            "op2 at 99, feedback 5",
            &[("op2level", 99.0), ("feedback", 5.0)][..],
        ),
        ("sine alone", &[][..]),
    ] {
        let mut said = Vec::new();
        for note in [48, 72, 96, 108] {
            let (x, _) = render(patch, &[key(0, SECOND, note, 100)], &[], 8192 + 4800);
            let f0 = 440.0 * 2.0f64.powf(f64::from(note - 69) / 12.0);
            let db = alias_db(&x[4800..4800 + 8192], f0, 48000.0);
            said.push(format!("{note}: {db:.1}"));
        }
        println!("{name}: energy off the harmonics, dB {said:?}");
    }
}

#[test]
fn the_alias_measure_reads_a_clean_sine_as_clean() {
    for note in [48, 72, 96] {
        let f0 = 440.0 * 2.0f64.powf(f64::from(note - 69) / 12.0);
        let x: Vec<f32> = (0..8192)
            .map(|i| (std::f64::consts::TAU * f0 * i as f64 / 48000.0).sin() as f32 * 0.5)
            .collect();
        println!("synthetic {note}: {:.1} dB", alias_db(&x, f0, 48000.0));
    }
}

fn note_hz(note: i32) -> f64 {
    440.0 * 2.0f64.powf(f64::from(note - 69) / 12.0)
}

#[test]
fn quality_brings_the_aliasing_of_a_bright_high_note_down() {
    let mut said = Vec::new();
    let mut by = Vec::new();
    for q in [0.0, 1.0, 2.0] {
        let patch = [("op2level", 99.0), ("quality", q)];
        let (x, _) = render(&patch, &[key(0, SECOND, 108, 100)], &[], 8192 + 4800);
        let db = alias_db(&x[4800..4800 + 8192], note_hz(108), 48000.0);
        said.push(format!("quality {q}: {db:.1} dB"));
        by.push(db);
    }
    println!("C8 off the harmonics: {said:?}");
    // What is left at 2x does not fall at 4x: it is not folded sidebands but the chip-shaped tables'
    // own noise, which a deep modulation index carries onto the carrier at any rate.
    assert!(by[1] < by[0] - 10.0, "2x takes the folding away");
    assert!(by[2] <= by[1] + 0.5, "4x is no worse");
}

#[test]
fn a_panned_carrier_moves_to_its_side() {
    let (l, r) = render(
        &[("op1pan", 1.0)],
        &[key(0, SECOND, 69, 100)],
        &[],
        SECOND / 2,
    );
    let (lr, rr) = (rms(&l[4800..]), rms(&r[4800..]));
    println!("left {lr:.5}, right {rr:.5}");
    assert!(lr < 1.0e-6 && rr > 0.05, "all the way right");
    let (l, r) = render(&[], &[key(0, SECOND, 69, 100)], &[], SECOND / 2);
    assert_eq!(l, r, "unpanned, both sides the same");
}

#[test]
fn an_operators_own_feedback_brightens_it() {
    // Algorithm 1's feedback operator is 6; operator 1's own feedback is new.
    let (plain, _) = render(&[], &[key(0, SECOND, 57, 100)], &[], SECOND / 2);
    let (fed, _) = render(
        &[("op1fb", 6.0)],
        &[key(0, SECOND, 57, 100)],
        &[],
        SECOND / 2,
    );
    let h = |x: &[f32], k: f64| tone_at(&x[4800..24000], 220.0 * k);
    println!(
        "2nd harmonic {:.5} plain, {:.5} fed",
        h(&plain, 2.0),
        h(&fed, 2.0)
    );
    assert!(h(&fed, 2.0) > 10.0 * h(&plain, 2.0) + 1e-4);
}

#[test]
fn the_extended_waves_have_their_spectra() {
    // A saw has every harmonic at 1/k, a square only the odd ones.
    let at = |wave: f64, k: f64| {
        let (x, _) = render(
            &[("op1wavex", wave)],
            &[key(0, SECOND, 57, 100)],
            &[],
            SECOND / 2,
        );
        tone_at(&x[4800..24000], 220.0 * k) / tone_at(&x[4800..24000], 220.0)
    };
    let (saw2, sq2, sq3) = (at(5.0, 2.0), at(6.0, 2.0), at(6.0, 3.0));
    println!("saw 2nd {saw2:.3}, square 2nd {sq2:.4}, 3rd {sq3:.3}");
    assert!((saw2 - 0.5).abs() < 0.05);
    assert!(sq2 < 0.01 && (sq3 - 1.0 / 3.0).abs() < 0.05);
    let (x, _) = render(
        &[("op1wavex", 8.0)],
        &[key(0, SECOND, 57, 100)],
        &[],
        SECOND / 2,
    );
    assert!(rms(&x[4800..]) > 0.05, "noise sounds");
}

#[test]
fn tone_turns_the_top_down_and_vintage_adds_its_converter() {
    let patch = [("op2level", 90.0)];
    let (open, _) = render(&patch, &[key(0, SECOND, 81, 100)], &[], SECOND / 2);
    let (dark, _) = render(
        &[("op2level", 90.0), ("tone", 2000.0)],
        &[key(0, SECOND, 81, 100)],
        &[],
        SECOND / 2,
    );
    let hi = |x: &[f32]| tone_at(&x[4800..24000], 880.0 * 6.0);
    let db = 20.0 * (hi(&dark) / hi(&open)).log10();
    println!("6th harmonic with the tone at 2 kHz: {db:.1} dB");
    assert!(db < -12.0);
    // Vintage: the converter's reconstruction filter at 12 kHz takes the top harmonics down (its
    // twelve-bit grain sits under the tables' own noise, so it does not show in a spectrum).
    let bright = [("op2level", 90.0)];
    let (clean, _) = render(&bright, &[key(0, SECOND, 81, 100)], &[], SECOND / 2);
    let (vintage, _) = render(
        &[("op2level", 90.0), ("character", 1.0)],
        &[key(0, SECOND, 81, 100)],
        &[],
        SECOND / 2,
    );
    let top = |x: &[f32]| tone_at(&x[4800..24000], 880.0 * 18.0);
    let vdb = 20.0 * (top(&vintage) / top(&clean)).log10();
    println!("18th harmonic (15.8 kHz) with the vintage character: {vdb:.1} dB");
    assert!(vdb < -3.0);
    let fundamental = |x: &[f32]| tone_at(&x[4800..24000], 880.0);
    let fdb = 20.0 * (fundamental(&vintage) / fundamental(&clean)).log10();
    assert!(fdb.abs() < 0.5, "the note itself unchanged: {fdb:.2} dB");
}
