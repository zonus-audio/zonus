//! Native Amp behaviour through its processor.

use zonus_device_sdk::Processor;
use zonus_devices::amp::{self, Amp, triode_stage};

const SR: f64 = 48_000.0;

/// `x`'s amplitude at `hz` by correlation (the C++ `amplitudeAt`).
fn amplitude_at(x: &[f32], hz: f64) -> f64 {
    let w = std::f64::consts::TAU * hz / SR;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        re += f64::from(*v) * (w * i as f64).cos();
        im += f64::from(*v) * (w * i as f64).sin();
    }
    2.0 * re.hypot(im) / x.len().max(1) as f64
}

fn db(v: f64) -> f64 {
    20.0 * v.max(1e-12).log10()
}

/// Where a tone at `f0` folds back at 48 kHz, away from its own harmonics (the C++ test's bins).
fn alias_bins(f0: f64) -> Vec<f64> {
    (5..=40)
        .filter_map(|n| {
            let mut f = (f64::from(n) * f0) % SR;
            if f > SR * 0.5 {
                f = SR - f;
            }
            if !(200.0..=SR * 0.45).contains(&f) {
                return None;
            }
            ((f - (f / f0).round() * f0).abs() > 250.0).then_some(f)
        })
        .collect()
}

/// The worst alias line relative to the fundamental, dB.
fn alias_floor_db(out: &[f32], f0: f64) -> f64 {
    let fundamental = amplitude_at(out, f0);
    let worst = alias_bins(f0)
        .iter()
        .map(|hz| amplitude_at(out, *hz))
        .fold(0.0, f64::max);
    db(worst / fundamental.max(1e-9))
}

/// The parameters' values with `settings` over the defaults (a C++ `applyPreset`).
fn values(settings: &[(&str, f32)]) -> Vec<f64> {
    amp::DEF
        .params
        .iter()
        .map(|s| {
            settings
                .iter()
                .find(|(k, _)| *k == s.key)
                .map_or(s.default, |(_, v)| s.sanitise(f64::from(*v)))
        })
        .collect()
}

/// An amp prepared at 48 kHz for blocks of `block` (the C++ `makeAmp`).
fn make_amp(block: usize) -> Amp {
    let mut a = Amp::default();
    a.configure(2);
    a.activate(SR, block as u32);
    a
}

/// A sine through, both channels, keeping the left's second half (the C++ `sineThrough`).
fn sine_through(a: &mut Amp, p: &[f64], hz: f64, peak: f32, seconds: f64) -> Vec<f32> {
    let block = 256;
    let total = (seconds * SR) as usize;
    let inc = std::f64::consts::TAU * hz / SR;
    let mut phase = 0.0f64;
    let mut out = Vec::new();
    let mut at = 0;
    while at < total {
        let mut l = vec![0.0f32; block];
        for v in &mut l {
            phase += inc;
            *v = peak * phase.sin() as f32;
        }
        let mut chans = vec![l.clone(), l];
        a.render(&mut chans, p);
        if at > total / 2 {
            out.extend_from_slice(&chans[0]);
        }
        at += block;
    }
    out
}

fn sine_with(settings: &[(&str, f32)], hz: f64, peak: f32, seconds: f64) -> (Vec<f32>, Amp) {
    let mut a = make_amp(256);
    let out = sine_through(&mut a, &values(settings), hz, peak, seconds);
    (out, a)
}

fn peak_of(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |p, v| p.max(v.abs()))
}

/// The tone controls at noon, everywhere below unless a test is about them.
fn base(gain: f32, master: f32) -> Vec<(&'static str, f32)> {
    vec![
        ("gain", gain),
        ("master", master),
        ("bass", 5.0),
        ("mid", 5.0),
        ("treble", 5.0),
        ("presence", 4.0),
        ("output", 0.0),
    ]
}

#[test]
fn the_gain_control_is_the_difference_between_clean_and_dirty() {
    let thd = |x: &[f32]| {
        let (a1, a2, a3) = (
            amplitude_at(x, 220.0),
            amplitude_at(x, 440.0),
            amplitude_at(x, 660.0),
        );
        a2.hypot(a3) / a1.max(1e-9)
    };
    let (c, _) = sine_with(&base(0.5, 3.0), 220.0, 0.05, 1.0);
    let (d, _) = sine_with(&base(9.0, 5.0), 220.0, 0.25, 1.0);
    let (clean, dirty) = (thd(&c), thd(&d));
    println!(
        "clean THD {clean:.4}, dirty THD {dirty:.4}, peaks {:.3} / {:.3}",
        peak_of(&c),
        peak_of(&d)
    );
    assert!(dirty > clean * 4.0, "{clean} to {dirty}");
}

#[test]
fn the_preamp_adds_even_harmonics_and_the_power_amp_odd() {
    let ratio = |x: &[f32]| amplitude_at(x, 440.0) / amplitude_at(x, 660.0).max(1e-9);
    let (p, _) = sine_with(&base(9.0, 1.0), 220.0, 0.25, 1.0);
    let (q, _) = sine_with(&base(2.0, 10.0), 220.0, 0.25, 1.0);
    let (pre, power) = (ratio(&p), ratio(&q));
    println!("preamp H2/H3 {pre:.3}, power H2/H3 {power:.3}");
    assert!(pre > power);
}

#[test]
fn the_tone_stack_is_inside_the_amplifier_not_after_it() {
    // Below saturation on both sides: the power drive tops out at 1.
    let at = |tone: f32| {
        let (_, a) = sine_with(
            &[
                ("gain", 2.0),
                ("master", 2.0),
                ("bass", tone),
                ("mid", tone),
                ("treble", tone),
                ("output", 0.0),
            ],
            220.0,
            0.03,
            1.0,
        );
        a.power_drive()
    };
    let (dark, open) = (at(0.0), at(10.0));
    println!("power drive: stack shut {dark:.4}, stack open {open:.4}");
    assert!(open > dark * 1.5);
}

#[test]
fn presence_lifts_the_top_end_by_taking_it_out_of_the_feedback_loop() {
    let at = |presence: f32| {
        let (x, _) = sine_with(
            &[
                ("gain", 2.0),
                ("master", 4.0),
                ("presence", presence),
                ("bass", 5.0),
                ("mid", 5.0),
                ("treble", 5.0),
            ],
            3000.0,
            0.02,
            1.0,
        );
        amplitude_at(&x, 3000.0)
    };
    let (low, high) = (at(0.0), at(10.0));
    println!(
        "presence 0 -> {low:.4}, presence 10 -> {high:.4} ({:.2} dB)",
        db(high / low.max(1e-9))
    );
    assert!(high > low * 1.1);
}

#[test]
fn the_low_input_is_a_cleaner_amplifier_not_a_quieter_one() {
    // Across the first seven harmonics: two alone are not monotonic with drive.
    let thd = |x: &[f32]| {
        let sum: f64 = (2..=8)
            .map(|h| amplitude_at(x, 220.0 * f64::from(h)).powi(2))
            .sum();
        sum.sqrt() / amplitude_at(x, 220.0).max(1e-9)
    };
    let at = |jack: f32, peak: f32| {
        let (x, _) = sine_with(
            &[
                ("gain", 3.0),
                ("master", 3.0),
                ("input", jack),
                ("bass", 5.0),
                ("mid", 5.0),
                ("treble", 5.0),
            ],
            220.0,
            peak,
            1.0,
        );
        thd(&x)
    };
    let (hi, lo, lo_doubled) = (at(0.0, 0.10), at(1.0, 0.10), at(1.0, 0.20));
    println!("high@0.10 {hi:.4}, low@0.10 {lo:.4}, low@0.20 {lo_doubled:.4}");
    assert!(lo < hi * 0.8, "the Low jack is the cleaner amplifier");
    assert!(
        (lo_doubled - hi).abs() < hi * 0.15,
        "twice the signal into Low lands where High was"
    );
}

#[test]
fn eight_times_oversampling_leaves_less_aliasing_than_two() {
    // 3111 Hz is incommensurate with the rate, so the folds land where they can be seen.
    let f0 = 3111.0;
    let floor = |os: f32| {
        let (x, _) = sine_with(
            &[
                ("gain", 9.0),
                ("master", 8.0),
                ("os", os),
                ("bass", 5.0),
                ("mid", 5.0),
                ("treble", 7.0),
            ],
            f0,
            0.3,
            1.0,
        );
        alias_floor_db(&x, f0)
    };
    let (at2, at8) = (floor(0.0), floor(2.0));
    println!("alias floor 2x {at2:.1} dB, 8x {at8:.1} dB");
    assert!(at8 < at2);
}

#[test]
fn driven_hard_at_every_extreme_it_stays_bounded_and_under_full_scale() {
    let mut worst = (0.0f32, String::new());
    for hz in [82.0, 440.0, 1000.0, 2000.0] {
        for g in [0.0f32, 5.0, 10.0] {
            for mv in [0.0f32, 5.0, 10.0] {
                for tone in [0.0f32, 5.0, 10.0] {
                    let (x, _) = sine_with(
                        &[
                            ("gain", g),
                            ("master", mv),
                            ("bass", tone),
                            ("mid", tone),
                            ("treble", tone),
                            ("presence", tone),
                            ("resonance", tone),
                        ],
                        hz,
                        0.9,
                        0.5,
                    );
                    let p = peak_of(&x);
                    if p.is_nan() || p > worst.0 {
                        worst = (p, format!("{hz} Hz, gain {g}, master {mv}, tone {tone}"));
                    }
                }
            }
        }
    }
    println!(
        "worst peak across the extremes {:.3} ({:.2} dBFS) at {}",
        worst.0,
        20.0 * worst.0.log10(),
        worst.1
    );
    assert!(worst.0.is_finite(), "bounded");
    assert!(worst.0 < 1.0, "never over 0 dBFS");
}

#[test]
fn the_grid_side_is_a_bend_and_the_cutoff_side_a_wall() {
    let mut st = triode_stage::TriodeStage::default();
    st.prepare(SR);
    st.set(triode_stage::Design {
        gain: 30.0,
        bias: 1.0,
        headroom: 1.2,
        ..triode_stage::Design::default()
    });
    // Driven a full headroom past the limit: no two neighbours equal, the slope never zero.
    let (mut repeats, mut min_slope) = (0, f32::MAX);
    let mut prev = st.curve(1.0);
    for i in 1..=2000 {
        let y = st.curve(1.0 + 1.5 * i as f32 / 2000.0);
        if y == prev {
            repeats += 1;
        }
        min_slope = min_slope.min((y - prev).abs());
        prev = y;
    }
    println!("past the grid limit: {repeats} repeated values in 2000, least step {min_slope:e}");
    assert_eq!(repeats, 0);
    assert!(min_slope > 0.0);
    let (deep1, deep2) = (st.curve(-3.0), st.curve(-6.0));
    println!("below cutoff: {deep1} and {deep2}");
    assert_eq!(
        deep1, deep2,
        "below cutoff it is flat: a triode really does stop"
    );

    // The asymmetry the amplifier is built on: about 8x at bias 0.3 (measured at +/- headroom
    // it reads more, as the C++ test notes), about 2x at bias 1.0.
    let swing = |bias: f32, headroom: f32| {
        let mut t = triode_stage::TriodeStage::default();
        t.prepare(SR);
        t.set(triode_stage::Design {
            gain: 1.0,
            bias,
            headroom,
            ..triode_stage::Design::default()
        });
        let up = (t.curve(headroom) - t.curve(0.0)).abs();
        let down = (t.curve(-headroom) - t.curve(0.0)).abs();
        up / down.max(1e-6)
    };
    let (cold, warm) = (swing(0.30, 1.6), swing(1.00, 1.2));
    println!("asymmetry: cold bias 0.3 -> {cold:.2}x, warm bias 1.0 -> {warm:.2}x");
    assert!(cold > 5.0);
    assert!(warm > 1.8 && warm < 2.6);
}

#[test]
fn the_output_trim_is_a_pure_scale_outside_every_nonlinearity() {
    let (db_a, db_b) = (0.0f32, -12.0f32);
    let render = |out_db: f32| {
        sine_with(
            &[("gain", 8.0), ("master", 7.0), ("output", out_db)],
            440.0,
            0.5,
            0.5,
        )
        .0
    };
    let (xa, xb) = (render(db_a), render(db_b));
    let ratio = zonus_devices::db::db_to_gain(db_b - db_a);
    let ref_peak = peak_of(&xa);
    let worst = xa
        .iter()
        .zip(&xb)
        .map(|(a, b)| f64::from((b - a * ratio).abs() / ref_peak.max(1e-6)))
        .fold(0.0, f64::max);
    println!("reference peak {ref_peak:.4}, worst relative difference {worst:e}");
    assert!(ref_peak > 0.05, "a real signal");
    assert!(worst < 1e-5);
}

#[test]
fn the_registry_makes_one_by_id() {
    let def = zonus_devices::DEVICES.iter().find(|d| d.id == "amp");
    println!("amp in the registry: {:?}", def.map(|d| d.name));
    assert_eq!(def.map(|d| d.name), Some("Amp"));
}
