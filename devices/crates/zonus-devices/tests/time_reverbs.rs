//! Wave 2d (the reverbs): the C++ tests ported -- `devices/tests/Tests_Plate.cpp` (the Dattorro
//! plate's behaviour, held on `zonus-fx::plate`, and the plate device), `devices/tests/Tests_Shimmer.cpp`
//! (the grain shifter, held on `zonus-fx::shimmer::PitchShifter`, and the shimmer device) and the
//! reverb's case in the app's `tests/Tests_FxDeviceDsp.cpp`. The devices are played through the
//! Rust bundle at the C++ tests' own rate and block size (44.1 kHz). `fx.rs` already nulls the
//! plate block against the C++ `dsp/PlateReverb.h`; nothing here repeats that.

use std::f64::consts::TAU;

use zonus_device_testkit::Instance;
use zonus_devices::shimmer;
use zonus_fx::plate::{Params, PlateReverb};
use zonus_fx::shimmer::PitchShifter;

use crate::null::{apply, plugin_id, rust_bundle};

const SR: f64 = 44_100.0;

/// `device` from the Rust bundle, activated at `rate` for blocks of `block`, with `patch` set.
fn make_at(device: &str, rate: f64, block: usize, patch: &[(&'static str, f64)]) -> Instance {
    let mut d = rust_bundle().create(&plugin_id(device)).unwrap();
    d.activate(rate, block as u32);
    apply(&mut d, &patch.to_vec());
    d
}

/// One block of two channels through `d`.
fn block(d: &mut Instance, l: &[f32], r: &[f32]) -> [Vec<f32>; 2] {
    let o = d.process(&[l.to_vec(), r.to_vec()], &[]);
    [o[0].clone(), o[1].clone()]
}

fn sine(hz: f64, amp: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| (amp * (TAU * hz * i as f64 / SR).sin()) as f32)
        .collect()
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

/// The C++ test's `magnitudeAt`: the amplitude of `hz` in `x`, by a single DFT bin.
fn magnitude_at(x: &[f32], hz: f64) -> f32 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let a = TAU * hz * i as f64 / SR;
        re += f64::from(*v) * a.cos();
        im += f64::from(*v) * a.sin();
    }
    (2.0 * (re * re + im * im).sqrt() / x.len().max(1) as f64) as f32
}

// --- the plate block (Tests_Plate.cpp) ------------------------------------------------------------

// Skipped: "every Table 2 tap fits inside its Fig. 1 line" and "each line's deepest tap" -- the tap
// tables and line lengths are private to `zonus-fx::plate` (the C++ exposes `tapsL`/`tapsR`/
// `tapLineLength`); they are pinned instead by `fx.rs`'s null against the C++ plate.

fn plate(rate: f64, par: &Params) -> PlateReverb {
    let mut p = PlateReverb::default();
    p.prepare(rate, 1.0, 1.0);
    p.set_params(par);
    p
}

/// An impulse in; the wet tail's per-block RMS envelope (mono sum).
fn tail_envelope(p: &mut PlateReverb, blocks: usize, block_len: usize) -> Vec<f32> {
    let mut env = Vec::with_capacity(blocks);
    for b in 0..blocks {
        let mut sum = 0.0f64;
        for i in 0..block_len {
            let x = if b == 0 && i == 0 { 1.0 } else { 0.0 };
            let (l, r) = p.process_sample(x);
            sum += 0.5 * (f64::from(l).powi(2) + f64::from(r).powi(2));
        }
        env.push((sum / block_len as f64).sqrt() as f32);
    }
    env
}

/// Seconds from the envelope's peak until it is 60 dB below it, or -1 if it never gets there.
fn measure_rt60(env: &[f32], rate: f64, block_len: usize) -> f64 {
    let (peak_idx, peak) =
        env.iter().enumerate().fold(
            (0, 0.0f32),
            |(pi, pv), (i, v)| if *v > pv { (i, *v) } else { (pi, pv) },
        );
    if peak <= 0.0 {
        return -1.0;
    }
    let target = peak * 0.001;
    env[peak_idx..]
        .iter()
        .position(|v| *v <= target)
        .map_or(-1.0, |k| (k * block_len) as f64 / rate)
}

#[test]
fn plate_the_decay_knob_is_in_seconds() {
    for rate in [44_100.0, 48_000.0] {
        for want in [0.8f32, 2.0, 5.0] {
            let mut p = plate(
                rate,
                &Params {
                    decay_seconds: want,
                    damping_hz: 20_000.0,
                    bandwidth_hz: 20_000.0,
                    mod_depth: 0.0,
                    ..Params::default()
                },
            );
            let block_len = 256;
            let blocks = (rate * f64::from(want) * 3.0 / block_len as f64) as usize;
            let env = tail_envelope(&mut p, blocks, block_len);
            let got = measure_rt60(&env, rate, block_len);
            println!("{rate} Hz: asked {want:.1} s, measured {got:.3} s (bounds 0.85..1.35 x)");
            assert!(
                got > 0.0,
                "a {want} s tail decays by 60 dB and does not run away"
            );
            let want = f64::from(want);
            assert!(got > want * 0.85 && got < want * 1.35);
        }
    }
}

#[test]
fn plate_silence_stays_silent_the_tail_is_dense_and_decorrelated() {
    let mut p = plate(
        SR,
        &Params {
            decay_seconds: 2.0,
            ..Params::default()
        },
    );
    let (mut l, mut r) = (0.0f32, 0.0f32);
    for _ in 0..4096 {
        (l, r) = p.process_sample(0.0);
    }
    println!("silence in: last output L {l:e} R {r:e} (bound 1e-12)");
    assert!(l.abs() < 1.0e-12 && r.abs() < 1.0e-12);

    p.reset();
    let mut crossings = 0;
    let mut prev = 0.0f32;
    for i in 0..(SR * 0.1) as usize {
        let (l, _) = p.process_sample(if i == 0 { 1.0 } else { 0.0 });
        if (prev <= 0.0) != (l <= 0.0) {
            crossings += 1;
        }
        prev = l;
    }
    println!("zero crossings in the first 100 ms: {crossings} (bound > 500)");
    assert!(crossings > 500, "dense, not a few echoes");

    p.reset();
    let (mut dot, mut el, mut er) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..(SR * 0.5) as usize {
        let (l, r) = p.process_sample(if i == 0 { 1.0 } else { 0.0 });
        let (l, r) = (f64::from(l), f64::from(r));
        dot += l * r;
        el += l * l;
        er += r * r;
    }
    let corr = dot / (el * er).max(1.0e-20).sqrt();
    println!("L/R correlation over 0.5 s: {corr:.4} (bound |c| < 0.5)");
    assert!(corr.abs() < 0.5, "L and R are decorrelated");
}

#[test]
fn plate_modulation_moves_the_tank_and_zero_is_still() {
    let render = |mod_depth: f32| {
        let mut p = plate(
            SR,
            &Params {
                decay_seconds: 3.0,
                mod_depth,
                mod_rate_hz: 1.0,
                ..Params::default()
            },
        );
        (0..SR as usize)
            .map(|i| p.process_sample(if i == 0 { 1.0 } else { 0.0 }).0)
            .collect::<Vec<f32>>()
    };
    let worst_diff = |a: &[f32], b: &[f32]| {
        a.iter()
            .zip(b)
            .fold(0.0f64, |m, (x, y)| m.max(f64::from((x - y).abs())))
    };
    let still = render(0.0);
    let moving = render(1.0);
    let worst = worst_diff(&still, &moving);
    println!("mod depth 1 against 0: worst difference {worst:.6} (bound > 1e-4)");
    assert!(worst > 1.0e-4, "mod depth changes the tail");
    let same = worst_diff(&still, &render(0.0));
    println!("mod depth 0 twice: worst difference {same:e} (must be 0)");
    assert!(same == 0.0, "and at 0 it is bit-identical run to run");
}

// --- the plate device -----------------------------------------------------------------------------

#[test]
fn plate_device_mix_zero_is_the_input_and_a_mono_impulse_comes_back_stereo() {
    let n = 512;
    let mut d = make_at("plate", SR, n, &[("mix", 0.0)]);
    let x: Vec<f32> = (0..n).map(|i| (i as f32 * 0.05).sin()).collect();
    let o = block(&mut d, &x, &x);
    let worst = o[0]
        .iter()
        .zip(&x)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    println!("mix 0: worst difference from the input {worst:e} (bound 1e-6)");
    assert!(
        worst < 1.0e-6,
        "MIX at 0 passes the input through unchanged"
    );

    d.reset();
    apply(&mut d, &vec![("mix", 1.0)]);
    let mut imp = vec![0.0f32; n];
    imp[0] = 1.0;
    let o = block(&mut d, &imp, &imp);
    let diff = o[0]
        .iter()
        .zip(&o[1])
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    println!(
        "mono impulse, mix 1: worst L-R difference {diff:e} (bound > 1e-5), peaks L {} R {}",
        peak(&o[0]),
        peak(&o[1])
    );
    assert!(diff > 1.0e-5, "a mono impulse comes back as a stereo tail");
}

// --- the reverb device (Tests_FxDeviceDsp.cpp) ------------------------------------------------

#[test]
fn reverb_produces_a_tail_after_the_input() {
    let n = 512;
    let mut d = make_at(
        "reverb",
        SR,
        n,
        &[("roomSize", 0.8), ("wet", 1.0), ("dry", 0.0)],
    );
    // As the C++ fills it: each block starts the sine at phase 0.
    let x = sine(500.0, 0.5, n);
    for _ in 0..4 {
        block(&mut d, &x, &x);
    }
    let silent = vec![0.0f32; n];
    let tail = block(&mut d, &silent, &silent);
    let level = peak(&tail[0]).max(peak(&tail[1]));
    println!("the silent block after the input: peak {level:.5} (bound > 1e-3)");
    assert!(level > 1.0e-3, "reverb produces a tail after the input");
}

// --- the pitch shifter (Tests_Shimmer.cpp) --------------------------------------------------------

// Skipped: the three `PitchShifter::ratioForSemitones` checks (12 -> 2, -12 -> 0.5, 0 -> 1) -- the
// Rust shifter has no such function; the ratio is folded into `set_semitones`, and the octave
// checks below prove it by ear.

const N: usize = 4410;

/// A 500 Hz tone through a shifter set to `semitones`, six passes to fill the grain; the amplitude
/// of `measure_hz` in the last pass.
fn shifted_tone(semitones: f32, measure_hz: f64) -> f32 {
    let mut s = PitchShifter::default();
    s.prepare(SR, 80.0);
    s.set_semitones(semitones);
    let x = sine(500.0, 0.7, N);
    let mut out = vec![0.0f32; N];
    for _ in 0..6 {
        for (o, v) in out.iter_mut().zip(&x) {
            *o = s.process(0, *v);
        }
    }
    magnitude_at(&out, measure_hz)
}

#[test]
fn pitch_shifter_moves_the_pitch_an_octave_either_way() {
    let (up_octave, up_source) = (shifted_tone(12.0, 1000.0), shifted_tone(12.0, 500.0));
    println!("+12: at 1 kHz {up_octave:.4}, at 500 Hz {up_source:.4} (want > 3 x)");
    assert!(
        up_octave > up_source * 3.0,
        "up an octave, 500 Hz comes out at 1 kHz"
    );
    let (down_half, down_source) = (shifted_tone(-12.0, 250.0), shifted_tone(-12.0, 500.0));
    println!("-12: at 250 Hz {down_half:.4}, at 500 Hz {down_source:.4} (want > 3 x)");
    assert!(
        down_half > down_source * 3.0,
        "and down an octave at 250 Hz"
    );
}

#[test]
fn pitch_shifter_crossfade_holds_a_steady_signal_steady() {
    let mut s = PitchShifter::default();
    s.prepare(SR, 80.0);
    s.set_semitones(7.0);
    let (mut lowest, mut highest) = (2.0f32, -2.0f32);
    for i in 0..40_000 {
        let out = s.process(0, 1.0);
        if i > 20_000 {
            lowest = lowest.min(out);
            highest = highest.max(out);
        }
    }
    println!("DC through +7: {lowest:.6}..{highest:.6} (span < 0.01, top within 0.01 of 1)");
    assert!(highest - lowest < 0.01, "no grain pulsing");
    assert!((highest - 1.0).abs() < 0.01, "and at its own level");
}

// --- the shimmer device -------------------------------------------------------------------------

/// The shimmer's parameter values: its defaults with `patch` over them.
fn shimmer_values(patch: &[(&str, f64)]) -> Vec<f64> {
    let mut p: Vec<f64> = shimmer::DEF.params.iter().map(|s| s.default).collect();
    for (k, v) in patch {
        let at = shimmer::DEF
            .params
            .iter()
            .position(|s| s.key == *k)
            .unwrap();
        p[at] = *v;
    }
    p
}

fn octave_in_tail(feedback: f64) -> f32 {
    let mut s = make_at(
        "shimmer",
        SR,
        N,
        &[
            ("shift", 12.0),
            ("feedback", feedback),
            ("size", 0.85),
            ("damping", 0.3),
            ("lowcut", 100.0),
            ("highcut", 12_000.0),
            ("width", 1.0),
            ("mix", 1.0),
        ],
    );
    let x = sine(500.0, 0.6, N);
    for _ in 0..6 {
        block(&mut s, &x, &x);
    }
    let silent = vec![0.0f32; N];
    let mut out = [Vec::new(), Vec::new()];
    for _ in 0..3 {
        out = block(&mut s, &silent, &silent);
    }
    magnitude_at(&out[0], 1000.0)
}

#[test]
fn shimmer_the_tail_climbs_an_octave() {
    let with_loop = octave_in_tail(0.7);
    let without = octave_in_tail(0.0);
    println!(
        "octave in the tail: feedback 0.7 = {with_loop:.6}, feedback 0 = {without:.6} (want > 4 x)"
    );
    assert!(
        with_loop > without * 4.0,
        "an octave appears that a plain reverb never makes"
    );
}

#[test]
fn shimmer_passes_and_the_tail_the_host_is_told() {
    let none = shimmer_values(&[("shift", 12.0), ("feedback", 0.0), ("size", 0.8)]);
    let more = shimmer_values(&[("shift", 12.0), ("feedback", 0.8), ("size", 0.8)]);
    let (p0, p1) = (shimmer::passes(&none), shimmer::passes(&more));
    println!("passes: feedback 0 -> {p0} (want 1), feedback 0.8 -> {p1} (want > 4)");
    assert_eq!(
        p0, 1,
        "with no feedback there is one pass - the sound itself"
    );
    assert!(p1 > 4, "more feedback is more rungs on the ladder");

    // The tail as the host reads it, through the bundle's `clap.tail`.
    let mut s = make_at(
        "shimmer",
        SR,
        512,
        &[("shift", 12.0), ("feedback", 0.0), ("size", 0.8)],
    );
    let silent = vec![0.0f32; 512];
    block(&mut s, &silent, &silent);
    let short = s.tail();
    apply(&mut s, &vec![("feedback", 0.8)]);
    block(&mut s, &silent, &silent);
    let long = s.tail();
    println!(
        "tail: feedback 0 -> {short:?} samples ({:.3} s by tail_seconds), feedback 0.8 -> {long:?} ({:.3} s)",
        shimmer::tail_seconds(&none),
        shimmer::tail_seconds(&more)
    );
    assert!(
        short.is_some() && long > short,
        "a longer tail the host is told about"
    );
}

#[test]
fn shimmer_mix_zero_leaves_the_signal_alone() {
    let n = 256;
    let mut s = make_at(
        "shimmer",
        SR,
        n,
        &[
            ("shift", 12.0),
            ("feedback", 0.9),
            ("size", 0.9),
            ("mix", 0.0),
        ],
    );
    let x: Vec<f32> = (0..n)
        .map(|i| 0.4 * (0.05 * i as f64).sin() as f32)
        .collect();
    let o = block(&mut s, &x, &x);
    let worst = o[0]
        .iter()
        .zip(&x)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    println!("mix 0: worst difference from the input {worst:e} (bound 1e-6)");
    assert!(
        worst < 1.0e-6,
        "mix at zero leaves the signal bit-for-bit alone"
    );
}

#[test]
fn shimmer_the_loop_does_not_run_away_at_maximum() {
    let mut s = make_at(
        "shimmer",
        SR,
        N,
        &[
            ("shift", 12.0),
            ("feedback", 0.92),
            ("size", 1.0),
            ("damping", 0.0),
            ("lowcut", 220.0),
            ("highcut", 7000.0),
            ("width", 1.0),
            ("mix", 1.0),
        ],
    );
    let x = sine(500.0, 0.9, N);
    block(&mut s, &x, &x);
    let silent = vec![0.0f32; N];
    let (mut early, mut at_three, mut at_eight) = (0.0f32, 0.0f32, 0.0f32);
    for pass in 0..=80 {
        let o = block(&mut s, &silent, &silent);
        let level = peak(&o[0]);
        match pass {
            3 => early = level,
            30 => at_three = level,
            80 => at_eight = level,
            _ => {}
        }
    }
    println!(
        "peaks: 0.3 s {early:.4}, 3 s {at_three:.4}, 8 s {at_eight:.4} (C++ measured 3.75 -> 2.37 -> 0.87)"
    );
    assert!(
        at_eight.is_finite(),
        "the loop stays finite at maximum feedback and size"
    );
    assert!(
        at_three < early,
        "it is already coming down after three seconds"
    );
    assert!(
        at_eight < early * 0.35,
        "and is most of the way gone by eight"
    );
    assert!(
        early < 20.0,
        "and it never gets absurdly louder than what went in"
    );
}
