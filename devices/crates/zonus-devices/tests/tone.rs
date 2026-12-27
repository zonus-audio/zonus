//! Wave 2f: the tone generator's C++ tests (`Tests_Tone.cpp`) through the Rust bundle, and its
//! noises, random in both, held to the C++ device by their level. The sine and the square are
//! bit-identical to the frozen C++ in every null case (`port.rs`). The C++ suite reads
//! `currentHz` off the device; a test instance has no metering, so the sweep's window is read from
//! the output's zero crossings instead.

use zonus_device_testkit::Instance;
use zonus_devices::pitch_tracker::note_name;
use zonus_devices::tone::{
    self, HARMONIC_CEILING_HZ, MAX_HZ, MIN_HZ, Wave, harmonic_hint, peak_headroom_db, sweep_bounds,
    sweep_hz, will_clip,
};

use crate::null::{RATE, rust_bundle};
use crate::time::{Patch, make, presets, through};

fn render(d: &mut Instance, seconds: f64) -> [Vec<f32>; 2] {
    // The input is ignored; ones prove it.
    through(d, &vec![1.0; (seconds * RATE) as usize])
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn settings(over: &[(&'static str, f64)]) -> Patch {
    over.to_vec()
}

#[test]
fn the_sweep_is_geometric_and_folds() {
    let at = |phase| sweep_hz(100.0, 400.0, phase);
    println!(
        "0: {}  0.5: {}  1: {}  2: {}",
        at(0.0),
        at(0.5),
        at(1.0),
        at(2.0)
    );
    assert!(
        (at(0.0) - 100.0).abs() < 0.01,
        "a sweep starts at the bottom"
    );
    assert!((at(1.0) - 400.0).abs() < 0.01, "it reaches the top halfway");
    assert!((at(2.0) - 100.0).abs() < 0.01, "and comes back down");
    assert!((at(0.5) - 200.0).abs() < 0.5, "halfway is an octave up");
    assert!(at(0.5) < 240.0, "which a linear sweep would fail");
}

#[test]
fn the_sweep_window() {
    let (lo, hi) = sweep_bounds(110.0, 1.0);
    println!("110 Hz, one octave: {lo} .. {hi}");
    assert!((lo - 55.0).abs() < 0.1 && (hi - 220.0).abs() < 0.1);
    let (lo, hi) = sweep_bounds(25.0, 4.0);
    println!("25 Hz, four octaves: {lo} .. {hi}");
    assert!(lo >= MIN_HZ - 0.01 && hi <= MAX_HZ + 0.01);
    assert!(hi > lo, "never collapses to nothing");
}

#[test]
fn level_means_one_thing_across_every_waveform() {
    let lib = rust_bundle();
    let mut reference = 0.0;
    for w in 0..4 {
        let patch = settings(&[
            ("freq", 220.0),
            ("level", -12.0),
            ("on", 1.0),
            ("sweep", 0.0),
            ("wave", f64::from(w)),
        ]);
        // The pink noise differs in every run, and over 2 s its RMS strays far enough (0.19 dB, one
        // standard deviation) to miss the limit now and then: it is measured over a longer time.
        let seconds = if w == 3 { 8.0 } else { 2.0 };
        let out = render(&mut make(&lib, "tone", &patch), seconds);
        let r = rms(&out[0][(0.5 * RATE) as usize..]);
        if w == 0 {
            reference = r;
        } else {
            let db = 20.0 * (r / reference).log10();
            println!("waveform {w}: {db:+.3} dB from the sine");
            assert!(db.abs() < 0.6, "waveform {w} carries the sine's RMS");
        }
    }
    let expected = 10f64.powf(-12.0 / 20.0) / 2f64.sqrt();
    let off = 20.0 * (reference / expected).log10();
    println!("the sine's RMS {reference:.5}, expected {expected:.5} ({off:+.3} dB)");
    assert!(off.abs() < 0.2);
}

#[test]
fn the_headroom_warning_is_measured_not_guessed() {
    let patch = settings(&[("level", 0.0), ("on", 1.0), ("wave", 3.0)]);
    let out = render(&mut make(&rust_bundle(), "tone", &patch), 8.0);
    let from = (0.5 * RATE) as usize;
    let peak = out[0][from..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let crest = f64::from(peak) / rms(&out[0][from..]);
    println!(
        "pink crest {crest:.2}; headroom sine {} dB, pink {} dB",
        peak_headroom_db(Wave::Sine),
        peak_headroom_db(Wave::Pink)
    );
    assert!(crest > 3.6 && crest < 5.4);
    assert!(peak_headroom_db(Wave::Sine).abs() < 0.01);
    assert!(peak_headroom_db(Wave::Pink) < -8.0);
}

#[test]
fn naming_what_you_found() {
    let cases = [
        (110.0, "A2", Some(0)),
        (440.0, "A4", Some(0)),
        (82.41, "E2", None),
    ];
    for (hz, name, cents) in cases {
        let (n, c) = note_name(hz, 440.0);
        println!("{hz} Hz: {n} {c:+} ct");
        assert_eq!(n, name);
        if let Some(cents) = cents {
            assert_eq!(c, cents);
        }
    }
    let (_, c) = note_name(113.0, 440.0);
    println!("113 Hz: {c:+} ct");
    assert!(c > 30 && c < 60, "between notes it says how far sharp");
}

#[test]
fn which_string_is_doing_this() {
    let hint = |hz| harmonic_hint(hz).unwrap_or_default();
    println!(
        "110: {:?}  220: {:?}  5000: {:?}",
        hint(110.0),
        hint(220.0),
        hint(5000.0)
    );
    assert!(hint(110.0).contains("A2"));
    assert!(hint(220.0).contains("A2") && hint(220.0).contains('2'));
    assert!(harmonic_hint(5000.0).is_none());
    let (mut hits, mut tried) = (0, 0);
    let top = 1200.0 * (HARMONIC_CEILING_HZ / MIN_HZ).log2();
    let mut cents = 0.0f32;
    while cents < top {
        tried += 1;
        if harmonic_hint(MIN_HZ * 2.0f32.powf(cents / 1200.0)).is_some() {
            hits += 1;
        }
        cents += 5.0;
    }
    let coverage = f64::from(hits) / f64::from(tried.max(1));
    println!(
        "the hint covers {:.1}% of the searched range",
        coverage * 100.0
    );
    assert!(coverage > 0.05 && coverage < 0.45);
}

#[test]
fn it_generates_and_it_replaces() {
    let patch = settings(&[
        ("freq", 110.0),
        ("level", -6.0),
        ("on", 1.0),
        ("sweep", 0.0),
        ("wave", 0.0),
    ]);
    let out = render(&mut make(&rust_bundle(), "tone", &patch), 1.0);
    let from = (0.2 * RATE) as usize;
    let crossings = (from + 1..out[0].len())
        .filter(|&i| (out[0][i - 1] < 0.0) != (out[0][i] < 0.0))
        .count();
    let per_second = crossings as f64 / 0.8;
    println!("{per_second:.1} zero crossings a second");
    assert!((per_second - 220.0).abs() < 3.0);
    assert!(out[0] == out[1], "both channels carry the same signal");

    let silent = settings(&[("level", -60.0), ("on", 0.0), ("wave", 0.0)]);
    let out = render(&mut make(&rust_bundle(), "tone", &silent), 0.05);
    let loudest = out[0].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    println!("ones in, {loudest} out");
    assert!(loudest < 1.0e-4, "whatever was on the track is gone");
}

#[test]
fn nothing_steps() {
    let patch = settings(&[
        ("freq", 100.0),
        ("level", 0.0),
        ("on", 1.0),
        ("sweep", 1.0),
        ("span", 1.0),
        ("rate", 0.5),
        ("wave", 0.0),
    ]);
    let out = render(&mut make(&rust_bundle(), "tone", &patch), 3.0);
    let biggest = out[0]
        .windows(2)
        .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    println!("first sample {}, biggest step {biggest:.4}", out[0][0]);
    assert!(out[0][0].abs() < 0.01, "it fades in");
    assert!(biggest < 0.05, "the phase is continuous across the sweep");
}

#[test]
fn the_sweep_moves_and_stays_in_its_window() {
    let patch = settings(&[
        ("freq", 110.0),
        ("level", -12.0),
        ("on", 1.0),
        ("sweep", 1.0),
        ("span", 1.0),
        ("rate", 1.0),
        ("wave", 0.0),
    ]);
    let out = render(&mut make(&rust_bundle(), "tone", &patch), 2.0);
    // A half period from each pair of zero crossings past the fade-in.
    let from = (0.1 * RATE) as usize;
    let ups: Vec<usize> = (from + 1..out[0].len())
        .filter(|&i| out[0][i - 1] < 0.0 && out[0][i] >= 0.0)
        .collect();
    let hz: Vec<f64> = ups
        .windows(2)
        .map(|w| RATE / (w[1] - w[0]) as f64)
        .collect();
    let (lowest, highest) = hz
        .iter()
        .fold((f64::MAX, 0.0f64), |(l, h), &f| (l.min(f), h.max(f)));
    println!("the sweep heard from {lowest:.1} to {highest:.1} Hz");
    assert!(highest / lowest > 3.0, "it covers two octaves");
    assert!(
        lowest > 54.0 && highest < 221.0,
        "and never leaves 55..220 Hz"
    );
    let noise: Vec<f64> = vec![0.0, 0.0, 3.0, 0.0, 1.0, 1.0, 8.0];
    assert!(!Wave::of(&noise).periodic() && !tone::sweeping(&noise));
}

#[test]
fn every_factory_preset_stays_inside_its_headroom() {
    let bank = presets(&tone::DEF);
    println!("{} presets", bank.len());
    assert!(bank.len() >= 10);
    for (name, patch) in bank {
        let mut p: Vec<f64> = tone::DEF.params.iter().map(|s| s.default).collect();
        for (k, v) in patch {
            let i = tone::DEF.params.iter().position(|s| s.key == k).unwrap();
            p[i] = v;
        }
        assert!(!will_clip(&p), "preset {name} clips");
    }
}
