//! The loudness meter's C++ tests (`Tests_LoudnessMeter.cpp`) and its true peak's criterion.
//! The audio passes through bit-identical to the frozen C++ in every null case (`port.rs`). A test instance has no metering, so the readings
//! are held through the blocks the device runs: `zonus_dsp::loudness::LoudnessMeter` (held to the
//! C++ class to the bit by zonus-dsp's own tests) and the device's `TruePeak`.

use zonus_devices::loudness::{TruePeak, true_peak_db};
use zonus_dsp::loudness::{LoudnessMeter, k_weighting};

use crate::null::{open, rust_bundle};

const SR: f64 = 48_000.0;

/// `seconds` of a stereo sine of peak `peak` at `hz`, both channels the same, in blocks of `block`.
fn sine_blocks(hz: f64, peak: f32, seconds: f64, block: usize, phase: f64) -> Vec<Vec<f32>> {
    let total = (seconds * SR) as usize;
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < total {
        let n = block.min(total - i);
        out.push(
            (0..n)
                .map(|k| {
                    peak * (std::f64::consts::TAU * hz * (i + k) as f64 / SR + phase).sin() as f32
                })
                .collect(),
        );
        i += n;
    }
    out
}

fn gain_db(stages: &[[f64; 5]; 2], hz: f64) -> f64 {
    let w = std::f64::consts::TAU * hz / SR;
    let mut mag = 1.0;
    for c in stages {
        // |b0 + b1 z^-1 + b2 z^-2| / |1 + a1 z^-1 + a2 z^-2|
        let num = (
            c[0] + c[1] * (-w).cos() + c[2] * (-2.0 * w).cos(),
            c[1] * (-w).sin() + c[2] * (-2.0 * w).sin(),
        );
        let den = (
            1.0 + c[3] * (-w).cos() + c[4] * (-2.0 * w).cos(),
            c[3] * (-w).sin() + c[4] * (-2.0 * w).sin(),
        );
        mag *= num.0.hypot(num.1) / den.0.hypot(den.1);
    }
    20.0 * mag.log10()
}

#[test]
fn the_k_weighting_is_the_norms() {
    // BS.1770-4, tables 1 and 2, at 48 kHz.
    let norm = [
        [
            1.53512485958697,
            -2.69169618940638,
            1.19839281085285,
            -1.69065929318241,
            0.73248077421585,
        ],
        [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621],
    ];
    let k = k_weighting(SR);
    for (st, (got, want)) in [k.shelf, k.high_pass].iter().zip(&norm).enumerate() {
        let worst = got
            .iter()
            .zip(want)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        println!("stage {}: {got:?}, worst {worst:.3e}", st + 1);
        assert!(worst < 1.0e-12);
    }
    let at997 = gain_db(&[k.shelf, k.high_pass], 997.0);
    println!("the K-weighting at 997 Hz: {at997:.4} dB (BS.1770: +0.691)");
    assert!((at997 - 0.691).abs() < 0.001);
}

#[test]
fn a_sine_reads_what_the_norm_says() {
    let want = 10.0 * (2.0f64 * 0.5 * 0.5 / 2.0).log10();
    for hz in [997.0, 1000.0] {
        let mut m = LoudnessMeter::new();
        m.prepare(SR);
        for b in sine_blocks(hz, 0.5, 4.0, 512, 0.0) {
            m.process(&[&b, &b], b.len());
        }
        let (mom, st, integ) = (
            f64::from(m.momentary_lufs()),
            f64::from(m.short_term_lufs()),
            f64::from(m.integrated_lufs()),
        );
        let tol = if hz == 997.0 { 0.005 } else { 0.01 };
        println!(
            "{hz} Hz: momentary {mom:.3}, short-term {st:.3}, integrated {integ:.3} (want {want:.3})"
        );
        assert!((mom - want).abs() < tol && (st - want).abs() < tol);
        assert!((integ - want).abs() < 0.05);
    }
}

#[test]
fn the_device_passes_the_audio_through_untouched() {
    let mut d = open(&rust_bundle(), "loudness");
    let mut worst = 0.0f32;
    for b in sine_blocks(997.0, 0.5, 4.0, 512, 0.0) {
        let o = d
            .run(&zonus_device_testkit::Input {
                main: &[b.clone(), b.clone()],
                sidechains: &[],
                params: &[],
                notes: &[],
                midi: &[],
            })
            .main;
        for c in &o {
            for (x, y) in c.iter().zip(&b) {
                worst = worst.max((x - y).abs());
            }
        }
    }
    println!("worst difference {worst}");
    assert_eq!(worst, 0.0);
}

/// Criterion 3: sines at -6 dBFS at four phases read within +0.2 / -0.5 dB of their amplitude, never
/// below their sample peak; mono and multichannel the sample peak.
#[test]
fn class_b_true_peak_within_its_window_of_the_sines_amplitude() {
    let amp = 10f32.powf(-6.0 / 20.0);
    let mut worst = (0.0f64, 0.0f64);
    for hz in [997.0, 5_000.0, 10_000.0, 15_000.0, 19_000.0] {
        for q in 0..4 {
            let phase = std::f64::consts::FRAC_PI_4 * f64::from(q) / 2.0 + 0.3;
            let mut tp = TruePeak::default();
            let (mut peak, mut sample_peak) = (0.0f32, 0.0f32);
            // The first 50 ms are run but not read: the sine starts with a step, and the
            // interpolator rings over a step as any band-limited one does.
            for (k, b) in sine_blocks(hz, amp, 0.25, 480, phase).iter().enumerate() {
                let p = tp.measure(&[b, b]);
                if k >= 5 {
                    peak = peak.max(p);
                    sample_peak = b.iter().fold(sample_peak, |m, x| m.max(x.abs()));
                }
            }
            let off = f64::from(true_peak_db(peak)) - -6.0;
            println!(
                "{hz:>6} Hz, phase {phase:.3}: {:.3} dBTP ({off:+.3} dB), sample peak {:.3} dB",
                true_peak_db(peak),
                true_peak_db(sample_peak)
            );
            worst = (worst.0.max(off), worst.1.min(off));
            assert!((-0.5..=0.2).contains(&off), "{hz} Hz at phase {phase}");
            assert!(peak >= sample_peak, "never below the sample peak");
        }
    }
    println!(
        "worst over, worst under: {:+.3}, {:+.3} dB",
        worst.0, worst.1
    );
    // The hard case the phases above cannot make: a quarter of the rate at 45 degrees, where every
    // sample lands at 0.707 of the peak (-3 dB under it) and only the interpolation finds it.
    let mut tp = TruePeak::default();
    let (mut peak, mut sample_peak) = (0.0f32, 0.0f32);
    for (k, b) in sine_blocks(12_000.0, amp, 0.25, 480, std::f64::consts::FRAC_PI_4)
        .iter()
        .enumerate()
    {
        let p = tp.measure(&[b, b]);
        if k >= 5 {
            peak = peak.max(p);
            sample_peak = b.iter().fold(sample_peak, |m, x| m.max(x.abs()));
        }
    }
    let off = f64::from(true_peak_db(peak)) + 6.0;
    println!(
        "12 kHz at 45 degrees: {:.3} dBTP ({off:+.3} dB), sample peak {:.3} dB",
        true_peak_db(peak),
        true_peak_db(sample_peak)
    );
    assert!((-0.5..=0.2).contains(&off));
    let mono = sine_blocks(10_000.0, amp, 0.1, 480, 0.3);
    let mut tp = TruePeak::default();
    let (mut peak, mut sample_peak) = (0.0f32, 0.0f32);
    for b in &mono {
        peak = peak.max(tp.measure(&[b]));
        sample_peak = b.iter().fold(sample_peak, |m, x| m.max(x.abs()));
    }
    println!("mono: {peak} against its sample peak {sample_peak}");
    assert_eq!(peak, sample_peak);
}
