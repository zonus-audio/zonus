//! The ring modulator's own behaviour, ported from the C++ `Tests_RingMod.cpp` and played through
//! the Rust bundle. Its claim is about the spectrum (a partial in, two out at the sum and the
//! difference), so the checks read partials off a windowed DFT; and the aliasing check matters most,
//! because the effect is inharmonic on purpose and a folded partial sounds like a wanted one.

use zonus_device_testkit::Instance;
use zonus_device_testkit::null::noise;
use zonus_devices::ringmod::{self, Shape, carrier};

use crate::null::{BLOCK, RATE, apply, open, rust_bundle};

const FFT: usize = 8192;

fn make(freq: f64, shape: f64, depth: f64, mix: f64) -> Instance {
    let mut d = open(&rust_bundle(), "ringmod");
    apply(
        &mut d,
        &vec![
            ("freq", freq),
            ("shape", shape),
            ("depth", depth),
            ("spread", 0.0),
            ("mix", mix),
        ],
    );
    d
}

/// `input` (the same on both channels) through `d` a block at a time; the left channel.
fn through(d: &mut Instance, input: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(input.len());
    for chunk in input.chunks(BLOCK) {
        let o = d.process(&[chunk.to_vec(), chunk.to_vec()], &[]);
        out.extend_from_slice(&o[0]);
    }
    out
}

fn tone(hz: f64, amp: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| amp * (std::f64::consts::TAU * hz * i as f64 / RATE).sin() as f32)
        .collect()
}

/// The magnitude spectrum's peak within two bins of `hz`, over the last `FFT` frames of `x` under a
/// Hann window: a partial's height.
fn partial(x: &[f32], hz: f64) -> f64 {
    let x = &x[x.len() - FFT..];
    let centre = (hz / RATE * FFT as f64).round() as i64;
    (centre - 2..=centre + 2)
        .filter(|k| *k > 0 && (*k as usize) < FFT / 2)
        .map(|k| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, v) in x.iter().enumerate() {
                let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (FFT - 1) as f64).cos();
                let a = std::f64::consts::TAU * k as f64 * i as f64 / FFT as f64;
                re += f64::from(*v) * w * a.cos();
                im -= f64::from(*v) * w * a.sin();
            }
            (re * re + im * im).sqrt()
        })
        .fold(0.0, f64::max)
}

/// Six FFT lengths of a tone through a fresh device, so the analysis is of settled output.
fn played(freq: f64, shape: f64, depth: f64, input_hz: f64) -> Vec<f32> {
    let mut d = make(freq, shape, depth, 1.0);
    through(&mut d, &tone(input_hz, 0.5, FFT * 6))
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.max(1e-12).log10()
}

#[test]
fn a_partial_in_leaves_as_the_sum_and_the_difference_and_itself_is_gone() {
    // 1000 Hz against a 150 Hz carrier: 850 and 1150 out, and 1000 gone; the last part is what
    // makes it ring modulation rather than amplitude modulation.
    let out = played(150.0, 0.0, 1.0, 1000.0);
    let (lower, upper, original) = (
        partial(&out, 850.0),
        partial(&out, 1150.0),
        partial(&out, 1000.0),
    );
    println!(
        "850 Hz {lower:.2}, 1150 Hz {upper:.2}, 1000 Hz {original:.4} ({:.1} dB under)",
        db(original / lower.min(upper))
    );
    assert!(lower > 0.0 && upper > 0.0, "both sidebands");
    assert!(original < lower.min(upper) * 0.05, "the original cancels");
    assert!(
        (lower - upper).abs() < lower.max(upper) * 0.2,
        "the sidebands about level"
    );
}

#[test]
fn depth_walks_from_amplitude_modulation_to_ring_modulation() {
    let half = played(150.0, 0.0, 0.5, 1000.0);
    let (orig, side) = (partial(&half, 1000.0), partial(&half, 850.0));
    println!("depth 0.5: 1000 Hz {orig:.2}, 850 Hz {side:.2}");
    assert!(orig > side * 0.5, "at half depth the original stands: AM");

    let off = played(150.0, 0.0, 0.0, 1000.0);
    let (orig, side) = (partial(&off, 1000.0), partial(&off, 850.0));
    println!("depth 0: 1000 Hz {orig:.2}, 850 Hz {side:.5}");
    assert!(side < orig * 0.02, "at depth 0 no sidebands");
}

#[test]
fn the_square_carrier_is_band_limited_and_nothing_folds_back() {
    // A 3 kHz square has harmonics at 9, 15, 21, 27 kHz...; a naive one's 27 kHz folds to 21 kHz
    // at 48 kHz, its sidebands around 500 Hz to 20.5 and 21.5. Nothing legitimate lands there.
    let out = played(3000.0, 2.0, 1.0, 500.0);
    let wanted = partial(&out, 2500.0).max(partial(&out, 3500.0));
    let folded = [20_500.0, 21_000.0, 21_500.0]
        .iter()
        .map(|hz| partial(&out, *hz))
        .fold(0.0, f64::max);
    println!(
        "wanted {wanted:.2}, folded {folded:.4}: {:.1} dB under",
        db(folded / wanted)
    );
    assert!(wanted > 0.0);
    assert!(
        folded < wanted * 0.05,
        "nothing folds back from above Nyquist"
    );
}

#[test]
fn every_shape_stays_within_the_inputs_own_level() {
    // |x * c| <= |x| when |c| <= 1: a ring modulator makes nothing louder.
    let input: Vec<f32> = noise(9, RATE as usize).iter().map(|v| v * 0.4).collect();
    let input_peak = input.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    for shape in 0..4 {
        let mut d = make(2000.0, f64::from(shape), 1.0, 1.0);
        let out = through(&mut d, &input);
        let worst = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        println!("shape {shape}: peak {worst:.4} (input {input_peak:.4})");
        assert!(worst.is_finite() && worst <= 0.45, "shape {shape}: {worst}");
    }
}

#[test]
fn the_drawn_carrier_is_the_one_the_audio_runs_on() {
    let inc = 0.001;
    let sine = carrier(Shape::Sine, 0.25, inc);
    println!(
        "sine at 1/4 {sine:.6}; square {} / {}; triangle {} / {}; saw {} < {}",
        carrier(Shape::Square, 0.25, inc),
        carrier(Shape::Square, 0.75, inc),
        carrier(Shape::Triangle, 0.0, inc),
        carrier(Shape::Triangle, 0.5, inc),
        carrier(Shape::Saw, 0.1, inc),
        carrier(Shape::Saw, 0.9, inc)
    );
    assert!((sine - 1.0).abs() < 1e-4);
    assert!(carrier(Shape::Square, 0.25, inc) > 0.99 && carrier(Shape::Square, 0.75, inc) < -0.99);
    assert!((carrier(Shape::Triangle, 0.0, inc) + 1.0).abs() < 1e-4);
    assert!((carrier(Shape::Triangle, 0.5, inc) - 1.0).abs() < 1e-4);
    assert!(carrier(Shape::Saw, 0.9, inc) > carrier(Shape::Saw, 0.1, inc));
    // Bipolar with no DC: why the original partial cancels.
    for shape in [Shape::Sine, Shape::Triangle, Shape::Square, Shape::Saw] {
        let mean: f64 = (0..4096)
            .map(|k| f64::from(carrier(shape, k as f32 / 4096.0, inc)))
            .sum::<f64>()
            / 4096.0;
        println!("{shape:?}: mean {mean:+.5}");
        assert!(mean.abs() < 0.01, "{shape:?} has no DC");
    }
}

#[test]
fn mix_zero_passes_the_signal_through_untouched_and_mute_dry_leaves_the_wet_alone() {
    let input = tone(440.0, 0.5, 512);
    let mut d = make(500.0, 0.0, 1.0, 0.0);
    let out = through(&mut d, &input);
    let worst = input
        .iter()
        .zip(&out)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    println!("mix 0: worst difference {worst:e}");
    assert!(worst <= 1e-6, "mix 0 is a bypass");

    // MUTE DRY takes the dry half away and leaves the wet at the level MIX says.
    let input = tone(440.0, 0.5, 4096);
    let mut with_dry = make(500.0, 0.0, 1.0, 0.5);
    let mut muted = make(500.0, 0.0, 1.0, 0.5);
    apply(&mut muted, &vec![("drymute", 1.0)]);
    let (a, b) = (through(&mut with_dry, &input), through(&mut muted, &input));
    let worst = (0..input.len())
        .map(|i| ((a[i] - 0.5 * input[i]) - b[i]).abs())
        .fold(0.0f32, f32::max);
    println!("mute dry: wet alone within {worst:e} of (with dry - dry)");
    assert!(worst < 1e-6);
}

#[test]
fn the_ring_modulator_is_in_the_bundle_with_its_factory_bank() {
    assert!(
        zonus_devices::DEVICES.iter().any(|d| d.id == "ringmod"),
        "listed"
    );
    let d = open(&rust_bundle(), "ringmod");
    let presets = d.factory_presets();
    println!(
        "{} factory presets: {:?}",
        presets.len(),
        presets.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
    assert_eq!(presets.len(), 10);
    assert_eq!(ringmod::DEF.params.len(), 6);
}
