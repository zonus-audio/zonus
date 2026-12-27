//! The bit crusher, the enhancer and dimension: the C++ tests ported (the bit crusher's part of
//! `Tests_Saturation.cpp`, `Tests_Enhancer.cpp`, `Tests_Dimension.cpp`), played through the Rust
//! bundle.

use zonus_device_testkit::Instance;
use zonus_device_testkit::null::noise;
use zonus_devices::enhancer::enhance;
use zonus_fx::saturation::{bit_crush, hold_length};

use crate::null::{BLOCK, RATE, apply, open, rust_bundle};

fn make(device: &str, patch: &[(&'static str, f64)]) -> Instance {
    let mut d = open(&rust_bundle(), device);
    apply(&mut d, &patch.to_vec());
    d
}

fn through(d: &mut Instance, l: &[f32], r: &[f32]) -> [Vec<f32>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    for (a, b) in l.chunks(BLOCK).zip(r.chunks(BLOCK)) {
        let o = d.process(&[a.to_vec(), b.to_vec()], &[]);
        out[0].extend_from_slice(&o[0]);
        out[1].extend_from_slice(&o[1]);
    }
    out
}

fn sine(hz: f64, amp: f64, seconds: f64) -> Vec<f32> {
    (0..(seconds * RATE) as usize)
        .map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / RATE).sin()) as f32)
        .collect()
}

// --- the bit crusher -----------------------------------------------------------------------------

#[test]
fn bit_crusher_quantiser_swallows_less_than_half_a_step_and_fewer_bits_are_coarser() {
    let steps = |bits: f32| {
        let mut seen: Vec<i64> = (0..=2000)
            .map(|i| (bit_crush(-1.0 + 0.001 * i as f32, bits) * 1.0e6).round() as i64)
            .collect();
        seen.sort();
        seen.dedup();
        seen.len()
    };
    println!(
        "steps: 2 bits {}, 3 {}, 6 {}, 10 {}",
        steps(2.0),
        steps(3.0),
        steps(6.0),
        steps(10.0)
    );
    assert!(
        bit_crush(0.001, 4.0).abs() < 1e-9,
        "below half a step is silence"
    );
    assert!((bit_crush(0.5, 4.0) - 0.5).abs() < 1e-6 && (bit_crush(-0.5, 4.0) + 0.5).abs() < 1e-6);
    assert!(steps(3.0) < steps(6.0) && steps(6.0) < steps(10.0) && steps(2.0) <= 5);
}

#[test]
fn bit_crusher_holds_a_captured_sample_and_its_own_rate_holds_nothing() {
    assert_eq!(hold_length(RATE as f32, RATE), 1.0);
    assert_eq!(
        hold_length(RATE as f32 * 4.0, RATE),
        1.0,
        "more rate invents no detail"
    );
    assert!((hold_length(RATE as f32 / 8.0, RATE) - 8.0).abs() < 1e-4);
    let ramp: Vec<f32> = (0..512).map(|i| i as f32 / 512.0).collect();
    let zeros = vec![0.0; 512];
    let changes = |rate: f64| {
        let mut d = make(
            "bitcrusher",
            &[
                ("bits", 16.0),
                ("rate", rate),
                ("mix", 1.0),
                ("output", 0.0),
            ],
        );
        let [l, _] = through(&mut d, &ramp, &zeros);
        l.windows(2).filter(|w| (w[1] - w[0]).abs() > 1e-7).count()
    };
    let (held, open_rate) = (changes(RATE / 8.0), changes(200_000.0));
    println!("a ramp of 512: {held} changes at an eighth of the rate, {open_rate} at the top");
    assert!(held > 50 && held < 80, "steps, one per eight samples");
    assert!(open_rate > 400, "no reduction: it moves every sample");
}

#[test]
fn bit_crusher_mix_zero_is_the_dry_signal() {
    let input = sine(440.0, 0.5, 0.1);
    let mut d = make(
        "bitcrusher",
        &[
            ("bits", 2.0),
            ("rate", 3000.0),
            ("mix", 0.0),
            ("output", 0.0),
        ],
    );
    let [l, _] = through(&mut d, &input, &input);
    let worst = input
        .iter()
        .zip(&l)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    println!("mix 0: worst {worst:e}");
    assert!(worst < 1e-6);
}

// --- the enhancer --------------------------------------------------------------------------------

/// The magnitude of `hz` in `x`, a single-bin DFT.
fn bin(x: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let a = std::f64::consts::TAU * hz * i as f64 / RATE;
        re += f64::from(*v) * a.cos();
        im += f64::from(*v) * a.sin();
    }
    (re * re + im * im).sqrt() / x.len() as f64
}

#[test]
fn enhancer_shaper_makes_a_second_harmonic_and_the_device_adds_it_without_dc() {
    let shaped: Vec<f32> = (0..2048)
        .map(|i| {
            enhance(
                (std::f64::consts::TAU * i as f64 / 2048.0).sin() as f32,
                2.0,
                0.4,
            )
        })
        .collect();
    let h2 = {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in shaped.iter().enumerate() {
            let a = std::f64::consts::TAU * 2.0 * i as f64 / 2048.0;
            re += f64::from(*v) * a.cos();
            im += f64::from(*v) * a.sin();
        }
        (re * re + im * im).sqrt() / 2048.0
    };
    let low = sine(120.0, 0.5, 0.5);
    let mut d = make(
        "enhancer",
        &[
            ("lffreq", 300.0),
            ("lfamt", 1.0),
            ("hfamt", 1.0),
            ("mix", 1.0),
        ],
    );
    let [l, _] = through(&mut d, &low, &low);
    let from = (0.2 * RATE) as usize;
    let mean = l[from..].iter().map(|v| f64::from(*v)).sum::<f64>() / (l.len() - from) as f64;
    let tone = sine(3000.0, 0.5, 0.25);
    let mut hf = make(
        "enhancer",
        &[
            ("hffreq", 2000.0),
            ("hfamt", 1.0),
            ("lfamt", 0.0),
            ("mix", 1.0),
        ],
    );
    let [t, _] = through(&mut hf, &tone, &tone);
    let added = bin(&t, 6000.0);
    println!("shaper's 2nd harmonic {h2:.4}; device DC {mean:.6}; 6 kHz out of 3 kHz {added:.5}");
    assert!(h2 > 0.02);
    assert!(mean.abs() < 0.002, "the added harmonics are DC-blocked");
    assert!(added > 0.002, "harmonics the input never had");
}

#[test]
fn enhancer_mix_zero_is_a_bypass_and_a_hot_input_stays_bounded() {
    let tone = sine(3000.0, 0.5, 0.1);
    let mut d = make("enhancer", &[("hfamt", 1.0), ("lfamt", 1.0), ("mix", 0.0)]);
    let [l, _] = through(&mut d, &tone, &tone);
    let worst = tone
        .iter()
        .zip(&l)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    let hot: Vec<f32> = noise(3, RATE as usize).iter().map(|v| v * 0.8).collect();
    let mut h = make("enhancer", &[("hfamt", 1.0), ("lfamt", 1.0), ("mix", 1.0)]);
    let [hl, _] = through(&mut h, &hot, &hot);
    let peak = hl.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    println!("mix 0: worst {worst:e}; hot noise: peak {peak:.3}");
    assert!(worst <= 1e-5);
    assert!(peak < 3.0);
}

// --- dimension -----------------------------------------------------------------------------------

fn side_fraction(out: &[Vec<f32>; 2]) -> f64 {
    let (mut m2, mut s2) = (0.0, 0.0);
    for i in 4096..out[0].len() {
        let (l, r) = (f64::from(out[0][i]), f64::from(out[1][i]));
        m2 += (0.5 * (l + r)).powi(2);
        s2 += (0.5 * (l - r)).powi(2);
    }
    if m2 + s2 > 1e-12 { s2 / (m2 + s2) } else { 0.0 }
}

fn dim(patch: &[(&'static str, f64)], l: &[f32], r: &[f32]) -> f64 {
    side_fraction(&through(&mut make("dimension", patch), l, r))
}

#[test]
fn dimension_width_bass_mono_and_space_do_what_they_say_and_mix_zero_is_a_bypass() {
    let (l, r) = (sine(220.0, 0.4, 0.4), sine(277.0, 0.4, 0.4));
    let off = [("space", 0.0), ("bassmono", 20.0), ("mix", 1.0)];
    let mono = dim(&[&off[..], &[("width", 0.0)]].concat(), &l, &r);
    let (s1, s2) = (
        dim(&[&off[..], &[("width", 1.0)]].concat(), &l, &r),
        dim(&[&off[..], &[("width", 1.8)]].concat(), &l, &r),
    );
    let low = sine(60.0, 0.5, 0.4);
    let silent = vec![0.0f32; low.len()];
    let (b_off, b_on) = (
        dim(
            &[
                ("width", 1.8),
                ("space", 0.0),
                ("bassmono", 20.0),
                ("mix", 1.0),
            ],
            &low,
            &silent,
        ),
        dim(
            &[
                ("width", 1.8),
                ("space", 0.0),
                ("bassmono", 200.0),
                ("mix", 1.0),
            ],
            &low,
            &silent,
        ),
    );
    let tone = sine(500.0, 0.4, 0.4);
    let (dry, wet) = (
        dim(
            &[
                ("width", 1.0),
                ("space", 0.0),
                ("bassmono", 20.0),
                ("mix", 1.0),
            ],
            &tone,
            &tone,
        ),
        dim(
            &[
                ("width", 1.0),
                ("space", 0.9),
                ("bassmono", 20.0),
                ("rate", 0.4),
                ("mix", 1.0),
            ],
            &tone,
            &tone,
        ),
    );
    let mut bypass = make("dimension", &[("width", 1.8), ("space", 0.9), ("mix", 0.0)]);
    let out = through(&mut bypass, &l, &r);
    let worst = (0..l.len())
        .map(|i| (out[0][i] - l[i]).abs().max((out[1][i] - r[i]).abs()))
        .fold(0.0f32, f32::max);
    println!(
        "side share: width 0 {mono:.2e}, 1 {s1:.3}, 1.8 {s2:.3}; low panned tone bass mono off {b_off:.3}, on {b_on:.3}; mono source, space 0 {dry:.2e}, 0.9 {wet:.3}; mix 0 worst {worst:e}"
    );
    assert!(mono < 1e-4, "width 0 is mono");
    assert!(s2 > s1 + 0.05, "width widens");
    assert!(b_on < b_off * 0.5, "bass mono centres the low end");
    assert!(
        dry < 1e-4 && wet > 0.02,
        "space makes width from a mono source"
    );
    assert!(worst <= 1e-5, "mix 0 is a bypass");
}

#[test]
fn the_three_are_in_the_bundle_with_their_banks() {
    for id in ["bitcrusher", "enhancer", "dimension"] {
        assert!(zonus_devices::DEVICES.iter().any(|d| d.id == id));
        let n = open(&rust_bundle(), id).factory_presets().len();
        println!("{id}: {n} factory presets");
        assert!(n > 0);
    }
}
