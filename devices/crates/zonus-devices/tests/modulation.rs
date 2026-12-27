//! Tremolo / Pan, the phaser, the flanger and the chorus: the C++ `Tests_Tremolo.cpp` and
//! `Tests_Modulation.cpp` ported, played through the Rust bundle. What a C++ test read off the
//! device's own state (the delay now, the sweep now) is read off the `zonus-fx` block the device
//! runs, which publishes the same numbers to the editor.

use zonus_device_testkit::Instance;
use zonus_device_testkit::null::noise;
use zonus_devices::{chorus, phaser, tremolo};
use zonus_fx::modulated_delay::{ModulatedDelay, Settings as DelaySettings};
use zonus_fx::phaser::{Phaser, Settings as PhaserSettings};
use zonus_fx::tremolo::Shape;

use crate::null::{BLOCK, RATE, apply, open, rust_bundle};

fn make(device: &str, patch: &[(&'static str, f64)]) -> Instance {
    let mut d = open(&rust_bundle(), device);
    apply(&mut d, &patch.to_vec());
    d
}

/// `input` on both channels through `d`, a block at a time; both channels out.
fn through(d: &mut Instance, input: &[f32]) -> [Vec<f32>; 2] {
    let (mut l, mut r) = (Vec::new(), Vec::new());
    for chunk in input.chunks(BLOCK) {
        let o = d.process(&[chunk.to_vec(), chunk.to_vec()], &[]);
        l.extend_from_slice(&o[0]);
        r.extend_from_slice(&o[1]);
    }
    [l, r]
}

fn tone(hz: f64, seconds: f64) -> Vec<f32> {
    (0..(seconds * RATE) as usize)
        .map(|i| (std::f64::consts::TAU * hz * i as f64 / RATE).sin() as f32)
        .collect()
}

fn dc(seconds: f64) -> Vec<f32> {
    vec![1.0; (seconds * RATE) as usize]
}

fn min_max(x: &[f32], from: usize) -> (f32, f32) {
    x[from..]
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)))
}

fn peak(x: &[f32], from: usize) -> f32 {
    x[from..].iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

fn trem(depth: f64, shape: f64, stereo: f64, rate: f64) -> Instance {
    make(
        "tremolo",
        &[
            ("sync", 0.0),
            ("rate", rate),
            ("depth", depth),
            ("shape", shape),
            ("stereo", stereo),
            ("output", 0.0),
        ],
    )
}

// --- Tremolo / Pan -------------------------------------------------------------------------------

#[test]
fn tremolo_depth_zero_is_a_wire_and_depth_is_how_far_it_dips() {
    for shape in 0..5 {
        let [l, _] = through(&mut trem(0.0, f64::from(shape), 0.0, 4.0), &dc(0.3));
        let (lo, hi) = min_max(&l, 0);
        assert!(
            (lo - 1.0).abs() < 1e-5 && (hi - 1.0).abs() < 1e-5,
            "shape {shape}: {lo}..{hi}"
        );
    }
    let [half, _] = through(&mut trem(0.5, 0.0, 0.0, 4.0), &dc(0.6));
    let (lo, hi) = min_max(&half, 4800);
    let [full, _] = through(&mut trem(1.0, 0.0, 0.0, 4.0), &dc(0.6));
    let bottom = min_max(&full, 4800).0;
    println!("depth 0.5: {lo:.3}..{hi:.3}; depth 1: bottom {bottom:.4}");
    assert!((hi - 1.0).abs() < 0.02, "the top of the cycle is unity");
    assert!((lo - 0.5).abs() < 0.03, "half depth dips half way");
    assert!(bottom < 0.02, "full depth reaches silence");
}

fn correlation(l: &[f32], r: &[f32], from: usize) -> f64 {
    let n = (l.len() - from) as f64;
    let (mut sx, mut sy, mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for i in from..l.len() {
        let (x, y) = (f64::from(l[i]), f64::from(r[i]));
        sx += x;
        sy += y;
        sxy += x * y;
        sxx += x * x;
        syy += y * y;
    }
    let cov = sxy / n - (sx / n) * (sy / n);
    let (vx, vy) = (sxx / n - (sx / n).powi(2), syy / n - (sy / n).powi(2));
    cov / (vx * vy).max(1e-12).sqrt()
}

#[test]
fn tremolo_stereo_phase_turns_it_into_a_panner() {
    let c = |stereo: f64| {
        let [l, r] = through(&mut trem(0.8, 0.0, stereo, 4.0), &dc(1.0));
        (correlation(&l, &r, 4800), l, r)
    };
    let (together, _, _) = c(0.0);
    let (opposite, l, r) = c(1.0);
    let (between, _, _) = c(0.5);
    let sums: Vec<f32> = (4800..l.len()).map(|i| l[i] + r[i]).collect();
    let mean = sums.iter().sum::<f32>() / sums.len() as f32;
    let wobble = sums.iter().fold(0.0f32, |m, s| m.max((s - mean).abs()));
    println!(
        "correlation: phase 0 {together:.4}, 1 {opposite:.4}, 0.5 {between:.4}; full pan L+R within {wobble:.4} of {mean:.3}"
    );
    assert!(together > 0.99, "a tremolo");
    assert!(opposite < -0.99, "a panner");
    assert!(between > -0.5 && between < 0.5, "in between");
    assert!(
        wobble <= 0.05,
        "a full pan moves the sound, it does not pulse it"
    );
}

#[test]
fn tremolo_square_edges_are_ramped_and_it_still_reaches_both_ends() {
    let [l, _] = through(&mut trem(1.0, 2.0, 0.0, 6.0), &dc(1.0));
    let step = l.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    let (lo, hi) = min_max(&l, 0);
    println!("square: worst step {step:.4}, range {lo:.3}..{hi:.3}");
    assert!(step < 0.05, "ramped, not stepped");
    assert!(hi > 0.98 && lo < 0.02, "a chop, not a sine");
}

#[test]
fn tremolo_drawn_shape_is_the_audios_and_sync_resolves_the_note_value() {
    assert!((Shape::Sine.at(0.25) - 1.0).abs() < 1e-5);
    assert!((Shape::Triangle.at(0.5) - 1.0).abs() < 1e-5);
    assert!(Shape::Square.at(0.25) > 0.99 && Shape::Square.at(0.75) < 0.01);
    assert!(Shape::SawUp.at(0.9) > Shape::SawUp.at(0.1));
    assert!(Shape::SawDown.at(0.9) < Shape::SawDown.at(0.1));
    assert!(
        (Shape::Sine.at(1.25) - Shape::Sine.at(0.25)).abs() < 1e-5,
        "it wraps"
    );

    let params = |div: f64, dmod: f64| {
        let mut p: Vec<f64> = tremolo::DEF.params.iter().map(|s| s.default).collect();
        p[tremolo::DIV] = div;
        p[tremolo::DMOD] = dmod;
        p
    };
    let (quarter, eighth, triplet) = (
        tremolo::resolved_hz(&params(2.0, 0.0), 120.0),
        tremolo::resolved_hz(&params(3.0, 0.0), 120.0),
        tremolo::resolved_hz(&params(3.0, 2.0), 120.0),
    );
    println!("at 120 bpm: 1/4 {quarter} Hz, 1/8 {eighth}, 1/8 triplet {triplet}");
    assert!((quarter - 2.0).abs() < 0.05);
    assert!((eighth - 4.0).abs() < 0.05);
    assert!((triplet - 6.0).abs() < 0.1);

    // Synced with no host tempo it runs at 120: an eighth (the default) is 4 Hz, a period of 0.25 s.
    let synced = make("tremolo", &[("depth", 1.0), ("shape", 3.0)]);
    let mut synced = synced;
    let [l, _] = through(&mut synced, &dc(1.0));
    let resets = l.windows(2).filter(|w| w[1] > w[0] + 0.5).count();
    println!("synced saw down with no tempo: {resets} restarts in 1 s");
    assert_eq!(
        resets, 3,
        "four cycles a second (the first starts at the top)"
    );
}

#[test]
fn tremolo_every_factory_preset_lands_on_the_device() {
    let d = open(&rust_bundle(), "tremolo");
    let ids: std::collections::HashMap<String, u32> = d
        .params()
        .into_iter()
        .map(|p| (p.key.unwrap(), p.id))
        .collect();
    let presets = d.factory_presets();
    assert!(!presets.is_empty());
    for preset in &presets {
        let mut d = open(&rust_bundle(), "tremolo");
        let values: Vec<(u32, f64)> = preset.values.iter().map(|(k, v)| (ids[k], *v)).collect();
        d.set_values(&values);
        for (k, v) in &preset.values {
            let got = d.value(ids[k]).unwrap();
            assert!(
                (got - v).abs() < 1e-3,
                "{}: {k} {got} against {v}",
                preset.name
            );
        }
    }
    println!("{} presets land", presets.len());
}

// --- the chorus and the flanger ------------------------------------------------------------------

#[test]
fn chorus_mix_zero_is_a_bypass_and_mix_one_changes_the_tone() {
    let input = tone(220.0, 0.5);
    let [dry, _] = through(&mut make("chorus", &[("mix", 0.0), ("depth", 1.0)]), &input);
    let worst = input
        .iter()
        .zip(&dry)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    let [wet, _] = through(
        &mut make("chorus", &[("mix", 1.0), ("depth", 0.8), ("rate", 2.0)]),
        &input,
    );
    let changed = input[2048..]
        .iter()
        .zip(&wet[2048..])
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    println!(
        "mix 0: worst difference {worst:e}; mix 1: {changed:.3}, peak {:.3}",
        peak(&wet, 0)
    );
    assert_eq!(worst, 0.0, "mix 0 passes the signal untouched");
    assert!(changed > 0.1 && peak(&wet, 0) < 1.5);
}

#[test]
fn chorus_sweeps_several_ms_and_has_no_feedback_and_the_flanger_sits_shorter() {
    let mut md = ModulatedDelay::default();
    md.prepare(RATE, 30.0);
    let s = DelaySettings {
        base_ms: chorus::CHORUS.base_ms,
        sweep_ms: chorus::CHORUS.sweep_ms,
        mix: 1.0,
        depth: 1.0,
        rate_hz: 4.0,
        ..DelaySettings::default()
    };
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for (i, x) in tone(220.0, 0.5).iter().enumerate() {
        md.process_frame(&mut [*x, *x], &s);
        if i % 64 == 63 {
            lo = lo.min(md.current_delay_ms(0));
            hi = hi.max(md.current_delay_ms(0));
        }
    }
    let keys: Vec<&str> = chorus::CHORUS_DEF.params.iter().map(|p| p.key).collect();
    println!("chorus sweep {lo:.2}..{hi:.2} ms; parameters {keys:?}");
    assert!(hi - lo > 4.0, "the chorus delay sweeps across several ms");
    assert!(!keys.contains(&"feedback") && !keys.contains(&"mode"));

    let parked = |v: chorus::Voicing| {
        let mut md = ModulatedDelay::default();
        md.prepare(RATE, v.base_ms + v.sweep_ms);
        let s = DelaySettings {
            base_ms: v.base_ms,
            sweep_ms: v.sweep_ms,
            depth: 0.0,
            ..DelaySettings::default()
        };
        md.process_frame(&mut [0.0, 0.0], &s);
        md.current_delay_ms(0)
    };
    let (c, f) = (parked(chorus::CHORUS), parked(chorus::FLANGER));
    println!("parked: chorus {c} ms, flanger {f} ms");
    assert!(
        c > f + 5.0 && f < 10.0,
        "the flanger's delay is a comb's, not an echo's"
    );
}

#[test]
fn flanger_feedback_stays_bounded_and_its_sign_moves_the_comb() {
    let input: Vec<f32> = noise(7, 2 * RATE as usize)
        .iter()
        .map(|v| v * 0.3)
        .collect();
    let mut d = make(
        "flanger",
        &[
            ("mix", 1.0),
            ("depth", 0.6),
            ("feedback", 0.95),
            ("rate", 0.5),
        ],
    );
    let [l, r] = through(&mut d, &input);
    let worst = peak(&l, 0).max(peak(&r, 0));

    let parked = |fb: f64| {
        let mut d = make(
            "flanger",
            &[
                ("mix", 1.0),
                ("depth", 0.0),
                ("feedback", fb),
                ("rate", 0.02),
            ],
        );
        let [l, _] = through(&mut d, &tone(125.0, 0.3));
        peak(&l, 8192)
    };
    let (plus, minus) = (parked(0.8), parked(-0.8));
    println!(
        "feedback 0.95 on noise: peak {worst:.3}; parked comb at 125 Hz: +0.8 {plus:.3}, -0.8 {minus:.3}"
    );
    assert!(worst < 8.0, "no runaway");
    assert!(
        (plus - minus).abs() > 0.15,
        "negative feedback lands the comb elsewhere"
    );
}

// --- the phaser ----------------------------------------------------------------------------------

fn envelope(x: &[f32]) -> (f32, f32) {
    let (mut lo, mut hi) = (f32::MAX, 0.0f32);
    let mut i = 12_000;
    while i + 960 < x.len() {
        let p = peak(&x[i..i + 480], 0);
        lo = lo.min(p);
        hi = hi.max(p);
        i += 480;
    }
    (lo, hi)
}

#[test]
fn phaser_alone_only_turns_phase_and_with_the_dry_it_notches() {
    let wet = |mix: f64, rate: f64, seconds: f64| {
        let mut d = make(
            "phaser",
            &[
                ("mix", mix),
                ("depth", 1.0),
                ("rate", rate),
                ("feedback", 0.0),
                ("stages", 3.0),
            ],
        );
        let [l, _] = through(&mut d, &tone(700.0, seconds));
        envelope(&l)
    };
    let (lo, hi) = wet(1.0, 2.0, 0.4);
    let (nlo, nhi) = wet(0.5, 4.0, 0.8);
    println!("fully wet: level {lo:.3}..{hi:.3}; at 50%: {nlo:.3}..{nhi:.3}");
    assert!(hi < 1.05 && lo > 0.95, "allpass, not delay");
    assert!(
        nhi - nlo > 0.15,
        "the sum with the dry sweeps a notch across the tone"
    );
}

#[test]
fn phaser_stages_are_real_its_sweep_moves_apart_and_feedback_stays_bounded() {
    assert_eq!((phaser::stages_for(0.0), phaser::stages_for(3.0)), (4, 12));
    assert_eq!(phaser::stages_for(2.0), 8);

    let mut p = Phaser::default();
    p.prepare(RATE);
    let s = PhaserSettings {
        mix: 0.5,
        depth: 1.0,
        rate_hz: 4.0,
        spread: 1.0,
        ..PhaserSettings::default()
    };
    let (mut lo, mut hi, mut gap) = (f32::MAX, 0.0f32, 0.0f32);
    for (i, x) in tone(220.0, 0.5).iter().enumerate() {
        p.process_frame(&mut [*x, *x], &s);
        if i % 64 == 63 {
            lo = lo.min(p.sweep_now_hz(0));
            hi = hi.max(p.sweep_now_hz(0));
            gap = gap.max((p.sweep_now_hz(0) - p.sweep_now_hz(1)).abs());
        }
    }
    let input: Vec<f32> = noise(11, 2 * RATE as usize)
        .iter()
        .map(|v| v * 0.3)
        .collect();
    let mut d = make(
        "phaser",
        &[
            ("mix", 0.5),
            ("depth", 1.0),
            ("feedback", 0.9),
            ("rate", 1.0),
            ("stages", 3.0),
        ],
    );
    let [l, r] = through(&mut d, &input);
    let worst = peak(&l, 0).max(peak(&r, 0));
    println!(
        "sweep {lo:.0}..{hi:.0} Hz, widest gap {gap:.0} Hz; 12 stages at 0.9: peak {worst:.3}"
    );
    assert!(hi > lo * 2.0, "more than an octave at full depth");
    assert!(gap > 100.0, "width moves the channels apart");
    assert!(worst < 8.0, "bounded");
}

#[test]
fn the_four_are_in_the_bundle_with_their_own_banks() {
    for id in ["tremolo", "phaser", "flanger", "chorus"] {
        assert!(zonus_devices::DEVICES.iter().any(|d| d.id == id));
        let n = open(&rust_bundle(), id).factory_presets().len();
        println!("{id}: {n} factory presets");
        assert!(n > 0);
    }
}
