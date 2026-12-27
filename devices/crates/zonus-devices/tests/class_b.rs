//! The class B criteria of the enhancer and the dimension, named before the work: the
//! enhancer's and dimension's filters are the cookbook's Butterworth, not the C++ device's, so beyond
//! the null test (`port.rs`, -80 dBFS) they are held to the analytic response and to the C++
//! device's levels. Latency and tail are held equal by `port.rs`'s identity check.

use zonus_dsp::biquad::{BUTTERWORTH_Q, Coefficients};

use crate::null::RATE;

/// A second-order Butterworth by the bilinear transform, prewarped at `fc`: its magnitude at `f`.
fn analytic(f: f64, fc: f64, high: bool) -> f64 {
    let w = (std::f64::consts::PI * f / RATE).tan() / (std::f64::consts::PI * fc / RATE).tan();
    let lp = 1.0 / (1.0 + w.powi(4)).sqrt();
    if high { w * w * lp } else { lp }
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

#[test]
fn class_b_filters_are_within_five_hundredths_of_a_db_of_the_analytic_butterworth() {
    // Each knob's extremes: the enhancer's HF (1-12 kHz) and LF (40-400 Hz), dimension's bass.
    let cases = [
        ("enhancer hf", 1000.0, true),
        ("enhancer hf", 12_000.0, true),
        ("enhancer lf", 40.0, false),
        ("enhancer lf", 400.0, false),
        ("dimension bass", 21.0, true),
        ("dimension bass", 400.0, true),
    ];
    let mut worst = 0.0f64;
    for (name, fc, high) in cases {
        let c = if high {
            Coefficients::high_pass(RATE, fc, BUTTERWORTH_Q)
        } else {
            Coefficients::low_pass(RATE, fc, BUTTERWORTH_Q)
        };
        let mut case_worst = 0.0f64;
        for k in 0..20 {
            let f = 20.0 * 1000f64.powf(k as f64 / 19.0);
            let (got, want) = (c.magnitude(RATE, f), analytic(f, fc, high));
            // Where the analytic response is far down, compare only what can be heard.
            if db(want) < -60.0 {
                continue;
            }
            case_worst = case_worst.max((db(got) - db(want)).abs());
        }
        println!("{name} at {fc} Hz: worst {case_worst:.5} dB from the analytic response");
        worst = worst.max(case_worst);
    }
    assert!(worst <= 0.05, "{worst} dB");
}
