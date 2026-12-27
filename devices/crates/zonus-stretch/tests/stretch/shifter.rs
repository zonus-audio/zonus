//! `devices/tests/Tests_SpectralShifter.cpp`, ported check by check, and the shifter's checks of
//! `Tests_RtSafety.cpp` ("a spectral shifter's first block after prepare"). The C++ test's two
//! tables are printed, as there; each assertion prints the numbers it compares.

use zonus_stretch::{Quality, SpectralShifter};

use crate::count_allocations;
use crate::signals::{
    BLOCK, SR, best_lag, cents, cents_text, chirp, make, measure_fundamental, measure_hz,
    quality_name, rms, run, saw, settled, sine,
};

/// How in tune, and at what price: the C++ test's two tables — a sine through zero crossings, a
/// sawtooth through the tracker — at its sources and intervals. Printed rather than asserted, as in
/// the C++: the question is which window a device needs.
#[test]
fn the_tuning_tables() {
    let sources = [82.0, 110.0, 220.0, 440.0];
    let intervals = [-12.0f32, -0.25, 7.0, 12.0];
    for (material, rich) in [
        ("a pure sine (zero crossings)", false),
        ("a sawtooth (McLeod tracker)", true),
    ] {
        println!("    ======= {material} =======");
        let signals: Vec<Vec<f32>> = sources
            .iter()
            .map(|&hz| {
                if rich {
                    saw(SR, hz, 2.5, 0.5)
                } else {
                    sine(SR, hz, 2.5, 0.5)
                }
            })
            .collect();
        for q in [Quality::Low, Quality::Medium, Quality::Standard] {
            let probe = make(SR, 0.0, q);
            println!(
                "    --- {} ({:.1} ms) ---",
                quality_name(q),
                probe.latency_samples() as f64 * 1000.0 / SR
            );
            for (src, input) in sources.iter().zip(&signals) {
                let mut line = format!("      {src:.0} Hz:");
                for iv in intervals {
                    let mut s = make(SR, iv, q);
                    let out = run(&mut s, input);
                    let from = settled(&s, SR);
                    let got = if rich {
                        measure_fundamental(&out, SR, from, from + SR as usize)
                    } else {
                        measure_hz(&out, SR, from, from + SR as usize)
                    };
                    let want = src * 2f64.powf(iv as f64 / 12.0);
                    line += &format!("  {iv:.0}st={}", cents_text(got, want));
                }
                println!("{line}");
            }
        }
    }
}

/// The interval asked for is the interval that comes out: an 880 Hz sine through the longest window.
#[test]
fn the_interval_it_was_asked_for_comes_out() {
    let input = sine(SR, 880.0, 2.5, 0.5);
    for (semitones, what) in [
        (0.0f32, "no shift"),
        (12.0, "an octave up"),
        (-12.0, "an octave down"),
        (7.0, "a fifth"),
        (0.10, "ten cents"),
    ] {
        let mut s = make(SR, semitones, Quality::Standard);
        let out = run(&mut s, &input);
        let from = settled(&s, SR);
        let got = measure_hz(&out, SR, from, from + SR as usize);
        let want = 880.0 * 2f64.powf(semitones as f64 / 12.0);
        let off = cents(got, want);
        println!(
            "{what} lands on its interval (wanted {want:.1} Hz, measured {got:.1} Hz, {off:.1} cents off)"
        );
        assert!(off.abs() < 6.0, "{what}: {off:.1} cents");
    }
}

/// The tuning error on a sine is the window; on a played note the short window is in tune.
#[test]
fn the_tuning_error_is_the_window_and_a_played_note_is_in_tune() {
    let input = sine(SR, 220.0, 2.5, 0.5);
    let fifth = |q: Quality| {
        let mut s = make(SR, 7.0, q);
        let out = run(&mut s, &input);
        let from = settled(&s, SR);
        cents(
            measure_hz(&out, SR, from, from + SR as usize),
            220.0 * 2f64.powf(7.0 / 12.0),
        )
    };
    let short_window = fifth(Quality::Low);
    let long_window = fifth(Quality::Standard);
    println!(
        "on a SINE a 30 ms window is out on a 220 Hz fifth ({short_window:.1} cents); 120 ms: {long_window:.1} cents"
    );
    assert!(
        short_window.abs() > 10.0,
        "the sine result is still true: {short_window:.1}"
    );
    assert!(
        long_window.abs() < 6.0,
        "...and a longer window fixes it: {long_window:.1}"
    );

    let mut s = make(SR, 12.0, Quality::Low);
    let out = run(&mut s, &saw(SR, 110.0, 2.5, 0.5));
    let from = settled(&s, SR);
    let got = measure_fundamental(&out, SR, from, from + SR as usize);
    let off = if got > 0.0 { cents(got, 220.0) } else { 1.0e9 };
    println!(
        "but on a PLAYED note the same 30 ms window is in tune ({off:.1} cents, 110 Hz sawtooth up an octave)"
    );
    assert!(off.abs() < 8.0, "{off:.1} cents");
}

/// It is the audio that comes out, not silence of the right length.
#[test]
fn it_is_audio_that_comes_out() {
    let mut s = make(SR, 12.0, Quality::Standard);
    let input = sine(SR, 220.0, 2.0, 0.5);
    let out = run(&mut s, &input);
    let from = settled(&s, SR);
    let level = rms(&out, from, from + SR as usize);
    println!(
        "level after the shift: {level:.4} against {:.4} in",
        rms(&input, from, from + SR as usize)
    );
    assert!(level > 0.1, "an octave up is audible (rms {level:.4})");
}

/// A shift is not a stretch.
#[test]
fn the_length_does_not_change() {
    let mut s = make(SR, 7.0, Quality::Standard);
    let input = sine(SR, 220.0, 1.0, 0.5);
    let out = run(&mut s, &input);
    println!("{} samples out, {} in", out.len(), input.len());
    assert_eq!(out.len(), input.len());
}

/// At a shift of zero the shifter is a plain delay, and the reported latency is that delay.
#[test]
fn the_reported_latency_is_the_real_delay() {
    let mut s = make(SR, 0.0, Quality::Standard);
    let input = chirp(SR, 200.0, 2000.0, 4.0, 0.5);
    let out = run(&mut s, &input);
    let reported = s.latency_samples();
    let measured = best_lag(&input, &out, reported * 2);
    println!(
        "latency: reported {reported} samples ({:.1} ms), measured {measured}",
        reported as f64 * 1000.0 / SR
    );
    assert!(
        reported > 0,
        "a phase vocoder costs latency and says so ({reported})"
    );
    assert!(
        measured.abs_diff(reported) <= 64,
        "the reported latency is the delay the audio took (reported {reported}, measured {measured})"
    );
}

/// The quality switch is a latency switch.
#[test]
fn the_low_setting_is_lower() {
    let lo = make(SR, 0.0, Quality::Low);
    let hi = make(SR, 0.0, Quality::Standard);
    println!(
        "low = {} samples ({:.1} ms), standard = {} samples ({:.1} ms)",
        lo.latency_samples(),
        lo.latency_samples() as f64 * 1000.0 / SR,
        hi.latency_samples(),
        hi.latency_samples() as f64 * 1000.0 / SR
    );
    assert!(lo.latency_samples() < hi.latency_samples());
}

/// `configure` does not carry the transpose over; `prepare` does.
#[test]
fn re_preparing_keeps_the_interval() {
    let mut s = SpectralShifter::new();
    s.prepare(SR, 1, Quality::Low, BLOCK);
    s.set_semitones(12.0);
    s.prepare(SR, 1, Quality::Low, BLOCK);
    let out = run(&mut s, &sine(SR, 220.0, 2.0, 0.5));
    let from = settled(&s, SR);
    let got = measure_hz(&out, SR, from, from + SR as usize);
    println!("the shift survives a re-prepare ({got:.1} Hz, not 220)");
    assert!((got - 440.0).abs() < 3.0, "{got:.1} Hz");
}

/// `Tests_RtSafety`: a shifter's first block after prepare allocates nothing (in the C++ the
/// library allocates on its first call, which `prepare` makes on a hop of silence).
#[test]
fn the_first_block_after_prepare_allocates_nothing() {
    let mut s = SpectralShifter::new();
    s.prepare(SR, 1, Quality::Medium, 512);
    let mut buf = vec![0.1f32; 512];
    let first = count_allocations(|| s.process_mono(&mut buf));
    println!("a spectral shifter's first block after prepare allocates nothing ({first})");
    assert_eq!(first, 0);
}
