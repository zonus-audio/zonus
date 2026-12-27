//! The class B criteria, held at engine level (the devices hold them again when they land):
//!
//! 1. the latency is the C++ `SpectralShifter::latencySamples` at every quality, at 44.1 and 48 kHz,
//!    to the sample — and the audio is delayed by exactly that;
//! 2. a band-limited sawtooth at 82.41, 110, 220 and 440 Hz shifted -12, -5, +7 and +12 semitones
//!    comes out at the pitch the C++ engine's output does, read with the same tracker (the McLeod
//!    `PitchTracker`), and inside the accuracy `Tests_SpectralShifter` states;
//! 3. its level after the latency is the C++ engine's;
//! 4. no allocation in `process`, `set_semitones` or `reset`, no NaN, and silence in is silence out.
//!
//! The C++ numbers are pinned from the frozen engine's own output: `SpectralShifter` compiled as the
//! bundle compiles it (Apple clang -O2, Accelerate), run over these signals at 48 kHz in blocks of
//! 256, measured through this file's measurements (`cpp_reference.rs` compares against such dumps
//! sample by sample when they are at hand).

use zonus_stretch::{Quality, SpectralShifter};

use crate::count_allocations;
use crate::signals::{
    SR, best_lag, cents, cents_text, chirp, make, measure_fundamental, quality_name, rms, run, saw,
    settled,
};

/// `latencySamples()` of the C++, printed by the reference harness.
const CPP_LATENCY: [(f64, Quality, usize); 6] = [
    (44_100.0, Quality::Standard, 5292),
    (44_100.0, Quality::Medium, 2646),
    (44_100.0, Quality::Low, 1323),
    (48_000.0, Quality::Standard, 5760),
    (48_000.0, Quality::Medium, 2880),
    (48_000.0, Quality::Low, 1440),
];

/// The C++ engine's sawtooth table: quality, source Hz, semitones, cents off the shifted pitch as
/// the tracker reads them (NaN: no hop passed 0.9 clarity), and the level after `settled` in dBFS.
#[rustfmt::skip]
const CPP_SAW: [(Quality, f64, f32, f64, f64); 48] = [
    (Quality::Standard, 82.41, -12.0, -0.26, -11.627),
    (Quality::Standard, 82.41, -5.0, 0.29, -10.949),
    (Quality::Standard, 82.41, 7.0, 0.26, -11.045),
    (Quality::Standard, 82.41, 12.0, 0.71, -11.111),
    (Quality::Standard, 110.00, -12.0, 0.10, -10.435),
    (Quality::Standard, 110.00, -5.0, 0.36, -10.951),
    (Quality::Standard, 110.00, 7.0, 0.46, -10.808),
    (Quality::Standard, 110.00, 12.0, 0.51, -10.891),
    (Quality::Standard, 220.00, -12.0, 0.35, -10.643),
    (Quality::Standard, 220.00, -5.0, 0.50, -10.821),
    (Quality::Standard, 220.00, 7.0, -0.35, -10.854),
    (Quality::Standard, 220.00, 12.0, 0.49, -10.951),
    (Quality::Standard, 440.00, -12.0, 0.48, -10.857),
    (Quality::Standard, 440.00, -5.0, 0.16, -10.939),
    (Quality::Standard, 440.00, 7.0, -0.87, -10.937),
    (Quality::Standard, 440.00, 12.0, -0.49, -11.089),
    (Quality::Medium, 82.41, -12.0, -0.79, -11.945),
    (Quality::Medium, 82.41, -5.0, f64::NAN, -12.100),
    (Quality::Medium, 82.41, 7.0, 0.97, -11.261),
    (Quality::Medium, 82.41, 12.0, 1.34, -11.191),
    (Quality::Medium, 110.00, -12.0, -0.68, -11.535),
    (Quality::Medium, 110.00, -5.0, 0.30, -11.095),
    (Quality::Medium, 110.00, 7.0, 1.26, -11.128),
    (Quality::Medium, 110.00, 12.0, 0.87, -10.915),
    (Quality::Medium, 220.00, -12.0, 0.32, -10.449),
    (Quality::Medium, 220.00, -5.0, 0.67, -10.959),
    (Quality::Medium, 220.00, 7.0, -0.17, -10.828),
    (Quality::Medium, 220.00, 12.0, 0.63, -10.915),
    (Quality::Medium, 440.00, -12.0, 0.65, -10.671),
    (Quality::Medium, 440.00, -5.0, 0.47, -10.847),
    (Quality::Medium, 440.00, 7.0, -0.82, -10.888),
    (Quality::Medium, 440.00, 12.0, -0.39, -11.000),
    (Quality::Low, 82.41, -12.0, 7.89, -11.340),
    (Quality::Low, 82.41, -5.0, -1391.28, -11.663),
    (Quality::Low, 82.41, 7.0, f64::NAN, -12.325),
    (Quality::Low, 82.41, 12.0, f64::NAN, -11.706),
    (Quality::Low, 110.00, -12.0, -4.25, -11.913),
    (Quality::Low, 110.00, -5.0, f64::NAN, -11.792),
    (Quality::Low, 110.00, 7.0, f64::NAN, -12.030),
    (Quality::Low, 110.00, 12.0, 3.32, -11.618),
    (Quality::Low, 220.00, -12.0, -1.18, -11.550),
    (Quality::Low, 220.00, -5.0, 0.53, -11.103),
    (Quality::Low, 220.00, 7.0, 1.68, -11.144),
    (Quality::Low, 220.00, 12.0, 1.17, -10.939),
    (Quality::Low, 440.00, -12.0, 0.70, -10.468),
    (Quality::Low, 440.00, -5.0, 0.80, -10.988),
    (Quality::Low, 440.00, 7.0, -0.65, -10.860),
    (Quality::Low, 440.00, 12.0, -0.08, -10.963),
];

/// How far a pitch reading may stand from the C++ engine's, in cents.
const PITCH_TOLERANCE_CENTS: f64 = 0.5;
/// How far a level may stand from the C++ engine's, in dB.
const LEVEL_TOLERANCE_DB: f64 = 0.1;

/// The accuracy `Tests_SpectralShifter` states for a sawtooth, per quality: low inside 9 cents at a
/// low E, medium inside 3.2 everywhere. It states 0.7 for standard; the C++ engine itself reads
/// -0.87 at 440 Hz up a fifth through the ported tracker, so 1.0 here.
fn stated_cents(q: Quality) -> f64 {
    match q {
        Quality::Low => 9.0,
        Quality::Medium => 3.2,
        Quality::Standard => 1.0,
    }
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-30).log10()
}

#[test]
fn the_latency_is_the_cpp_one_to_the_sample_and_the_audio_takes_it() {
    for (sr, q, cpp) in CPP_LATENCY {
        let mut s = make(sr, 0.0, q);
        let reported = s.latency_samples();
        // The C++ formula: the analysis latency (block - the window's peak) plus the synthesis
        // latency (the peak), which is the block, `(int) (rate * seconds)`.
        let (block, _) = SpectralShifter::block_and_interval(sr, q);
        let input = chirp(sr, 200.0, 2000.0, 4.0, 0.5);
        let out = run(&mut s, &input);
        let measured = best_lag(&input, &out, reported * 2);
        println!(
            "{sr:.0} Hz {:>8}: reported {reported} ({:.1} ms), C++ {cpp}, block {block}, measured delay {measured}",
            quality_name(q),
            reported as f64 * 1000.0 / sr
        );
        assert_eq!(reported, cpp, "the latency is the C++ one");
        assert_eq!(reported, block, "...which is the block");
        assert_eq!(
            measured, reported,
            "...and the audio is delayed by exactly that"
        );
    }
}

#[test]
fn a_sawtooth_lands_where_the_cpp_puts_it_at_the_cpp_level() {
    let sources = [82.41, 110.0, 220.0, 440.0];
    let signals: Vec<Vec<f32>> = sources.iter().map(|&hz| saw(SR, hz, 2.5, 0.5)).collect();
    let mut failures = Vec::new();
    let mut worst_pitch = 0.0f64;
    let mut worst_level = 0.0f64;
    for (q, src, st, cpp_cents, cpp_level) in CPP_SAW {
        let input = &signals[sources.iter().position(|&s| s == src).unwrap()];
        let mut s = make(SR, st, q);
        let out = run(&mut s, input);
        assert!(out.iter().all(|x| x.is_finite()), "no NaN");
        let from = settled(&s, SR);
        let want = src * 2f64.powf(st as f64 / 12.0);
        let got = measure_fundamental(&out, SR, from, from + SR as usize);
        let level = db(rms(&out, from, out.len()));

        let level_delta = level - cpp_level;
        worst_level = worst_level.max(level_delta.abs());
        // A case the C++ engine has a reading for, inside an octave: one it has none for (the
        // smeared low notes at the short windows) or a wrong-octave one is a case where the vocoder
        // is unstable, and the C++ against itself with one input sample moved by an ulp parts there
        // too — so its pitch is printed, not held.
        let stable = cpp_cents.is_finite() && cpp_cents.abs() < 100.0;
        let mut verdict = String::new();
        if stable {
            let ours = if got > 0.0 {
                cents(got, want)
            } else {
                f64::NAN
            };
            let delta = (ours - cpp_cents).abs();
            worst_pitch = worst_pitch.max(delta);
            if delta.is_nan() || delta > PITCH_TOLERANCE_CENTS {
                verdict += " PITCH";
            }
            if ours.abs() > stated_cents(q) && cpp_cents.abs() <= stated_cents(q) {
                verdict += " STATED";
            }
        }
        if level_delta.abs() > LEVEL_TOLERANCE_DB {
            verdict += " LEVEL";
        }
        println!(
            "{:>8} {src:6.2} Hz {st:+5.0} st: ours {:>9} C++ {:>9}   level ours {level:7.3} dB C++ {cpp_level:7.3} dB{}",
            quality_name(q),
            cents_text(got, want),
            if cpp_cents.is_finite() {
                format!("{cpp_cents:.1}c")
            } else {
                "--".into()
            },
            if verdict.is_empty() {
                String::new()
            } else {
                format!("  <-{verdict}")
            },
        );
        if !verdict.is_empty() {
            failures.push(format!("{} {src} {st}:{verdict}", quality_name(q)));
        }
    }
    println!(
        "worst pitch difference from the C++ {worst_pitch:.2} cents (allowed {PITCH_TOLERANCE_CENTS}), \
         worst level difference {worst_level:.3} dB (allowed {LEVEL_TOLERANCE_DB})"
    );
    assert!(failures.is_empty(), "outside the criteria: {failures:?}");
}

#[test]
fn nothing_on_the_audio_thread_allocates() {
    for q in Quality::ALL {
        let mut s = SpectralShifter::new();
        s.prepare(SR, 2, q, 512);
        let mut a = vec![0.1f32; 512];
        let mut b = vec![-0.1f32; 512];
        let first = count_allocations(|| s.process(&mut [&mut a[..], &mut b[..]], 512));
        let mut moving = 0;
        for k in 0..64 {
            let signal: Vec<f32> = (0..512)
                .map(|i| ((k * 512 + i) as f32 * 0.05).sin() * 0.5)
                .collect();
            a.copy_from_slice(&signal);
            b.copy_from_slice(&signal);
            moving += count_allocations(|| {
                s.set_semitones(k as f32 * 0.37 - 12.0);
                s.set_preserve_formants(k % 2 == 0);
                s.process(&mut [&mut a[..], &mut b[..]], 512);
                if k == 40 {
                    s.reset();
                }
            });
        }
        // A block longer than the prepared one is split, not grown into.
        let mut long = vec![0.2f32; 2000];
        let oversized = count_allocations(|| s.process_mono(&mut long));
        println!(
            "{:>8}: the first block after prepare {first}, 64 blocks with the shift, formants and a reset moving {moving}, an oversized block {oversized}",
            quality_name(q)
        );
        assert_eq!((first, moving, oversized), (0, 0, 0), "nothing allocates");
    }
}

#[test]
fn silence_in_is_silence_out_and_nothing_is_nan() {
    for q in Quality::ALL {
        // Silence from the start: exactly zero.
        let mut s = make(SR, 7.0, q);
        let quiet = run(&mut s, &vec![0.0; SR as usize * 2]);
        let loudest = quiet.iter().fold(0.0f32, |m, x| m.max(x.abs()));

        // A loud, harsh signal, then silence: finite throughout, and once the tail has played out
        // (the engine passes silence through after two blocks of it) exactly zero again.
        let mut s = make(SR, 12.0, q);
        let mut input = saw(SR, 55.0, 1.0, 0.99);
        input.extend((0..SR as usize).map(|i| if i % 97 == 0 { 0.99 } else { -0.5 }));
        let tail_from = input.len();
        input.extend(std::iter::repeat_n(0.0, SR as usize * 2));
        let out = run(&mut s, &input);
        let finite = out.iter().all(|x| x.is_finite());
        let quiet_from =
            tail_from + s.latency_samples() * 2 + SpectralShifter::block_and_interval(SR, q).0 * 2;
        let after = out[quiet_from..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        println!(
            "{:>8}: silence in -> peak {loudest:e}; after a loud signal: finite {finite}, peak {after:e} from {:.2} s",
            quality_name(q),
            quiet_from as f64 / SR
        );
        assert_eq!(loudest, 0.0, "silence in is silence out");
        assert!(finite, "no NaN or infinity");
        assert_eq!(after, 0.0, "the tail ends in silence");
    }
}
