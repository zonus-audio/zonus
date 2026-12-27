//! Wave 2c (EQ and filters): the C++ tests ported (`Tests_Crossover.cpp`, `Tests_Filter.cpp`,
//! `Tests_Formant.cpp`, `Tests_GraphicEq.cpp`, `Tests_ToneMatch.cpp`, `Tests_Vocoder.cpp`, the
//! parametric EQ's part of the app's `Tests_FxNativeDevices.cpp`), played through the Rust bundle,
//! and the class B criteria of the crossover and the filter against
//! the frozen C++ device. The others of the wave come out bit-identical in every null case
//! (`port.rs`), which holds their criteria by the rule.

use zonus_device_testkit::null::noise;
use zonus_device_testkit::{Input, Instance};
use zonus_devices::{bandpass, crossover, eq, formant, graphiceq, tonematch, vocoder};

use crate::null::{BLOCK, RATE, apply, open, rust_bundle};

fn make(device: &str, patch: &[(&'static str, f64)]) -> Instance {
    let mut d = open(&rust_bundle(), device);
    apply(&mut d, &patch.to_vec());
    d
}

fn sine(hz: f64, amp: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / RATE).sin()) as f32)
        .collect()
}

/// `main` (two channels) and an optional stereo sidechain through `d`, a block at a time.
fn through(d: &mut Instance, main: [&[f32]; 2], side: Option<[&[f32]; 2]>) -> [Vec<f32>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    let n = main[0].len();
    let mut at = 0;
    while at < n {
        let len = BLOCK.min(n - at);
        let m = [
            main[0][at..at + len].to_vec(),
            main[1][at..at + len].to_vec(),
        ];
        let s: Vec<Vec<Vec<f32>>> = side
            .map(|s| {
                vec![vec![
                    s[0][at..at + len].to_vec(),
                    s[1][at..at + len].to_vec(),
                ]]
            })
            .unwrap_or_default();
        let o = d
            .run(&Input {
                main: &m,
                sidechains: &s,
                params: &[],
                notes: &[],
                midi: &[],
            })
            .main;
        out[0].extend_from_slice(&o[0]);
        out[1].extend_from_slice(&o[1]);
        at += len;
    }
    out
}

fn rms_db(x: &[f32]) -> f64 {
    let ms = x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64;
    10.0 * ms.max(1e-24).log10()
}

/// The gain a steady tone at `hz` comes out with on `channel`, dB, after half a second settling
/// (the C++ tests' `gainDbAt`).
fn gain_db_at(d: &mut Instance, hz: f64, channel: usize) -> f64 {
    let n = RATE as usize;
    let x = sine(hz, 0.3, n);
    let out = through(d, [&x, &x], None);
    rms_db(&out[channel][n / 2..]) - rms_db(&x[n / 2..])
}

// --- the crossover ------------------------------------------------------------------------------

#[test]
fn crossover_at_its_defaults_is_a_wire_and_the_split_is_real() {
    let mut worst = 0.0f64;
    for hz in [40.0, 200.0, 800.0, 3000.0, 12_000.0] {
        let g = gain_db_at(&mut make("crossover", &[]), hz, 0);
        println!("defaults, {hz} Hz: {g:+.4} dB");
        worst = worst.max(g.abs());
    }
    assert!(worst < 0.1, "the two halves sum back to flat ({worst} dB)");
    let low_only: &[(&str, f64)] = &[("hiLlvl", -60.0), ("hiRlvl", -60.0)];
    let high_only: &[(&str, f64)] = &[("loLlvl", -60.0), ("loRlvl", -60.0)];
    let (a, b) = (
        gain_db_at(&mut make("crossover", low_only), 100.0, 0),
        gain_db_at(&mut make("crossover", low_only), 8000.0, 0),
    );
    let (c, e) = (
        gain_db_at(&mut make("crossover", high_only), 8000.0, 0),
        gain_db_at(&mut make("crossover", high_only), 100.0, 0),
    );
    println!("lows only: 100 Hz {a:+.2}, 8 kHz {b:+.2}; highs only: 8 kHz {c:+.2}, 100 Hz {e:+.2}");
    assert!(a > -1.0 && b < -30.0 && c > -1.0 && e < -30.0);
    let mut at = low_only.to_vec();
    at.push(("freq", 1000.0));
    let split = gain_db_at(&mut make("crossover", &at), 1000.0, 0);
    let mut moved = low_only.to_vec();
    moved.push(("freq", 200.0));
    let outside = gain_db_at(&mut make("crossover", &moved), 1000.0, 0);
    println!(
        "the low half at its 1 kHz split {split:+.2} dB; at 1 kHz with the split at 200 Hz {outside:+.2}"
    );
    assert!((split + 6.0).abs() < 0.5, "6 dB down at the split");
    assert!(outside < -20.0);
}

#[test]
fn crossover_pans_send_each_half_where_it_is_told() {
    let two_amps: &[(&str, f64)] = &[
        ("loLpan", -1.0),
        ("loRpan", -1.0),
        ("hiLpan", 1.0),
        ("hiRpan", 1.0),
    ];
    let low_l = gain_db_at(&mut make("crossover", two_amps), 100.0, 0);
    let low_r = gain_db_at(&mut make("crossover", two_amps), 100.0, 1);
    let high_r = gain_db_at(&mut make("crossover", two_amps), 8000.0, 1);
    let high_l = gain_db_at(&mut make("crossover", two_amps), 8000.0, 0);
    println!("bass: L {low_l:+.1} R {low_r:+.1}; treble: R {high_r:+.1} L {high_l:+.1}");
    assert!(low_l > low_r + 20.0 && high_r > high_l + 20.0);
    let across: &[(&str, f64)] = &[
        ("loLpan", 1.0),
        ("hiLlvl", -60.0),
        ("hiRlvl", -60.0),
        ("loRlvl", -60.0),
    ];
    let right = gain_db_at(&mut make("crossover", across), 100.0, 1);
    let left = gain_db_at(&mut make("crossover", across), 100.0, 0);
    println!("left's low half panned right: R {right:+.1} dB, L {left:+.1}");
    assert!(right > left + 20.0);
}

#[test]
fn crossover_drawn_curves_are_the_filter_and_sum_to_one() {
    let p: Vec<f64> = crossover::DEF.params.iter().map(|s| s.default).collect();
    let (lo, hi) = (
        crossover::response_db(&p, 800.0, false),
        crossover::response_db(&p, 800.0, true),
    );
    let sum = 10f32.powf(lo / 20.0) + 10f32.powf(hi / 20.0);
    println!("at the split: low {lo:.3} dB, high {hi:.3} dB, sum {sum:.5}");
    assert!((lo + 6.0).abs() < 0.2 && (hi + 6.0).abs() < 0.2);
    assert!((sum - 1.0).abs() < 0.01);
    let (lo50, hi50) = (
        crossover::response_db(&p, 50.0, false),
        crossover::response_db(&p, 50.0, true),
    );
    println!("at 50 Hz: low {lo50:.3}, high {hi50:.2}");
    assert!(lo50 > -0.2 && hi50 < -30.0);
}

// --- the filter ----------------------------------------------------------------------------------

#[test]
fn filter_envelope_opens_with_level_and_the_pedal_sweeps_in_manual() {
    // Envelope, low pass: a loud input opens the cutoff, so more of a high tone gets through.
    let base: &[(&str, f64)] = &[
        ("source", 1.0),
        ("shape", 0.0),
        ("cutoff", 200.0),
        ("range", 4.0),
    ];
    let quiet = {
        let mut d = make("filter", base);
        let x = sine(3000.0, 0.003, RATE as usize);
        let out = through(&mut d, [&x, &x], None);
        rms_db(&out[0][24_000..]) - rms_db(&x[24_000..])
    };
    let loud = gain_db_at(&mut make("filter", base), 3000.0, 0);
    println!("3 kHz through an envelope low pass: quiet {quiet:+.1} dB, loud {loud:+.1} dB");
    assert!(loud > quiet + 10.0, "playing harder opens it");
    // Manual: the pedal at the toe is `range` octaves above the cutoff.
    let heel = gain_db_at(
        &mut make(
            "filter",
            &[
                ("source", 0.0),
                ("shape", 0.0),
                ("cutoff", 200.0),
                ("range", 4.0),
            ],
        ),
        3000.0,
        0,
    );
    let toe = gain_db_at(
        &mut make(
            "filter",
            &[
                ("source", 0.0),
                ("shape", 0.0),
                ("cutoff", 200.0),
                ("range", 4.0),
                ("pedal", 1.0),
            ],
        ),
        3000.0,
        0,
    );
    println!("manual 3 kHz: heel {heel:+.1} dB, toe {toe:+.1} dB");
    assert!(toe > heel + 20.0);
}

#[test]
fn filter_mix_zero_is_the_dry_signal_and_mute_dry_leaves_the_filter() {
    let x = noise(3, RATE as usize / 2);
    let mut d = make("filter", &[("mix", 0.0)]);
    let out = through(&mut d, [&x, &x], None);
    let worst = out[0]
        .iter()
        .zip(&x)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    println!("mix 0: worst {worst:e}");
    assert!(worst < 1e-6);
    let mut m = make("filter", &[("mix", 0.0), ("drymute", 1.0)]);
    let silent = through(&mut m, [&x, &x], None);
    let peak = silent[0].iter().fold(0.0f32, |a, v| a.max(v.abs()));
    println!("mix 0 with the dry muted: peak {peak:e}");
    assert!(peak < 1e-6);
}

// --- the formant ----------------------------------------------------------------------------------

#[test]
fn formant_peaks_are_the_vowels_and_the_morph_slides_in_log_frequency() {
    let v = [0usize, 5, 4];
    let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 0.01);
    println!(
        "ends: {:?} {:?}",
        formant::formants_at(v, 0.0),
        formant::formants_at(v, 1.0)
    );
    assert!(
        near(formant::formants_at(v, 0.0), formant::VOWELS[0].hz),
        "the start vowel"
    );
    assert!(
        near(formant::formants_at(v, 1.0), formant::VOWELS[4].hz),
        "the end vowel"
    );
    let mid = formant::formants_at(v, 0.5);
    println!("at noon: {mid:?} (EHH {:?})", formant::VOWELS[5].hz);
    for i in 0..3 {
        assert!((mid[i] - formant::VOWELS[5].hz[i]).abs() < 0.5);
    }
    let quarter = formant::formants_at(v, 0.25)[0];
    let geometric = (660.0f32 * 530.0).sqrt();
    println!("F1 a quarter of the way: {quarter:.1} Hz, the geometric mean {geometric:.1}");
    assert!(
        (quarter - geometric).abs() < 0.5,
        "log frequency, not linear"
    );
}

#[test]
fn formant_bank_peaks_at_unity_and_the_vowel_is_heard() {
    // A band pass normalised by 1/Q is 0 dB at its centre whatever the Q.
    for q in [2.0, 8.0, 18.0] {
        let (re, im) = bandpass::bandpass_response(1000.0, q, 1000.0, RATE);
        let db = 10.0 * (re * re + im * im).log10();
        println!("Q {q}: {db:.4} dB at the centre");
        assert!(db.abs() < 0.01);
    }
    // Parked on AAA, wet only: 660 Hz (its F1) comes through far louder than 1100 Hz.
    let aaa: &[(&str, f64)] = &[("control", 0.0), ("reso", 0.8)];
    let f1 = gain_db_at(&mut make("formant", aaa), 660.0, 0);
    let between = gain_db_at(&mut make("formant", aaa), 1100.0, 0);
    println!("AAA: 660 Hz {f1:+.1} dB, 1100 Hz {between:+.1} dB");
    assert!(f1 > between + 10.0);
}

// --- the graphic EQ -----------------------------------------------------------------------------

#[test]
fn graphic_eq_bands_boost_their_own_frequency_and_flat_is_a_wire() {
    let flat = gain_db_at(&mut make("graphiceq", &[]), 1000.0, 0);
    println!("flat at 1 kHz: {flat:+.5} dB");
    assert!(flat.abs() < 1e-4, "a band at unity is skipped, not run");
    // Band 6 of the octave layout is 1 kHz.
    let up = gain_db_at(&mut make("graphiceq", &[("b6gain", 9.0)]), 1000.0, 0);
    let away = gain_db_at(&mut make("graphiceq", &[("b6gain", 9.0)]), 8000.0, 0);
    println!("+9 dB at 1 kHz: {up:+.2} dB there, {away:+.2} dB at 8 kHz");
    assert!((up - 9.0).abs() < 0.5 && away.abs() < 1.0);
    let p: Vec<f64> = graphiceq::DEF.params.iter().map(|s| s.default).collect();
    let mut v = p.clone();
    v[graphiceq::CONSTANT_Q] = 0.0;
    v[graphiceq::gain(5)] = 1.0;
    let narrow = graphiceq::effective_q(&v, 5);
    v[graphiceq::gain(5)] = 12.0;
    let full = graphiceq::effective_q(&v, 5);
    println!(
        "variable Q: {narrow:.3} at +1 dB, {full:.3} at +12 (constant {:.3})",
        graphiceq::effective_q(&p, 5)
    );
    assert!(narrow < full && (full - 1.41).abs() < 1e-4);
}

#[test]
fn graphic_eq_passive_layouts_put_shelves_on_the_ends() {
    for t in &graphiceq::TYPES[5..] {
        let first = t.bands[0].shape;
        let last = t.bands[t.count - 1].shape;
        println!("{}: {:?} .. {:?}", t.name, first, last);
        assert_eq!((first, last), (eq::Shape::LowShelf, eq::Shape::HighShelf));
    }
    // A low shelf keeps lifting below its corner; a peak falls away.
    let shelf = gain_db_at(
        &mut make("graphiceq", &[("type", 5.0), ("b1gain", 9.0)]),
        30.0,
        0,
    );
    let peak = gain_db_at(
        &mut make("graphiceq", &[("type", 4.0), ("b1gain", 9.0)]),
        30.0,
        0,
    );
    println!("+9 dB on the lowest band, at 30 Hz: passive {shelf:+.2} dB, graphic {peak:+.2}");
    assert!(shelf > peak + 3.0);
}

// --- the parametric EQ ---------------------------------------------------------------------------

fn eq_defaults() -> Vec<f64> {
    eq::DEF.params.iter().map(|s| s.default).collect()
}

#[test]
fn eq_starts_as_the_classic_four_bands_and_solo_and_bypass_decide_what_is_in() {
    let mut p = eq_defaults();
    let on: Vec<usize> = (0..eq::MAX_BANDS).filter(|b| eq::is_on(&p, *b)).collect();
    let shapes: Vec<eq::Shape> = on.iter().map(|b| eq::band(&p, *b).shape).collect();
    println!("on {on:?}, shapes {shapes:?}");
    assert_eq!(on, [0, 1, 2, 3]);
    assert_eq!(
        shapes,
        [
            eq::Shape::LowShelf,
            eq::Shape::Peak,
            eq::Shape::Peak,
            eq::Shape::HighShelf
        ]
    );
    assert!(eq::is_active(&p, 0) && !eq::is_active(&p, 4) && !eq::any_soloed(&p));
    p[eq::param(1, eq::BYPASS)] = 1.0;
    assert!(
        !eq::is_active(&p, 1) && eq::is_active(&p, 0),
        "a bypassed band drops out"
    );
    p[eq::param(2, eq::SOLO)] = 1.0;
    assert!(eq::any_soloed(&p) && eq::is_active(&p, 2) && !eq::is_active(&p, 0));
    p[eq::param(2, eq::BYPASS)] = 1.0;
    assert!(!eq::is_active(&p, 2), "soloed and bypassed is still out");
    p[eq::param(2, eq::SOLO)] = 0.0;
    p[eq::param(1, eq::BYPASS)] = 0.0;
    p[eq::param(2, eq::BYPASS)] = 0.0;
    assert!((0..4).all(|b| eq::is_active(&p, b)));
}

#[test]
fn eq_bandwidth_and_q_are_each_others_inverse() {
    let bw = eq::q_to_bandwidth_octaves(1.0);
    println!(
        "Q 1 is {bw:.4} octaves; 2 octaves is Q {:.4}",
        eq::bandwidth_octaves_to_q(2.0)
    );
    assert!((bw - 1.39).abs() < 0.02);
    assert!(eq::q_to_bandwidth_octaves(4.0) < bw);
    for q in [0.3f32, 1.0, 4.0, 9.0] {
        let back = eq::bandwidth_octaves_to_q(eq::q_to_bandwidth_octaves(q));
        assert!((back - q).abs() / q < 1e-4, "{q} -> {back}");
    }
}

#[test]
fn eq_bypass_and_solo_take_a_band_out_of_the_audio() {
    let boost: &[(&str, f64)] = &[("b2freq", 1000.0), ("b2gain", 12.0)];
    let boosted = gain_db_at(&mut make("eq", boost), 1000.0, 0);
    let mut byp = boost.to_vec();
    byp.push(("b2byp", 1.0));
    let bypassed = gain_db_at(&mut make("eq", &byp), 1000.0, 0);
    let mut solo = boost.to_vec();
    solo.push(("b3solo", 1.0));
    let elsewhere = gain_db_at(&mut make("eq", &solo), 1000.0, 0);
    println!(
        "1 kHz: boosted {boosted:+.2} dB, bypassed {bypassed:+.2}, another soloed {elsewhere:+.2}"
    );
    assert!(boosted > bypassed + 6.0);
    assert!((elsewhere - bypassed).abs() < 0.1);
}

#[test]
fn eq_dynamic_band_pulls_its_gain_when_its_region_is_loud() {
    // A +12 dB peak at 5 kHz that is dynamic: quiet it boosts, loud it pulls back.
    let patch: &[(&str, f64)] = &[
        ("b3freq", 5000.0),
        ("b3gain", 12.0),
        ("b3dyn", 1.0),
        ("b3dthr", -40.0),
        ("b3drat", 20.0),
    ];
    let n = RATE as usize;
    let level = |amp: f64| {
        let mut d = make("eq", patch);
        let x = sine(5000.0, amp, n);
        let out = through(&mut d, [&x, &x], None);
        rms_db(&out[0][n / 2..]) - rms_db(&x[n / 2..])
    };
    let (quiet, loud) = (level(0.001), level(0.5));
    println!("dynamic +12 dB band at 5 kHz: quiet {quiet:+.2} dB, loud {loud:+.2} dB");
    assert!(quiet > 11.0 && loud < quiet - 6.0);
    let mut p = eq_defaults();
    p[eq::param(2, eq::DYN)] = 1.0;
    p[eq::param(2, eq::DYN_SOURCE)] = 2.0;
    let in_use: Vec<bool> = (0..4)
        .map(|i| (eq::DEF.sidechain_in_use.unwrap())(&p, i))
        .collect();
    println!("band 3 listening to SC 2: inputs in use {in_use:?}");
    assert_eq!(in_use, [false, true, false, false]);
}

// --- the vocoder --------------------------------------------------------------------------------

#[test]
fn vocoder_is_silent_without_a_modulator_and_a_band_follows_the_voice() {
    let n = RATE as usize;
    let carrier = noise(5, n);
    let mut d = make("vocoder", &[]);
    let silent = through(&mut d, [&carrier, &carrier], None);
    let peak = silent[0].iter().fold(0.0f32, |a, v| a.max(v.abs()));
    println!("no modulator: peak {peak:e}");
    assert!(peak < 1e-6, "every band shut, and the output is silence");
    // A voice at 1 kHz opens the carrier's bands around 1 kHz; one at 6 kHz leaves them shut.
    let at_1k = |voice_hz: f64| {
        let voice = sine(voice_hz, 0.5, n);
        let mut d = make("vocoder", &[("hpmix", 0.0)]);
        let out = through(&mut d, [&carrier, &carrier], Some([&voice, &voice]));
        let mut f = bandpass::BandpassSvf::default();
        f.set(1000.0, 8.0, RATE);
        let y: Vec<f32> = out[0].iter().map(|v| f.process(*v)).collect();
        rms_db(&y[n / 2..])
    };
    let (open, shut) = (at_1k(1000.0), at_1k(6000.0));
    println!(
        "the carrier around 1 kHz: {open:.1} dB with a 1 kHz voice, {shut:.1} dB with a 6 kHz one"
    );
    // The C++ test's own margin: eight times the energy.
    assert!(open > shut + 10.0 * 8f64.log10());
    let p: Vec<f64> = vocoder::DEF.params.iter().map(|s| s.default).collect();
    let (lo, hi) = (vocoder::analysis_hz(&p, 0), vocoder::analysis_hz(&p, 15));
    println!(
        "16 bands from {lo} to {hi} Hz, Q {:.2}",
        vocoder::band_q(&p)
    );
    assert!((lo - 120.0).abs() < 0.01 && (hi - 8000.0).abs() < 0.5);
}

// --- the tone match -----------------------------------------------------------------------------

#[test]
fn tone_match_capture_levels_the_two_sides_and_ignores_silent_bands() {
    let mut reference = [-30.0f32; tonematch::BANDS];
    let mut source = [-36.0f32; tonematch::BANDS];
    reference[10] = -20.0; // 10 dB brighter there than the rest, beyond the 6 dB level difference
    source[0] = tonematch::FLOOR_DB;
    let m = tonematch::capture(&reference, &source, (true, true)).unwrap();
    println!(
        "band 0 {:.3}, band 5 {:.3}, band 10 {:.3}",
        m[0], m[5], m[10]
    );
    assert_eq!(m[0], 0.0, "no opinion where a side heard nothing");
    let offset = (6.0 * 22.0 + 16.0) / 23.0;
    assert!(
        (m[5] - (6.0 - offset)).abs() < 1e-4,
        "levelled, not a gain change"
    );
    assert!((m[10] - (16.0 - offset)).abs() < 1e-4);
    assert!(tonematch::capture(&reference, &source, (true, false)).is_none());
}

#[test]
fn tone_match_bank_lands_a_flat_target_and_the_controls_shape_it_live() {
    // Every band +6 dB: the compensated bank comes out within half a dB of +6 in the middle.
    let mut p: Vec<f64> = tonematch::DEF.params.iter().map(|s| s.default).collect();
    for i in 0..tonematch::BANDS {
        p[tonematch::matched(i)] = 6.0;
    }
    p[tonematch::HI_FREQ] = 20_000.0;
    p[tonematch::LO_FREQ] = 20.0;
    let comp = tonematch::compensation(RATE);
    let mid = tonematch::response_db(&p, 1000.0, RATE, comp);
    println!("flat +6 target: {mid:.3} dB at 1 kHz (compensation {comp:.4})");
    assert!((mid - 6.0).abs() < 0.5);
    p[tonematch::AMOUNT] = 0.5;
    assert!(
        (tonematch::applied_db(&p, 12) - 3.0).abs() < 1e-4,
        "AMOUNT scales"
    );
    p[tonematch::AMOUNT] = 1.0;
    p[tonematch::MAX_BOOST] = 2.0;
    assert!(
        (tonematch::applied_db(&p, 12) - 2.0).abs() < 1e-4,
        "the boost limit holds"
    );
    p[tonematch::LO_FREQ] = 500.0;
    assert_eq!(
        tonematch::applied_db(&p, 0),
        0.0,
        "nothing outside the range"
    );
}

#[test]
fn tone_match_at_rest_is_a_wire() {
    let x = noise(9, RATE as usize / 2);
    let mut d = make("tonematch", &[]);
    let out = through(&mut d, [&x, &x], None);
    let worst = out[0]
        .iter()
        .zip(&x)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    println!("a flat match: worst {worst:e}");
    assert!(worst < 1e-6, "flat bands are skipped, not run");
}

// --- the class B criteria of the crossover and the filter --------------------------------------
