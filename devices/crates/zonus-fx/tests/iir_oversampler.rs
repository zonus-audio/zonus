//! The polyphase IIR half-band and its oversampler against what the published design promises:
//! an elliptic half-band is power complementary and equiripple in its stopband, its branches are
//! in phase in the passband and opposed in the stopband (a quarter turn apart at a quarter of the
//! rate), the cascade's latency is whole, and a pass up and down is flat in the passband. Each
//! assertion prints the numbers it compares. Against the C++ device: `zonus-devices`'
//! `tests/saturation.rs`.

use zonus_fx::iir_oversampler::{IirOversampler, MAX_QUALITY, latency_of, stage_delays};
use zonus_fx::polyphase_iir::{HalfBandSpec, branch_phases, elliptic_coefficients, response};

fn db_of(re: f64, im: f64) -> f64 {
    10.0 * (re * re + im * im).max(1e-300).log10()
}

/// Each design, with the stopband depth it is held to (its measured attenuation, floored to a
/// whole dB). The passband ripple and the branches' phase follow from that depth: a power
/// complementary half-band's ripple is `-10 log10(1 - 10^(-A/10))` dB, and where its stopband is
/// `A` dB down its branches are within `2 * 10^(-A/20)` radians of opposed.
fn designs() -> Vec<(&'static str, HalfBandSpec, f64)> {
    vec![
        ("2x up", MAX_QUALITY[0].up, 93.0),
        ("2x down", MAX_QUALITY[0].down, 85.0),
        ("4x up", MAX_QUALITY[1].up, 86.0),
        ("4x down", MAX_QUALITY[1].down, 76.0),
        ("8x up", MAX_QUALITY[2].up, 70.0),
        ("8x down", MAX_QUALITY[2].down, 57.0),
    ]
}

fn ripple_bound_db(depth: f64) -> f64 {
    -10.0 * (1.0 - 10f64.powf(-depth / 10.0)).log10()
}

fn phase_bound(depth: f64) -> f64 {
    2.0 * 10f64.powf(-depth / 20.0)
}

/// The response's dB at `count + 1` points from `from` to `to` (fractions of the higher rate).
fn sweep(c: &[f64], from: f64, to: f64, count: usize) -> Vec<f64> {
    (0..=count)
        .map(|i| {
            let f = from + (to - from) * i as f64 / count as f64;
            let (re, im) = response(c, f);
            db_of(re, im)
        })
        .collect()
}

#[test]
fn each_half_band_is_power_complementary() {
    for (name, spec, _) in designs() {
        let c = elliptic_coefficients(spec);
        let mut worst = 0.0f64;
        for i in 0..=500 {
            let f = 0.5 * i as f64 / 500.0;
            let (a, b) = (response(&c, f), response(&c, 0.5 - f));
            let sum = a.0 * a.0 + a.1 * a.1 + b.0 * b.0 + b.1 * b.1;
            worst = worst.max((sum - 1.0).abs());
        }
        println!("{name} {spec:?}: |H(f)|^2 + |H(1/2 - f)|^2 is 1 within {worst:.2e}");
        assert!(worst < 1e-12, "{name}: {worst}");
    }
}

#[test]
fn each_half_band_is_flat_in_its_passband_and_equiripple_in_its_stopband() {
    for (name, spec, depth) in designs() {
        let c = elliptic_coefficients(spec);
        let edge = spec.transition / 2.0;
        let pass = sweep(&c, 0.0, 0.25 - edge, 2000);
        let ripple = pass.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let stop = sweep(&c, 0.25 + edge, 0.5, 4000);
        let attenuation = -stop.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        // The equiripple stopband: its local maxima all reach the same depth.
        let peaks: Vec<f64> = stop
            .windows(3)
            .filter(|w| w[1] > w[0] && w[1] >= w[2])
            .map(|w| w[1])
            .collect();
        let spread = peaks.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
            - peaks.iter().cloned().fold(f64::INFINITY, f64::min);
        let bound = ripple_bound_db(depth);
        println!(
            "{name} {spec:?}: passband ripple {ripple:.2e} dB (bound {bound:.2e}), stopband \
             {attenuation:.2} dB down (held to {depth}), {} stopband peaks within {spread:.4} dB",
            peaks.len()
        );
        assert!(ripple < bound, "{name}: ripple {ripple} dB");
        assert!(attenuation > depth, "{name}: {attenuation} dB");
        assert!(
            peaks.len() >= spec.sections - 1,
            "{name}: {} peaks",
            peaks.len()
        );
        assert!(spread < 0.05, "{name}: peaks spread {spread} dB");
        // At a quarter of the rate, the half-band is exactly half power.
        let (re, im) = response(&c, 0.25);
        let quarter = db_of(re, im);
        println!("  at 1/4: {quarter:.6} dB (want -3.0103)");
        assert!((quarter + 10.0 * 2f64.log10()).abs() < 1e-9);
    }
}

#[test]
fn the_branches_are_in_phase_in_the_passband_and_opposed_in_the_stopband() {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    let wrap = |p: f64| (p + PI).rem_euclid(TAU) - PI;
    for (name, spec, depth) in designs() {
        let c = elliptic_coefficients(spec);
        let edge = spec.transition / 2.0;
        let diff = |f: f64| {
            let (a, b) = branch_phases(&c, f);
            wrap(a - b)
        };
        let pass = (0..=200)
            .map(|i| diff((0.25 - edge) * i as f64 / 200.0).abs())
            .fold(0.0f64, f64::max);
        let stop = (0..=200)
            .map(|i| (PI - diff(0.25 + edge + (0.25 - edge) * i as f64 / 200.0).abs()).abs())
            .fold(0.0f64, f64::max);
        let quarter = diff(0.25).abs();
        let bound = phase_bound(depth);
        println!(
            "{name}: branches {pass:.2e} rad apart in the passband, {stop:.2e} from opposed in \
             the stopband (bound {bound:.2e}), {quarter:.6} rad at 1/4 (want {FRAC_PI_2:.6})"
        );
        assert!(pass < bound && stop < bound);
        assert!((quarter - FRAC_PI_2).abs() < 1e-9);
    }
}

#[test]
fn the_latency_is_whole_as_the_cpp_reports_it() {
    for (stages, want) in [
        (&MAX_QUALITY[..1], 4u32),
        (&MAX_QUALITY[..2], 6),
        (&MAX_QUALITY[..3], 6),
    ] {
        let (latency, fraction) = latency_of(stages);
        println!(
            "{}x: stage delays {:?}, latency {latency} (C++ {want}), Thiran delay {fraction:.6}",
            1 << stages.len(),
            stage_delays(stages)
        );
        assert_eq!(latency, want);
        assert!(fraction > 0.0 && fraction < 2.0);
    }
}

/// A pass up and down of an impulse (unity, nothing done at the higher rate), base-rate samples.
fn round_trip_impulse(stages: usize, n: usize) -> Vec<f32> {
    let mut os = IirOversampler::new(&MAX_QUALITY[..stages], 1, n);
    let mut x = vec![0.0f32; n];
    x[0] = 1.0;
    os.up(0, &x);
    let mut y = vec![0.0f32; n];
    os.down(0, &mut y);
    y
}

/// The response of `h` at `f` (fraction of its rate): (dB, group delay in samples).
fn analyse(h: &[f32], f: f64) -> (f64, f64) {
    let w = std::f64::consts::TAU * f;
    let (mut re, mut im, mut nre, mut nim) = (0.0, 0.0, 0.0, 0.0);
    for (i, v) in h.iter().enumerate() {
        let (s, c) = (w * i as f64).sin_cos();
        let v = f64::from(*v);
        re += v * c;
        im -= v * s;
        nre += i as f64 * v * c;
        nim -= i as f64 * v * s;
    }
    let p = re * re + im * im;
    (10.0 * p.log10(), (nre * re + nim * im) / p)
}

#[test]
fn a_pass_up_and_down_is_flat_and_delayed_by_the_latency() {
    for stages in [1, 2, 3] {
        let h = round_trip_impulse(stages, 4096);
        let latency = f64::from(latency_of(&MAX_QUALITY[..stages]).0);
        let (dc, delay) = analyse(&h, 1e-4);
        let flat = (1..=40)
            .map(|i| analyse(&h, 0.43 * i as f64 / 40.0).0.abs())
            .fold(0.0f64, f64::max);
        println!(
            "{}x: DC {dc:.6} dB, delay {delay:.4} samples (latency {latency}), within {flat:.2e} dB \
             of flat to 0.43 of the rate",
            1 << stages
        );
        assert!(dc.abs() < 1e-4);
        assert!((delay - latency).abs() < 0.01);
        assert!(flat < 0.001);
    }
}

#[test]
fn interpolating_keeps_the_signal_and_rejects_its_image() {
    // A 3 kHz sine at 48 kHz raised four times: at 192 kHz its images (45, 51, 93, 99 kHz) are
    // the stopbands' work; the sine itself comes through at its own level.
    let n = 8192;
    let mut os = IirOversampler::new(&MAX_QUALITY[..2], 1, n);
    let x: Vec<f32> = (0..n)
        .map(|i| (std::f64::consts::TAU * 3000.0 * i as f64 / 48_000.0).sin() as f32)
        .collect();
    let high = os.up(0, &x).to_vec();
    let tail = &high[4 * 2048..];
    let level = |hz: f64| {
        let w = std::f64::consts::TAU * hz / 192_000.0;
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in tail.iter().enumerate() {
            let win = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / tail.len() as f64).cos();
            re += f64::from(*v) * win * (w * i as f64).cos();
            im += f64::from(*v) * win * (w * i as f64).sin();
        }
        20.0 * ((re * re + im * im).sqrt() * 4.0 / tail.len() as f64).log10()
    };
    let signal = level(3000.0);
    let images = [45_000.0, 51_000.0, 93_000.0, 99_000.0].map(level);
    println!("3 kHz at {signal:.3} dB, its images at {images:.1?} dB");
    assert!(signal.abs() < 0.05);
    assert!(images.iter().all(|i| *i < signal - 70.0));
}
