//! The limiter, dynamic distortion and the multiband: the C++ `Tests_Limiter.cpp`,
//! `Tests_DynamicDistortion.cpp` and `Tests_Multiband.cpp` ported, and the class B criteria of
//! dynamic distortion and the multiband against the frozen C++ devices.
//! The multiband's static curve and step response are with the compressor's in `tests/dynamics.rs`.
//!
//! The C++ multiband test's spectrum taps are not ported: the Rust editor reads the SDK's input
//! and output watches, which the SDK tests.

use zonus_device_testkit::{Instance, Library};
use zonus_devices::dyndist;
use zonus_devices::multiband::{self, FREQ, ON, active_order, param};
use zonus_fx::saturation::saturate;

use crate::bundles::rust_bundle;
use crate::dynamics::{make_device, presets, rms, run, sine};
use crate::null::RATE;

/// `left` and `right` through `d` in blocks of 512; both channels out.
fn run2(d: &mut Instance, left: &[f32], right: &[f32]) -> [Vec<f32>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    for (l, r) in left.chunks(512).zip(right.chunks(512)) {
        let o = d.process(&[l.to_vec(), r.to_vec()], &[]);
        out[0].extend_from_slice(&o[0]);
        out[1].extend_from_slice(&o[1]);
    }
    out
}

fn signal(n: usize, f: impl Fn(usize) -> f32) -> Vec<f32> {
    (0..n).map(f).collect()
}

fn peak(x: &[Vec<f32>], from: usize) -> f32 {
    x.iter()
        .flat_map(|c| c[from.min(c.len())..].iter())
        .fold(0.0f32, |p, v| p.max(v.abs()))
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

// --- the limiter ---------------------------------------------------------------------------------

fn limiter(ceiling: f64, input: f64, look: f64, link: bool) -> Instance {
    make_device(
        &rust_bundle(),
        "limiter",
        &[
            ("ceiling", ceiling),
            ("input", input),
            ("release", 120.0),
            ("look", look),
            ("link", if link { 1.0 } else { 0.0 }),
        ],
    )
}

fn mono(d: &mut Instance, x: &[f32]) -> [Vec<f32>; 2] {
    run2(d, x, x)
}

#[test]
fn limiter_holds_its_ceiling_and_leaves_what_is_under_it_alone() {
    let ceil = 10f32.powf(-6.0 / 20.0) * 1.001;
    let n = (0.2 * RATE) as usize;
    let tau = std::f64::consts::TAU;
    let driven = mono(
        &mut limiter(-6.0, 12.0, 2.0, true),
        &signal((0.5 * RATE) as usize, |i| {
            (0.99 * (tau * 220.0 * i as f64 / RATE).sin()) as f32
        }),
    );
    let step = mono(
        &mut limiter(-6.0, 0.0, 2.0, true),
        &signal(n, |i| if i < 4800 { 0.0 } else { 1.0 }),
    );
    let alternating = mono(
        &mut limiter(-6.0, 6.0, 2.0, true),
        &signal(n, |i| if i % 2 == 0 { 0.98 } else { 0.02 }),
    );
    let spike = mono(
        &mut limiter(-6.0, 0.0, 2.0, true),
        &signal(n, |i| if i == 5000 { 1.0 } else { 0.05 }),
    );
    let before = spike[0][1000..3000]
        .iter()
        .fold(0.0f32, |p, v| p.max(v.abs()));
    println!(
        "peaks: driven sine {:.4}, step {:.4}, alternating {:.4}, spike {:.4} (ceiling {ceil:.4}); before the spike {before:.4}",
        peak(&driven, 0),
        peak(&step, 0),
        peak(&alternating, 0),
        peak(&spike, 0)
    );
    assert!(peak(&driven, 0) <= ceil && peak(&driven, 0) > ceil * 0.9);
    assert!(peak(&step, 0) <= ceil && peak(&alternating, 0) <= ceil && peak(&spike, 0) <= ceil);
    assert!(
        before > 0.045,
        "the quiet material well before the spike is left alone"
    );

    let quiet = |i: usize| (0.2 * (tau * 440.0 * i as f64 / RATE).sin()) as f32;
    let total = (0.1 * RATE) as usize;
    let mut d = limiter(-6.0, 0.0, 2.0, true);
    let out = mono(&mut d, &signal(total, quiet));
    let latency = d.latency() as usize;
    let worst =
        (latency + 64..total).fold(0.0f32, |w, i| w.max((out[0][i] - quiet(i - latency)).abs()));
    println!(
        "latency {latency} samples; under the ceiling, delayed by it and otherwise within {worst:e}"
    );
    assert_eq!(latency, 96, "2 ms at 48 kHz");
    assert!(worst < 1.0e-5);

    let soft = signal(n, |i| (0.05 * (tau * 300.0 * i as f64 / RATE).sin()) as f32);
    let a = peak(&mono(&mut limiter(-6.0, 0.0, 2.0, true), &soft), 2000);
    let b = peak(&mono(&mut limiter(-6.0, 18.0, 2.0, true), &soft), 2000);
    println!("input gain: {a:.4} -> {b:.4}");
    assert!(b > a * 3.0 && b <= ceil);
}

#[test]
fn limiter_links_its_channels_and_reports_each_look_ahead_as_latency() {
    let ceil = 10f32.powf(-6.0 / 20.0) * 1.001;
    let n = (0.2 * RATE) as usize;
    let tau = std::f64::consts::TAU;
    let s = |amp: f64| {
        signal(n, move |i| {
            (amp * (tau * 300.0 * i as f64 / RATE).sin()) as f32
        })
    };
    let sided = |link: bool| {
        let out = run2(&mut limiter(-6.0, 6.0, 2.0, link), &s(0.95), &s(0.20));
        let right = out[1][4000..].iter().fold(0.0f32, |p, v| p.max(v.abs()));
        (peak(&out, 0), right)
    };
    let ((linked_peak, linked_right), (free_peak, free_right)) = (sided(true), sided(false));
    println!("the quiet right side: linked {linked_right:.4}, unlinked {free_right:.4}");
    assert!(linked_peak <= ceil && free_peak <= ceil);
    assert!(free_right > linked_right * 1.2);
    for (choice, ms) in zonus_devices::limiter::LOOKAHEAD_MS.iter().enumerate() {
        let mut d = limiter(-6.0, 12.0, choice as f64, true);
        let out = mono(&mut d, &signal(n, |i| if i % 97 == 0 { 1.0 } else { 0.1 }));
        let expected = (f64::from(*ms) * 0.001 * RATE).round() as u32;
        println!(
            "look-ahead {ms} ms: latency {} (expected {expected}), peak {:.4}",
            d.latency(),
            peak(&out, 0)
        );
        assert_eq!(d.latency(), expected);
        assert!(peak(&out, 0) <= ceil);
    }
    assert!(!presets("limiter").is_empty());
}

// --- dynamic distortion --------------------------------------------------------------------------

fn plain(fgain: f64, drive: f64, shape: f64) -> Vec<(&'static str, f64)> {
    vec![
        ("shape", shape),
        ("ftype", 1.0),
        ("ffreq", 900.0),
        ("fq", 0.9),
        ("fgain", fgain),
        ("drive", drive),
        ("bias", 0.0),
        ("mono", 0.0),
        ("mix", 1.0),
        ("output", 0.0),
    ]
}

/// The gain (dB) a steady tone of `amp` at `hz` comes out of dynamic distortion with, settled.
fn gain_db_at(lib: &Library, patch: &[(&str, f64)], hz: f64, amp: f64) -> f64 {
    let n = (0.4 * RATE) as usize;
    let out = run(
        &mut make_device(lib, "dyndist", patch),
        &sine(hz, amp, n),
        &vec![0.0; n],
    );
    db(rms(&out[n / 2..]) / (amp * std::f64::consts::FRAC_1_SQRT_2))
}

#[test]
fn dyndist_cancels_its_emphasis_when_quiet_and_distorts_the_band_when_driven() {
    let lib = rust_bundle();
    let quiet = [100.0, 400.0, 900.0, 2000.0, 6000.0]
        .map(|hz| gain_db_at(&lib, &plain(18.0, 0.0, 4.0), hz, 0.002).abs())
        .into_iter()
        .fold(0.0, f64::max);
    let on_band = gain_db_at(&lib, &plain(18.0, 24.0, 4.0), 900.0, 0.5);
    let off_band = gain_db_at(&lib, &plain(18.0, 24.0, 4.0), 60.0, 0.5);
    let valley_at = gain_db_at(&lib, &plain(-18.0, 24.0, 4.0), 900.0, 0.5);
    let valley_off = gain_db_at(&lib, &plain(-18.0, 24.0, 4.0), 60.0, 0.5);
    let light = gain_db_at(&lib, &plain(0.0, 6.0, 4.0), 400.0, 0.3);
    let heavy = gain_db_at(&lib, &plain(0.0, 30.0, 4.0), 400.0, 0.3);
    let wire = [100.0, 900.0, 4000.0]
        .map(|hz| {
            let mut p = plain(18.0, 36.0, 4.0);
            p.retain(|(k, _)| *k != "mix");
            p.push(("mix", 0.0));
            gain_db_at(&lib, &p, hz, 0.4).abs()
        })
        .into_iter()
        .fold(0.0, f64::max);
    println!(
        "quiet: worst {quiet:.3} dB; driven: {on_band:.1} dB at 900 Hz vs {off_band:.1} at 60; valley {valley_at:.1} vs {valley_off:.1}; drive 6 vs 30 dB: {light:.1} vs {heavy:.1}; zero mix within {wire:.4} dB"
    );
    assert!(
        quiet <= 0.5,
        "an 18 dB emphasis cancels itself when nothing clips"
    );
    assert!(
        on_band < off_band - 3.0,
        "a boost in the filter is a cut in the tone"
    );
    assert!(valley_at > valley_off + 1.0, "and a valley a boost");
    assert!((light - heavy).abs() < 6.0, "the drive is level-matched");
    assert!(wire <= 0.05, "at zero mix it is a wire");
}

#[test]
fn dyndist_draws_the_drive_it_applies_and_sums_to_mono_before_the_shaper() {
    let at = |fgain: f32, hz: f64| {
        let c = dyndist::band(1, 900.0, 0.9, fgain, RATE);
        db(c.magnitude(RATE, hz))
    };
    println!(
        "drawn drive: {:.2} dB at 900 Hz, {:.2} at 40; cut {:.2}",
        at(12.0, 900.0),
        at(12.0, 40.0),
        at(-12.0, 900.0)
    );
    assert!(
        (at(12.0, 900.0) - 12.0).abs() < 0.6
            && at(12.0, 40.0).abs() < 1.0
            && at(-12.0, 900.0) < -10.0
    );
    use zonus_fx::saturation::Character;
    let tape = Character::from_index(0);
    let g = 10f32.powf(18.0 / 20.0);
    assert!(saturate(tape, 0.0, 0.0).abs() < 1e-6);
    assert!(saturate(tape, 0.5, 0.0) > 0.0 && saturate(tape, -0.5, 0.0) < 0.0);
    assert!((saturate(tape, 0.4 * g, 0.0) + saturate(tape, -0.4 * g, 0.0)).abs() < 0.05);
    assert!(
        (saturate(tape, 0.4 * g, 0.6) + saturate(tape, -0.4 * g, 0.6)).abs() > 0.05,
        "bias is asymmetric"
    );

    let n = (0.3 * RATE) as usize;
    let s = sine(400.0, 0.5, n);
    let neg: Vec<f32> = s.iter().map(|v| -v).collect();
    let opposite = |m: f64| {
        let mut p = plain(0.0, 24.0, 4.0);
        p.retain(|(k, _)| *k != "mono");
        p.push(("mono", m));
        let out = run2(&mut make_device(&rust_bundle(), "dyndist", &p), &s, &neg);
        peak(&out[..1], n / 2)
    };
    let (summed, stereo) = (opposite(1.0), opposite(0.0));
    println!("opposite sides: mono {summed:.5}, stereo {stereo:.3}");
    assert!(summed < 0.01 && stereo > 0.1);
    assert_eq!(dyndist::DEF.name, "Dynamic Distortion");
}

// --- the multiband -------------------------------------------------------------------------------

fn four_band_unity() -> Vec<(String, f64)> {
    let f = [20.0, 150.0, 900.0, 5000.0];
    let mut s = Vec::new();
    for (b, hz) in f.iter().enumerate() {
        let k = b + 1;
        s.push((format!("b{k}on"), 1.0));
        s.push((format!("b{k}freq"), *hz));
        s.push((format!("b{k}thr"), 0.0));
        s.push((format!("b{k}rat"), 1.0));
        s.push((format!("b{k}gain"), 0.0));
    }
    s.push(("b5on".into(), 0.0));
    s
}

fn set(s: &mut Vec<(String, f64)>, k: &str, v: f64) {
    s.retain(|(key, _)| key != k);
    s.push((k.into(), v));
}

fn tone_rms(
    lib: &Library,
    s: &[(String, f64)],
    hz: f64,
    amp: f64,
    seconds: f64,
    from: usize,
) -> f64 {
    let patch: Vec<(&str, f64)> = s.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let n = (seconds * RATE) as usize;
    let out = run(
        &mut make_device(lib, "multiband", &patch),
        &sine(hz, amp, n),
        &vec![0.0; n],
    );
    rms(&out[from..])
}

#[test]
fn multiband_splits_flat_compresses_one_band_at_a_time_and_sorts_its_bands() {
    let lib = rust_bundle();
    let unity = four_band_unity();
    for hz in [60.0, 400.0, 2000.0, 9000.0, 150.0, 900.0] {
        let level = tone_rms(&lib, &unity, hz, 0.3, 0.3, 8192);
        assert!(
            (level - 0.3 * std::f64::consts::FRAC_1_SQRT_2).abs() < 0.03,
            "{hz} Hz: {level}"
        );
    }
    let mut squash = unity.clone();
    set(&mut squash, "b2thr", -30.0);
    set(&mut squash, "b2rat", 8.0);
    let in_band = tone_rms(&lib, &squash, 400.0, 0.6, 0.5, 12000);
    let out_band = tone_rms(&lib, &squash, 3000.0, 0.6, 0.5, 12000);
    let mut lifted = unity.clone();
    set(&mut lifted, "b3gain", 6.0);
    let (flat, up) = (
        tone_rms(&lib, &unity, 2000.0, 0.3, 0.3, 8192),
        tone_rms(&lib, &lifted, 2000.0, 0.3, 0.3, 8192),
    );
    println!(
        "squashed band {in_band:.3}, its neighbour {out_band:.3}; +6 dB band gain {flat:.3} -> {up:.3}"
    );
    assert!(
        in_band < 0.6 * std::f64::consts::FRAC_1_SQRT_2 * 0.8
            && out_band > 0.6 * std::f64::consts::FRAC_1_SQRT_2 * 0.9
    );
    assert!(up > flat * 1.5);

    let mut p: Vec<f64> = multiband::DEF.params.iter().map(|s| s.default).collect();
    assert!(
        p[param(0, ON)] > 0.5 && p[param(1, ON)] < 0.5,
        "a fresh multiband has one band on"
    );
    p[param(2, FREQ)] = 1000.0;
    p[param(2, ON)] = 1.0;
    p[param(1, FREQ)] = 300.0;
    p[param(1, ON)] = 1.0;
    let (order, m) = active_order(&p);
    assert_eq!((m, &order[..m]), (3, &[0, 1, 2][..]), "sorted low to high");
    p[param(1, ON)] = 0.0;
    assert_eq!(active_order(&p).1, 2);
}

#[test]
fn multiband_splits_its_external_sidechain_where_it_splits_the_audio() {
    let lib = rust_bundle();
    let n = 2048 * 12;
    let run_with = |external: bool, trigger: f64, main: f64| {
        let mut s = four_band_unity();
        for b in 1..=4 {
            set(&mut s, &format!("b{b}thr"), -40.0);
            set(&mut s, &format!("b{b}rat"), 12.0);
            set(&mut s, &format!("b{b}att"), 1.0);
            set(&mut s, &format!("b{b}rel"), 60.0);
        }
        set(&mut s, "scext", if external { 1.0 } else { 0.0 });
        let patch: Vec<(&str, f64)> = s.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let mut d = make_device(&lib, "multiband", &patch);
        assert_eq!(d.sidechain_in_use(1), external);
        let out = run(&mut d, &sine(main, 0.03, n), &sine(trigger, 0.9, n));
        rms(&out[n - 2048..])
    };
    let (same_off, same_on) = (run_with(false, 300.0, 400.0), run_with(true, 300.0, 400.0));
    let (other_off, other_on) = (
        run_with(false, 300.0, 8000.0),
        run_with(true, 300.0, 8000.0),
    );
    println!("same band {same_off:.4} -> {same_on:.4}; other band {other_off:.4} -> {other_on:.4}");
    assert!(
        same_on < same_off * 0.75,
        "a trigger in the band's own range compresses it"
    );
    assert!(
        other_on > other_off * 0.9,
        "a trigger in another band leaves this one alone"
    );
    assert_eq!(multiband::DEF.sidechains, ["Sidechain"]);
}
