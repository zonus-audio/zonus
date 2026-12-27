//! Wave 2d (time): the C++ tests of the doubler (`Tests_Doubler.cpp`) and the resonator
//! (`Tests_Resonator.cpp`) ported, played through the Rust bundle; the resonator's pure functions
//! called directly.
//!
//! The metering slots (the C++ `voiceDelayMs`, `isLocked`, `ringLevel`, `inputLevel`) are not
//! reachable through a CLAP instance, so the checks that read them measure the same thing in the
//! audio instead: a clone's delay is where its echo of an impulse lands, a loop's ring is the wet
//! output. The doubler is random (a clock-seeded generator), so its checks are statistical, as the
//! C++ ones are.

use zonus_device_sdk::DeviceDef;
use zonus_device_testkit::null::noise;
use zonus_device_testkit::{Input, Instance};
use zonus_devices::{doubler, resonator};

use crate::null::{BLOCK, RATE, open, rust_bundle};

type Settings = Vec<(String, f64)>;

fn settings(s: &[(&str, f64)]) -> Settings {
    s.iter().map(|(k, v)| ((*k).to_string(), *v)).collect()
}

fn make(device: &str, patch: &Settings) -> Instance {
    let mut d = open(&rust_bundle(), device);
    let ids: std::collections::HashMap<String, u32> = d
        .params()
        .into_iter()
        .map(|p| (p.key.unwrap(), p.id))
        .collect();
    let values: Vec<(u32, f64)> = patch.iter().map(|(k, v)| (ids[k], *v)).collect();
    d.set_values(&values);
    d
}

/// Every parameter's plain value, the defaults with `patch` over them, in the definition's order:
/// what a device's pure functions take.
fn values(def: &DeviceDef, patch: &Settings) -> Vec<f64> {
    let mut v: Vec<f64> = def.params.iter().map(|s| s.default).collect();
    for (k, x) in patch {
        let i = def.params.iter().position(|s| s.key == k).unwrap();
        v[i] = *x;
    }
    v
}

fn sine(hz: f64, amp: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / RATE).sin()) as f32)
        .collect()
}

/// Both channels through `d`, `block` frames at a time.
fn through_in(d: &mut Instance, main: [&[f32]; 2], block: usize) -> [Vec<f32>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    let n = main[0].len();
    let mut at = 0;
    while at < n {
        let len = block.min(n - at);
        let m = [
            main[0][at..at + len].to_vec(),
            main[1][at..at + len].to_vec(),
        ];
        let o = d
            .run(&Input {
                main: &m,
                ..Input::default()
            })
            .main;
        out[0].extend_from_slice(&o[0]);
        out[1].extend_from_slice(&o[1]);
        at += len;
    }
    out
}

fn through(d: &mut Instance, main: [&[f32]; 2]) -> [Vec<f32>; 2] {
    through_in(d, main, BLOCK)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

fn energy(x: &[f32]) -> f64 {
    x.iter().map(|v| f64::from(*v).powi(2)).sum()
}

// --- the doubler ---------------------------------------------------------------------------------

fn ms_to_frames(ms: f32) -> f64 {
    f64::from(ms) * RATE / 1000.0
}

/// Where an echo sits inside `x[from..to]`, frames from 0: the first moment of the samples, which a
/// fractional delay's interpolation keeps exact and the damping filter only shifts by a constant.
fn centroid(x: &[f32], from: usize, to: usize) -> f64 {
    let (mut m, mut s) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate().take(to).skip(from) {
        m += i as f64 * f64::from(*v);
        s += f64::from(*v);
    }
    m / s
}

fn wet_only(extra: &[(&str, f64)]) -> Settings {
    let mut s = settings(&[("effect", 1.0), ("dry", 0.0), ("lock", 0.0), ("damp", 0.0)]);
    s.extend(settings(extra));
    s
}

#[test]
fn doubler_clones_land_inside_the_doubling_window() {
    // Nothing may land outside 11-38 ms: closer and the clones comb-filter, further and they are a
    // slapback.
    let n = 4096;
    let mut d = make("doubler", &wet_only(&[("dubs", 2.0), ("tightness", 0.0)]));
    let mut x = vec![0.0f32; n];
    x[0] = 1.0;
    let out = through(&mut d, [&x, &x]);
    let first = ms_to_frames(doubler::MIN_DELAY_MS) as usize;
    let last = ms_to_frames(doubler::MAX_DELAY_MS) as usize + 2;
    let (mut before, mut inside, mut after) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..n {
        let v = out[0][i].abs() + out[1][i].abs();
        if i < first {
            before = before.max(v);
        } else if i <= last {
            inside = inside.max(v);
        } else {
            after = after.max(v);
        }
    }
    println!(
        "window {first}..={last} frames: before {before:e}, inside {inside:.4}, after {after:e}"
    );
    assert!(inside > 0.05, "the clones land inside the doubling window");
    assert!(before < 1e-4, "nothing arrives before it");
    assert!(after < 1e-4, "nor after it");
}

#[test]
fn doubler_is_not_a_chorus_two_instances_diverge() {
    // A chorus's LFO is deterministic: the same input, the same modulation. This drifts randomly.
    let n = 2048;
    let s = wet_only(&[("dubs", 2.0), ("tightness", 0.2)]);
    let (mut a, mut c) = (make("doubler", &s), make("doubler", &s));
    let pass = sine(220.0, 0.5, n);
    let mut biggest = 0.0f32;
    for _ in 0..12 {
        let oa = through(&mut a, [&pass, &pass]);
        let oc = through(&mut c, [&pass, &pass]);
        for i in 0..n {
            biggest = biggest.max((oa[0][i] - oc[0][i]).abs());
        }
    }
    println!("biggest difference between two doublers on identical audio {biggest:.4}");
    assert!(
        biggest > 0.01,
        "the modulation is random, not an oscillator"
    );
}

/// How far clone 1's delay travels over ~0.9 s, ms: an impulse every 2048 frames (longer than the
/// window, so each echo stands alone), the delay where each echo lands. The C++ read
/// `voiceDelayMs (0)` after each block of silence; the lock is off, so an impulse retargets nothing.
fn roam_ms() -> f64 {
    let gap = 2048;
    let count = 21;
    let mut d = make(
        "doubler",
        &wet_only(&[
            ("dubs", 0.0),
            ("tightness", 0.2),
            ("detune", 0.0),
            ("pan1", 0.0),
        ]),
    );
    let mut x = vec![0.0f32; gap * (count + 1)];
    for k in 0..count {
        x[k * gap] = 1.0;
    }
    let out = through(&mut d, [&x, &x]);
    let sum: Vec<f32> = out[0].iter().zip(&out[1]).map(|(l, r)| l + r).collect();
    let delays: Vec<f64> = (0..count)
        .map(|k| centroid(&sum, k * gap + 400, (k + 1) * gap + 400) - (k * gap) as f64)
        .collect();
    let lo = delays.iter().cloned().fold(f64::MAX, f64::min);
    let hi = delays.iter().cloned().fold(f64::MIN, f64::max);
    (hi - lo) * 1000.0 / RATE
}

#[test]
fn doubler_keeps_wandering_it_does_not_settle() {
    // Averaged over six instances: one random walk can sit nearly still (see the C++ comment).
    let roams: Vec<f64> = (0..6).map(|_| roam_ms()).collect();
    let roam = roams.iter().sum::<f64>() / 6.0;
    println!("clone 1 roams {roam:.3} ms in ~0.9 s on average ({roams:.3?})");
    assert!(roam > 1.0, "and it keeps wandering, it does not settle");
}

#[test]
fn doubler_tightness_sets_the_drift_and_dubs_the_clones() {
    let p = |s: &[(&str, f64)]| values(&doubler::DEF, &settings(s));
    let tight = doubler::drift_range_ms(&p(&[("tightness", 1.0)]));
    let loose = doubler::drift_range_ms(&p(&[("tightness", 0.0)]));
    println!("drift range: loose {loose} ms, tight {tight} ms");
    assert!(
        loose > tight * 4.0,
        "wound back, the clones roam much further"
    );
    assert!(tight > 0.0, "and at maximum tightness they still move");
    for dubs in 0..doubler::MAX_VOICES {
        let n = doubler::active_voices(&p(&[("dubs", dubs as f64)]));
        println!("dubs {dubs}: {n} clone(s)");
        assert_eq!(n, dubs + 1);
    }
}

/// The two echoes' delays (frames) of impulses at `t0` and `t0 + 900` after `t0` frames (two
/// seconds, several retargets, so an unlocked clone is gliding) of silence, with the lock `lock`.
fn echoes_after_an_onset(lock: f64) -> (f64, f64) {
    let t0 = 2 * RATE as usize;
    let mut d = make(
        "doubler",
        &wet_only(&[
            ("dubs", 0.0),
            ("tightness", 0.0),
            ("detune", 0.0),
            ("pan1", 0.0),
            ("lock", lock),
        ]),
    );
    let mut x = vec![0.0f32; t0 + 4096];
    x[t0] = 1.0;
    x[t0 + 900] = 1.0;
    let out = through(&mut d, [&x, &x]);
    let first = centroid(&out[0], t0 + 400, t0 + 1270) - t0 as f64;
    let second = centroid(&out[0], t0 + 1270, t0 + 2400) - (t0 + 900) as f64;
    (first, second)
}

#[test]
fn doubler_an_onset_locks_the_clones_and_holds_them() {
    // The C++ read `isLocked()` and `voiceDelayMs (0)` across the onset; here the delay is where
    // each echo lands: an onset, then a second impulse 900 frames (19 ms) into the 45 ms hold
    // (and inside the 60 ms hold-off, so it is not an onset of its own).
    let apart = |(a, b): (f64, f64)| (a - b).abs() * 1000.0 / RATE;
    let held: Vec<f64> = (0..6).map(|_| apart(echoes_after_an_onset(1.0))).collect();
    let free: Vec<f64> = (0..6).map(|_| apart(echoes_after_an_onset(0.0))).collect();
    let held_worst = held.iter().cloned().fold(0.0, f64::max);
    let free_most = free.iter().cloned().fold(0.0, f64::max);
    println!("the two echoes' delays apart, ms: locked {held:.6?}; unlocked {free:.6?}");
    assert!(
        held_worst < 1e-4,
        "an onset holds the clones still while the note starts"
    );
    // A control the C++ test does not have: unlocked, the same pair does move, so the hold above
    // is the lock's and not a clone that happened to be parked.
    assert!(
        free_most > 0.01,
        "unlocked, a gliding clone moves between the two"
    );
}

/// How much of a detuned clone's output still sits on a 1 kHz input's own frequency.
fn on_pitch_share(cents: f64) -> f64 {
    let n = 9600; // 0.2 s, a whole number of cycles of 1000 Hz
    let mut d = make(
        "doubler",
        &wet_only(&[
            ("dubs", 0.0),
            ("tightness", 1.0),
            ("detune", cents),
            ("pan1", 0.0),
        ]),
    );
    let pass = sine(1000.0, 0.6, n);
    let mut out = [Vec::new(), Vec::new()];
    for _ in 0..4 {
        out = through(&mut d, [&pass, &pass]);
    }
    let at = |hz: f64| {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, v) in out[0].iter().enumerate() {
            let a = std::f64::consts::TAU * hz * i as f64 / RATE;
            re += f64::from(*v) * a.cos();
            im += f64::from(*v) * a.sin();
        }
        (re * re + im * im).sqrt() / n as f64
    };
    let centre = at(1000.0);
    let flat = at(1000.0 * 2f64.powf(-25.0 / 1200.0));
    let sharp = at(1000.0 * 2f64.powf(25.0 / 1200.0));
    centre / (centre + flat + sharp).max(1e-9)
}

// Skipped: `DoublerDevice::detuneRateMsPerSecond` (zero, the cents round trip, monotonic) has no
// Rust function; the law is inline in `Doubler::process`, and the audio check below holds it.

#[test]
fn doubler_detune_takes_a_clone_off_the_inputs_pitch() {
    let mean = |c: f64| (0..6).map(|_| on_pitch_share(c)).sum::<f64>() / 6.0;
    let parked = mean(0.0);
    let moved = mean(25.0);
    println!("on-pitch share: detune off {parked:.3}, 25 ct {moved:.3}");
    assert!(
        parked > 0.6,
        "with the detune off, a clone spends most of its time in tune"
    );
    assert!(moved < parked * 0.3, "and with it on, it does not");
}

/// The wet's energy (left, right) of one clone panned `pan`.
fn wet_balance(pan: f64) -> (f64, f64) {
    let n = 4096;
    let mut d = make(
        "doubler",
        &wet_only(&[
            ("dubs", 0.0),
            ("tightness", 1.0),
            ("pan1", pan),
            ("drypan", 0.0),
        ]),
    );
    let mut x = vec![0.0f32; n];
    x[0] = 1.0;
    let out = through(&mut d, [&x, &x]);
    (energy(&out[0]), energy(&out[1]))
}

#[test]
fn doubler_places_each_clone_where_its_pan_says() {
    let right = wet_balance(1.0);
    let left = wet_balance(-1.0);
    let centre = wet_balance(0.0);
    println!("energy L/R: hard right {right:?}, hard left {left:?}, centre {centre:?}");
    assert!(
        right.1 > right.0 * 20.0,
        "panned hard right comes out of the right"
    );
    assert!(left.0 > left.1 * 20.0, "and hard left out of the left");
    assert!(
        (centre.0 - centre.1).abs() < centre.0 * 0.1,
        "centred, it sits in both equally"
    );
    for pan in [-1.0f32, -0.5, 0.0, 0.37, 1.0] {
        let (lg, rg) = doubler::pan_gains(pan);
        let sum = lg * lg + rg * rg;
        println!("pan {pan}: {lg:.6} / {rg:.6}, squares sum to {sum:.7}");
        assert!((sum - 1.0).abs() < 1e-5, "constant power");
    }
    let (lg, rg) = doubler::pan_gains(0.0);
    println!("centred: {lg} / {rg}");
    assert!((lg - rg).abs() < 1e-6 && (lg - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
    let (lg, rg) = doubler::pan_gains(1.0);
    println!("hard right: {lg:e} / {rg}");
    assert!(lg < 1e-6 && (rg - 1.0).abs() < 1e-5);

    // The dry has a pan of its own.
    let mut d = make(
        "doubler",
        &settings(&[
            ("dubs", 1.0),
            ("effect", 0.0),
            ("dry", 1.0),
            ("drypan", -1.0),
        ]),
    );
    let x = vec![0.5f32; 256];
    let out = through(&mut d, [&x, &x]);
    let (l, r) = (peak(&out[0]), peak(&out[1]));
    println!("dry panned hard left: L {l}, R {r:e}");
    assert!(l > r * 8.0, "the dry goes where its own pan says");
}

#[test]
fn doubler_effect_at_zero_leaves_the_dry_alone() {
    let n = 256;
    let x: Vec<f32> = (0..n).map(|i| 0.4 * (0.05 * i as f32).sin()).collect();
    let mut d = make(
        "doubler",
        &settings(&[("dubs", 1.0), ("effect", 0.0), ("dry", 1.0)]),
    );
    let out = through(&mut d, [&x, &x]);
    let worst = (0..2)
        .flat_map(|c| out[c].iter().zip(&x).map(|(a, b)| (a - b).abs()))
        .fold(0.0f32, f32::max);
    println!("two clones, effect 0: worst difference {worst:e}");
    assert!(
        worst < 1e-6,
        "effect at zero leaves the signal bit-for-bit alone"
    );
    let mut single = make(
        "doubler",
        &settings(&[("dubs", 0.0), ("effect", 0.0), ("dry", 1.0)]),
    );
    let out = through(&mut single, [&x, &x]);
    let diff = (out[1][10] - x[10]).abs();
    println!("one clone: right channel at frame 10 differs by {diff:e}");
    assert!(
        diff < 1e-6,
        "one clone: the dry stays where it is put, on both sides"
    );
}

// --- the resonator ------------------------------------------------------------------------------

/// Everything off, one resonator on, so a measurement is about one loop and nothing else.
fn single(semitones: f64, feedback: f64) -> Settings {
    let mut s = settings(&[
        ("mode", 0.0),
        ("chord", 0.0),
        ("inmode", 0.0),
        ("root", 220.0),
        ("mfb", 1.0),
        ("mq", 1.0),
        ("mpan", 1.0),
        ("mix", 1.0),
        ("output", 0.0),
    ]);
    for i in 0..resonator::RESONATORS {
        let k = |w: &str| format!("r{}{w}", i + 1);
        let first = i == 0;
        s.push((k("on"), if first { 1.0 } else { 0.0 }));
        s.push((k("off"), if first { semitones } else { 0.0 }));
        s.push((k("fb"), feedback));
        s.push((k("loc"), 0.0));
        s.push((k("q"), 2.0));
        s.push((k("lvl"), 1.0));
        s.push((k("pan"), 0.0));
    }
    s
}

fn with(mut s: Settings, more: &[(&str, f64)]) -> Settings {
    for (k, v) in more {
        match s.iter_mut().find(|(key, _)| key == k) {
            Some(e) => e.1 = *v,
            None => s.push(((*k).to_string(), *v)),
        }
    }
    s
}

fn res_values(s: &Settings) -> Vec<f64> {
    values(&resonator::DEF, s)
}

/// The level a steady tone comes out at on `channel`, dB relative to going in (the last quarter of
/// `seconds`), and the output.
fn res_gain_db_at(
    d: &mut Instance,
    hz: f64,
    channel: usize,
    amp: f64,
    seconds: f64,
) -> (f64, [Vec<f32>; 2]) {
    let total = (seconds * RATE) as usize;
    let x = sine(hz, amp, total);
    let out = through_in(d, [&x, &x], 256);
    let tail = &out[channel][total * 3 / 4..];
    let rms = (energy(tail) / tail.len() as f64).sqrt();
    let db = 20.0
        * (rms / (amp * std::f64::consts::FRAC_1_SQRT_2))
            .max(1e-6)
            .log10();
    (db, out)
}

fn res_gain(d: &mut Instance, hz: f64) -> f64 {
    res_gain_db_at(d, hz, 0, 0.2, 2.0).0
}

/// How long the tail takes to fall by `drop_db` after the input stops, s.
fn measured_decay(d: &mut Instance, hz: f64, drop_db: f64) -> f64 {
    let block = 256;
    let x = sine(hz, 0.2, RATE as usize);
    through_in(d, [&x, &x], block);
    let silence = vec![0.0f32; block];
    let (mut first, mut elapsed) = (0.0f32, 0.0f64);
    for at in 0..(8.0 * RATE) as usize / block {
        let mag = peak(&through_in(d, [&silence, &silence], block)[0]);
        if at == 0 {
            first = mag;
        }
        if first > 0.0 && f64::from(mag) < f64::from(first) * 10f64.powf(-drop_db / 20.0) {
            return elapsed;
        }
        elapsed += block as f64 / RATE;
    }
    8.0
}

#[test]
fn resonator_an_interval_is_the_frequency_the_arithmetic_says() {
    let p = res_values(&single(7.0, 0.9));
    let hz = resonator::resonator_hz(&p, 0);
    let want = 220.0 * 2f32.powf(7.0 / 12.0);
    let root = resonator::root_hz(&p);
    println!("a fifth above 220: {hz} Hz (want {want}); root {root}");
    assert!(
        (hz - want).abs() < 0.01,
        "a resonator sits at the root raised by its interval"
    );
    assert!(
        (root - 220.0).abs() < 0.01,
        "and the root is where it is put"
    );
    let low = res_values(&with(
        single(-24.0, 0.9),
        &[("root", f64::from(resonator::MIN_HZ))],
    ));
    let hz = resonator::resonator_hz(&low, 0);
    println!("two octaves below the lowest root: {hz} Hz");
    assert!(
        hz >= resonator::MIN_HZ - 0.01,
        "below the range is clamped up to it"
    );
}

#[test]
fn resonator_chord_mode_takes_the_intervals_over() {
    let mut s = single(0.0, 0.9);
    for i in 0..resonator::RESONATORS {
        s = with(s, &[(&format!("r{}on", i + 1), 1.0)]);
    }
    let mut p = res_values(&with(s, &[("mode", 1.0), ("chord", 1.0)]));
    let got: Vec<f32> = (0..resonator::RESONATORS)
        .map(|i| resonator::semitones(&p, i))
        .collect();
    println!(
        "chord mode, Minor: {got:?} (table {:?})",
        resonator::CHORDS[1]
    );
    assert!(
        got.iter()
            .zip(resonator::CHORDS[1])
            .all(|(a, b)| (a - b).abs() < 0.001),
        "the four intervals are the chord's, whatever the knobs say"
    );
    // The knob keeps its own value underneath (the C++ `setResonatorSemitones` in chord mode).
    p[resonator::param(2, resonator::OFF)] = 5.0;
    let third = resonator::semitones(&p, 2);
    println!("knob 3 at 5 st in chord mode: the interval is {third}");
    assert!((third - resonator::CHORDS[1][2]).abs() < 0.001);
    println!(
        "{} chords, {} names",
        resonator::CHORDS.len(),
        resonator::CHORD_NAMES.len()
    );
    assert!(resonator::CHORDS.len() == 11 && resonator::CHORD_NAMES.len() == 11);
    assert_eq!(
        resonator::CHORDS[0],
        [0.0, 4.0, 7.0, 12.0],
        "chord 0 is major"
    );
}

#[test]
fn resonator_rings_at_its_own_pitch_not_the_inputs() {
    let f0 = 220.0 * 2f64.powf(7.0 / 12.0);
    let at = res_gain(&mut make("resonator", &single(7.0, 0.9)), f0);
    let beside = res_gain(
        &mut make("resonator", &single(7.0, 0.9)),
        f0 * 2f64.powf(2.0 / 12.0),
    );
    println!("at its pitch {at:+.2} dB, a whole tone off {beside:+.2} dB");
    assert!(
        at > beside + 12.0,
        "it lifts its own frequency far above a whole tone away"
    );
}

#[test]
fn resonator_the_drawn_curve_is_the_sound() {
    let s = with(
        single(0.0, 0.85),
        &[("r2on", 1.0), ("r2off", 7.0), ("r2lvl", 0.6), ("mix", 0.7)],
    );
    let p = res_values(&s);
    let mut worst = 0.0f64;
    for hz in [110.0, 220.0, 329.63, 440.0, 1000.0, 3000.0] {
        let measured = res_gain(&mut make("resonator", &s), hz);
        let drawn = f64::from(resonator::response_db(&p, hz as f32, 0, RATE));
        println!("{hz} Hz: measured {measured:+.3} dB, drawn {drawn:+.3} dB");
        worst = worst.max((measured - drawn).abs());
    }
    println!("worst disagreement {worst:.3} dB");
    assert!(
        worst <= 1.0,
        "the curve the editor draws is the level a real tone comes out at"
    );
}

#[test]
fn resonator_feedback_is_the_ring_time_not_the_level() {
    let a = res_gain(&mut make("resonator", &single(0.0, 0.6)), 220.0);
    let b = res_gain(&mut make("resonator", &single(0.0, 0.95)), 220.0);
    println!("peak gain at feedback 0.6 {a:+.2} dB, at 0.95 {b:+.2} dB");
    assert!((a - b).abs() < 2.0, "more feedback does not make it louder");
    let dq = measured_decay(&mut make("resonator", &single(0.0, 0.6)), 220.0, 40.0);
    let ds = measured_decay(&mut make("resonator", &single(0.0, 0.95)), 220.0, 40.0);
    println!("40 dB decay: feedback 0.6 {dq:.3} s, 0.95 {ds:.3} s");
    assert!(ds > dq * 2.0, "it makes it ring longer");
    let s = single(0.0, 0.9);
    let predicted = f64::from(resonator::decay_seconds(&res_values(&s), 0));
    let actual = measured_decay(&mut make("resonator", &s), 220.0, 60.0);
    println!("the decay under the knob says {predicted:.3} s, measures {actual:.3} s");
    assert!(actual > predicted * 0.5 && actual < predicted * 2.0);
}

#[test]
fn resonator_at_zero_mix_is_a_wire() {
    let s = with(single(0.0, 0.95), &[("mix", 0.0)]);
    for hz in [220.0, 440.0, 1000.0] {
        let g = res_gain(&mut make("resonator", &s), hz);
        println!("mix 0, {hz} Hz: {g:+.4} dB");
        assert!(
            g.abs() <= 0.05,
            "a wire, however hard the loops are running"
        );
    }
}

#[test]
fn resonator_switched_off_is_out_of_the_sound() {
    let s = with(
        single(0.0, 0.9),
        &[("r2on", 0.0), ("r2off", 7.0), ("r2lvl", 1.0)],
    );
    let fifth = 220.0 * 2f64.powf(7.0 / 12.0);
    let g = res_gain(&mut make("resonator", &s), fifth);
    println!("an off resonator's pitch: {g:+.2} dB");
    assert!(g < 3.0, "an off resonator contributes nothing");
}

#[test]
fn resonator_master_scalers_multiply_and_the_cap_holds() {
    let p = res_values(&with(
        single(0.0, 0.5),
        &[("mfb", 1.5), ("mq", 2.0), ("mpan", -1.0), ("r1pan", 0.5)],
    ));
    let (fb, q, pan) = (
        resonator::feedback(&p, 0),
        resonator::q_of(&p, 0),
        resonator::pan_of(&p, 0),
    );
    println!("effective feedback {fb}, Q {q}, pan {pan}");
    assert!(
        (fb - 0.75).abs() < 1e-4,
        "master feedback scales the resonator's"
    );
    assert!((q - 4.0).abs() < 1e-4, "master Q scales its filter width");
    assert!(
        (pan + 0.5).abs() < 1e-4,
        "a negative master pan reverses the image"
    );
    let hot = res_values(&with(single(0.0, 0.995), &[("mfb", 1.5)]));
    let fb = resonator::feedback(&hot, 0);
    println!("0.995 x 1.5: {fb} (cap {})", resonator::MAX_FEEDBACK);
    assert!(fb <= resonator::MAX_FEEDBACK, "the feedback cap holds");
}

#[test]
fn resonator_stays_finite_at_the_cap_on_noise() {
    let mut s = settings(&[
        ("mode", 0.0),
        ("chord", 0.0),
        ("inmode", 1.0),
        ("root", 55.0),
        ("mfb", 1.5),
        ("mq", 4.0),
        ("mpan", 1.0),
        ("mix", 1.0),
        ("output", 12.0),
    ]);
    for i in 0..resonator::RESONATORS {
        let k = |w: &str| format!("r{}{w}", i + 1);
        s.push((k("on"), 1.0));
        s.push((k("off"), (i * 5) as f64));
        s.push((k("fb"), f64::from(resonator::MAX_FEEDBACK)));
        s.push((k("loc"), i as f64));
        s.push((k("q"), 12.0));
        s.push((k("lvl"), 1.0));
        s.push((k("pan"), 0.0));
    }
    let mut d = make("resonator", &s);
    let l: Vec<f32> = noise(1234, 10 * RATE as usize);
    let r: Vec<f32> = l.iter().map(|v| -v).collect();
    let out = through_in(&mut d, [&l, &r], 256);
    let worst = peak(&out[0]);
    println!("four loops at the cap on noise for ten seconds: peak {worst:.2}");
    assert!(worst.is_finite() && worst < 100.0, "finite and bounded");
}

// The C++ ring meter (`ringLevel`, slot `RING_SLOT`) is a peak envelope of each loop's output
// times its level; with one loop on and the mix at 1, that output is the wet signal, so the meter
// checks below read the output's peak over the last block instead.

fn last_block_peak(out: &[Vec<f32>; 2]) -> f32 {
    peak(&out[0][out[0].len() - 256..])
}

#[test]
fn resonator_rings_on_pitch_and_not_off_it() {
    let (_, on) = res_gain_db_at(
        &mut make("resonator", &single(0.0, 0.9)),
        220.0,
        0,
        0.2,
        2.0,
    );
    let (_, off) = res_gain_db_at(
        &mut make("resonator", &single(0.0, 0.9)),
        4000.0,
        0,
        0.2,
        2.0,
    );
    let (ring_on, ring_off) = (last_block_peak(&on), last_block_peak(&off));
    println!("ring on pitch {ring_on:.4}, off it {ring_off:.4}");
    assert!(
        ring_on > ring_off * 20.0,
        "the ring reads the resonance, not the input"
    );
    // Skipped: "the input meter is up in both cases" reads `inputLevel()`, a metering slot the
    // CLAP instance does not expose; the input there is the 0.2 tone itself.
    let muted = with(single(0.0, 0.9), &[("r1lvl", 0.0)]);
    let (_, m) = res_gain_db_at(&mut make("resonator", &muted), 220.0, 0, 0.2, 2.0);
    let off_loop = with(single(0.0, 0.9), &[("r1on", 0.0)]);
    let (_, o) = res_gain_db_at(&mut make("resonator", &off_loop), 220.0, 0, 0.2, 2.0);
    let (rm, ro) = (last_block_peak(&m), last_block_peak(&o));
    println!("at zero level {rm:e}, switched out {ro:e}");
    assert!(rm < 1e-4, "a resonator at zero level reads as silent");
    assert!(ro < 1e-4, "and so does one switched out");
}

#[test]
fn resonator_the_ring_outlives_the_input() {
    let s = with(single(0.0, 0.99), &[("root", 55.0)]);
    let mut d = make("resonator", &s);
    res_gain_db_at(&mut d, 55.0, 0, 0.2, 2.0);
    let silence = vec![0.0f32; RATE as usize];
    let out = through_in(&mut d, [&silence, &silence], 256);
    let ring = last_block_peak(&out);
    println!("a second after the input stopped, the ring's peak {ring:.4}");
    // Skipped: the other half, the input meter falling to nothing (`inputLevel`), is a metering
    // slot the CLAP instance does not expose.
    assert!(ring > 0.02, "the tail is still there");
}

// Skipped: the spectrum taps (`outputSpectrum`, `setSpectrumEnabled`) are the C++ device's own
// analyser; the Rust editor watches the output through the SDK's `OutputWatch`, not the device.

#[test]
fn resonator_the_registry_knows_about_it() {
    let d = open(&rust_bundle(), "resonator");
    println!(
        "opened resonator: {} parameters; DEF.name {}",
        d.params().len(),
        resonator::DEF.name
    );
    assert_eq!(resonator::DEF.name, "Resonator");
    assert_eq!(d.params().len(), resonator::DEF.params.len());
}
