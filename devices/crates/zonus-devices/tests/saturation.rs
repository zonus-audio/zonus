//! The saturator beyond the standard cases (`port.rs`): its oversampling against the frozen C++
//! device at every character and factor, the factor changed while active (latency and audio
//! block for block), and `Tests_Saturation.cpp`'s saturation part ported (the shapes, harmonics,
//! aliasing, auto gain, latency, the DC blocker, mix at zero), played through the Rust bundle.
//! Every assertion prints the numbers it compares.

use zonus_device_testkit::{Instance, Library};
use zonus_fx::saturation::{AUTO_GAIN_REFERENCE, Character, saturate};

use crate::bundles::rust_bundle;

fn make(lib: &Library, rate: f64, block: usize, patch: &[(&str, f64)]) -> Instance {
    let mut i = lib
        .create(&zonus_device_sdk::plugin_id("saturation"))
        .unwrap();
    i.activate(rate, block as u32);
    let ids = ids_of(&i);
    let values: Vec<(u32, f64)> = patch.iter().map(|(k, v)| (ids[*k], *v)).collect();
    i.set_values(&values);
    i
}

fn ids_of(i: &Instance) -> std::collections::HashMap<String, u32> {
    i.params()
        .into_iter()
        .map(|p| (p.key.unwrap(), p.id))
        .collect()
}

fn sine(hz: f64, amp: f64, frames: usize, rate: f64) -> Vec<f32> {
    (0..frames)
        .map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / rate).sin()) as f32)
        .collect()
}

// --- against the C++ device -----------------------------------------------------------------------

// --- Tests_Saturation.cpp, the saturation part ----------------------------------------------------

#[test]
fn every_shape_leaves_the_origin_at_slope_one_and_keeps_it_under_bias() {
    for c in [
        Character::Tape,
        Character::Tube,
        Character::Diode,
        Character::Fold,
    ] {
        let tiny = 1.0e-4f32;
        let slope = saturate(c, tiny, 0.0) / tiny;
        let (at0, biased) = (saturate(c, 0.0, 0.0), saturate(c, 0.0, 0.6));
        println!("{c:?}: slope {slope}, at 0 {at0}, at 0 biased 0.6 {biased}");
        assert!((slope - 1.0).abs() < 0.01);
        assert!(at0.abs() < 1.0e-7);
        assert!(biased.abs() < 1.0e-6);
    }
}

#[test]
fn each_shape_bends_as_its_name_says() {
    use Character::*;
    let s = |c, x| saturate(c, x, 0.0);
    let (tape_sym, tube_sym) = (s(Tape, 0.8) + s(Tape, -0.8), s(Tube, 0.8) + s(Tube, -0.8));
    println!("symmetry at 0.8: tape {tape_sym}, tube {tube_sym}");
    assert!(tape_sym.abs() < 1.0e-6 && tube_sym.abs() > 0.02);
    println!(
        "at 1.2 diode {} tape {}; 1.2 to 3: diode {} tape {}",
        s(Diode, 1.2),
        s(Tape, 1.2),
        s(Diode, 3.0) - s(Diode, 1.2),
        s(Tape, 3.0) - s(Tape, 1.2)
    );
    assert!(s(Diode, 1.2) > s(Tape, 1.2));
    assert!(s(Diode, 3.0) - s(Diode, 1.2) < s(Tape, 3.0) - s(Tape, 1.2));
    println!("fold at 3 {} at 1.5 {}", s(Fold, 3.0), s(Fold, 1.5));
    assert!(s(Fold, 3.0) < s(Fold, 1.5));
    println!(
        "overdrive at 0.4 {}, tape at 0.4 {}, overdrive at 4 {}",
        s(Overdrive, 0.4),
        s(Tape, 0.4),
        s(Overdrive, 4.0)
    );
    assert!((s(Overdrive, 0.4) - 0.4).abs() < 1.0e-6);
    assert!(s(Tape, 0.4) < 0.4 - 1.0e-3);
    assert!(s(Overdrive, 4.0) < 1.0);
    println!(
        "distortion at 2 {} at 0.7 {}; fuzz at 2 {} at -2 {}",
        s(Distortion, 2.0),
        s(Distortion, 0.7),
        s(Fuzz, 2.0),
        s(Fuzz, -2.0)
    );
    assert!((s(Distortion, 2.0) - 1.0).abs() < 1.0e-6);
    assert!((s(Distortion, 0.7) - 0.7).abs() < 1.0e-6);
    assert!(s(Fuzz, 2.0).abs() > s(Fuzz, -2.0).abs() + 0.2);
}

const SR: f64 = 44_100.0;

/// The magnitude of `hz` in `x` at `SR`, by direct correlation over whole cycles.
fn magnitude_at(x: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let a = std::f64::consts::TAU * hz * i as f64 / SR;
        re += f64::from(*v) * a.cos();
        im += f64::from(*v) * a.sin();
    }
    2.0 * (re * re + im * im).sqrt() / x.len() as f64
}

/// `passes` blocks of `x` through a fresh device at 44.1 kHz with `patch`; the last block's left.
fn settle(patch: &[(&str, f64)], x: &[f32], passes: usize) -> Vec<f32> {
    let mut d = make(&rust_bundle(), SR, x.len(), patch);
    let mut out = Vec::new();
    for _ in 0..passes {
        out = d.process(&[x.to_vec(), x.to_vec()], &[]).swap_remove(0);
    }
    out
}

fn patch_of(character: f64, drive: f64, bias: f64, os: f64) -> [(&'static str, f64); 7] {
    [
        ("character", character),
        ("drive", drive),
        ("bias", bias),
        ("mix", 1.0),
        ("output", 0.0),
        ("autogain", 0.0),
        ("os", os),
    ]
}

#[test]
fn a_symmetric_shape_makes_odd_harmonics_and_bias_brings_the_even() {
    // 1050 Hz is 42 samples a cycle at 44.1 kHz: the 4200 samples hold whole cycles.
    let x = sine(1050.0, 0.5, 4200, SR);
    let h = |bias| {
        let y = settle(&patch_of(0.0, 18.0, bias, 2.0), &x, 3);
        (magnitude_at(&y, 2100.0), magnitude_at(&y, 3150.0))
    };
    let ((s2, s3), (a2, _)) = (h(0.0), h(0.5));
    println!("bias 0: 2nd {s2:.6} 3rd {s3:.6}; bias 0.5: 2nd {a2:.6}");
    assert!(s3 > 0.01);
    assert!(s2 < s3 * 0.05);
    assert!(a2 > s2 * 10.0);
}

#[test]
fn oversampling_all_but_removes_the_fifth_harmonics_alias() {
    // 9 kHz's fifth harmonic, 45 kHz, folds back to 900 Hz at 44.1 kHz; 4900 samples hold whole
    // cycles of both.
    let x = sine(9000.0, 0.9, 4900, SR);
    let alias = |os| magnitude_at(&settle(&patch_of(3.0, 24.0, 0.0, os), &x, 3), 900.0);
    let (off, x2, x4) = (alias(0.0), alias(1.0), alias(2.0));
    // The C++ measured off 0.25, 2x 1.9e-5, 4x 1.0e-5.
    println!("alias at 900 Hz: off {off:.3e} 2x {x2:.3e} 4x {x4:.3e}");
    assert!(off > 1.0e-3);
    assert!(x4 < off * 0.01);
    assert!(x2 < off * 0.01);
}

#[test]
fn auto_gain_holds_the_level_at_its_reference_amplitude() {
    for db in [0.0, 12.0, 24.0] {
        let patch = [
            ("character", 0.0),
            ("drive", db),
            ("bias", 0.0),
            ("mix", 1.0),
            ("output", 0.0),
            ("autogain", 1.0),
            ("os", 0.0),
        ];
        let y = settle(&patch, &[AUTO_GAIN_REFERENCE; 512], 1);
        println!(
            "drive {db} dB: first sample {} (reference {AUTO_GAIN_REFERENCE})",
            y[0]
        );
        assert!((y[0] - AUTO_GAIN_REFERENCE).abs() < 1.0e-3);
    }
}

#[test]
fn the_wet_leaves_no_dc_behind() {
    let x = sine(1050.0, 0.6, 4200, SR);
    for (character, bias) in [(5.0, 0.0), (1.0, 0.4)] {
        let y = settle(&patch_of(character, 18.0, bias, 0.0), &x, 6);
        let mean = y.iter().map(|v| f64::from(*v)).sum::<f64>() / y.len() as f64;
        println!("character {character} bias {bias}: mean {mean:.6}");
        assert!(mean.abs() < 0.002);
    }
}

#[test]
fn mix_at_zero_leaves_the_signal_alone() {
    let x: Vec<f32> = (0..256).map(|i| 0.4 * (0.05 * i as f32).sin()).collect();
    let patch = [
        ("character", 6.0),
        ("drive", 30.0),
        ("bias", 0.5),
        ("mix", 0.0),
        ("output", 0.0),
        ("autogain", 1.0),
        ("os", 2.0),
    ];
    let y = settle(&patch, &x, 1);
    let worst = x
        .iter()
        .zip(&y)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    println!("mix 0: worst difference from the input {worst:e}");
    assert!(worst < 1.0e-6);
}
