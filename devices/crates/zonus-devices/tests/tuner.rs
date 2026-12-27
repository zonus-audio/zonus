//! Wave 2f: the tuner's C++ tests (`Tests_Tuner.cpp`, `Tests_PolyTuner.cpp`). The audio passes
//! through bit-identical to the frozen C++ in every null case (`port.rs`). A test instance has no
//! metering, so the device is driven as `process` drives it once the channels are summed
//! (`Tuner::hear`), and read where the C++ suite reads it. The test signals are the C++ suite's to
//! the sample: `PluckedString` and the noise draw from `zonus_dsp::Lcg48`
//! with the same seeds.

use zonus_device_sdk::Processor;
use zonus_devices::pitch_tracker::{PitchTracker, note_name};
use zonus_devices::tuner::auto_switch::AutoSwitch;
use zonus_devices::tuner::poly::Reading;
use zonus_devices::tuner::tunings::{self, ALL, MAX_STRINGS, Tuning};
use zonus_devices::tuner::{self, Mode, Tuner};
use zonus_dsp::Lcg48;

const SR: f64 = 48_000.0;
const BLOCK: usize = 256;
const TP: f64 = std::f64::consts::TAU;

fn cents_between(hz: f64, target: f64) -> f64 {
    1200.0 * (hz / target).log2()
}

/// One plucked string (the C++ `testsignal::PluckedString`): an inharmonic series, a decay, random
/// partial phases, partial h at 1/h^envelope.
struct PluckedString {
    inc: [f64; 16],
    phase: [f64; 16],
    gain: [f64; 16],
    a: f64,
    decay: f64,
    env: f64,
    start: i64,
    n: i64,
}

impl PluckedString {
    #[allow(clippy::too_many_arguments)]
    fn new(
        hz: f64,
        b: f64,
        amp: f64,
        decay_s: f64,
        start_s: f64,
        rng: &mut Lcg48,
        envelope: f64,
    ) -> Self {
        let f0 = hz / (1.0 + b).sqrt();
        let mut s = Self {
            inc: [0.0; 16],
            phase: [0.0; 16],
            gain: [0.0; 16],
            a: amp,
            decay: (-1.0 / (decay_s * SR)).exp(),
            env: 1.0,
            start: (start_s * SR) as i64,
            n: 0,
        };
        for h in 1..=16usize {
            let hf = h as f64;
            let fh = hf * f0 * (1.0 + b * hf * hf).sqrt();
            s.inc[h - 1] = if fh < SR * 0.45 { TP * fh / SR } else { 0.0 };
            s.phase[h - 1] = rng.next_double() * TP;
            s.gain[h - 1] = 1.0 / hf.powf(envelope);
        }
        s
    }

    fn next(&mut self) -> f32 {
        self.n += 1;
        if self.n - 1 < self.start {
            return 0.0;
        }
        let mut s = 0.0;
        for h in 0..16 {
            if self.inc[h] == 0.0 {
                continue;
            }
            s += self.phase[h].sin() * self.gain[h];
            self.phase[h] += self.inc[h];
        }
        let out = self.a * self.env * s;
        self.env *= self.decay;
        out as f32
    }
}

fn params(over: &[(usize, f64)]) -> Vec<f64> {
    let mut p: Vec<f64> = tuner::DEF.params.iter().map(|s| s.default).collect();
    for &(i, v) in over {
        p[i] = v;
    }
    p
}

fn make(p: &[f64]) -> Tuner {
    let mut d = Tuner::default();
    d.activate(SR, BLOCK as u32);
    d.prime(p);
    d
}

/// Whole blocks of `sample(i)`, rounded up, as the C++ `run`.
fn run(d: &mut Tuner, p: &[f64], seconds: f64, mut sample: impl FnMut(usize) -> f32) {
    let blocks = (seconds * SR / BLOCK as f64).ceil() as usize;
    let mut buf = [0.0f32; BLOCK];
    let mut i = 0;
    for _ in 0..blocks {
        for v in &mut buf {
            *v = sample(i);
            i += 1;
        }
        d.hear(&buf, p);
    }
}

fn play(d: &mut Tuner, p: &[f64], strings: &mut [PluckedString], seconds: f64) {
    run(d, p, seconds, |_| {
        strings.iter_mut().map(PluckedString::next).sum()
    });
}

fn strum(t: &Tuning, capo: i32, ref_a: f32, detune: &[f64], rng: &mut Lcg48) -> Vec<PluckedString> {
    (0..t.count)
        .map(|s| {
            let target = f64::from(tunings::string_hz(t, s, capo, ref_a));
            let hz = target * 2f64.powf(detune[s] / 1200.0);
            let b = if t.midi[s] < 55 { 1.0e-4 } else { 4.0e-5 };
            PluckedString::new(
                hz,
                b,
                0.08,
                2.5 - 0.25 * s as f64,
                0.01 * s as f64,
                rng,
                1.0,
            )
        })
        .collect()
}

fn reading(d: &Tuner, s: usize) -> Reading {
    d.poly().reading(s)
}

fn heard_now(d: &Tuner) -> usize {
    (0..d.poly().num_strings())
        .filter(|&s| reading(d, s).heard)
        .count()
}

#[derive(Default, Debug)]
struct Worst {
    clean: f64,
    shared: f64,
    heard: usize,
}

fn worst_error(d: &Tuner, detune: &[f64]) -> Worst {
    let mut w = Worst::default();
    for s in 0..d.poly().num_strings() {
        let r = reading(d, s);
        if !r.heard {
            continue;
        }
        w.heard += 1;
        let e = (f64::from(r.cents) - detune[s]).abs();
        if r.shared {
            w.shared = w.shared.max(e);
        } else {
            w.clean = w.clean.max(e);
        }
    }
    w
}

fn describe(d: &Tuner, detune: &[f64]) -> String {
    (0..d.poly().num_strings())
        .map(|s| {
            let r = reading(d, s);
            format!(
                "\n  string {s} want {:.1} got {} level {:.1} dB{}",
                detune.get(s).copied().unwrap_or(0.0),
                if r.heard {
                    format!("{:.2}", r.cents)
                } else {
                    "-".into()
                },
                20.0 * r.level.max(1e-9).log10(),
                if r.shared { " shared" } else { "" }
            )
        })
        .collect()
}

fn tracker_reading(
    t: &mut PitchTracker,
    seconds: f64,
    mut sample: impl FnMut(usize) -> f32,
) -> f32 {
    let total = (seconds * SR) as usize;
    let mut i = 0;
    let mut buf = vec![0.0f32; BLOCK];
    let mut at = 0;
    while at < total {
        let n = BLOCK.min(total - at);
        for v in &mut buf[..n] {
            *v = sample(i);
            i += 1;
        }
        t.process(&buf[..n]);
        at += BLOCK;
    }
    t.frequency()
}

// --- Tests_Tuner.cpp ------------------------------------------------------------------------------

#[test]
fn pure_sines_from_a_bass_low_b_to_e5_within_three_cents() {
    let strings = [
        ("B0", 30.87),
        ("E1", 41.20),
        ("E2", 82.41),
        ("A2", 110.00),
        ("D3", 146.83),
        ("G3", 196.00),
        ("B3", 246.94),
        ("E4", 329.63),
        ("E5", 659.26),
    ];
    for (name, f) in strings {
        let mut t = PitchTracker::default();
        t.prepare(SR);
        let got = tracker_reading(&mut t, 0.6, |i| (TP * f * i as f64 / SR).sin() as f32);
        let cents = if got > 0.0 {
            cents_between(f64::from(got), f)
        } else {
            9999.0
        };
        println!("{name}: {got:.2} Hz ({cents:+.3} cents)");
        assert!(cents.abs() < 3.0, "{name}");
    }
}

#[test]
fn a_harmonic_rich_low_e_reads_its_fundamental() {
    let mut t = PitchTracker::default();
    t.prepare(SR);
    let f = 82.41;
    let got = tracker_reading(&mut t, 0.6, |i| {
        let mut s = 0.0;
        let mut h = 1.0;
        while h <= 40.0 && f * h < SR * 0.45 {
            s += (TP * f * h * i as f64 / SR).sin() / h;
            h += 1.0;
        }
        (0.5 * s) as f32
    });
    println!("saw-like low E: {got:.2} Hz");
    assert!(got > 0.0 && cents_between(f64::from(got), f).abs() < 5.0);
}

#[test]
fn silence_and_noise_read_no_confident_pitch_and_one_quiet_block_does_not_drop_it() {
    let mut t = PitchTracker::default();
    t.prepare(SR);
    let silent = tracker_reading(&mut t, 0.3, |_| 0.0);
    let mut t2 = PitchTracker::default();
    t2.prepare(SR);
    let mut rng = Lcg48::new(1);
    let noisy = tracker_reading(&mut t2, 0.3, |_| rng.next_float() * 2.0 - 1.0);
    println!(
        "silence {silent}, noise {noisy} at clarity {}",
        t2.clarity()
    );
    assert_eq!(silent, 0.0);
    assert!(noisy == 0.0 || t2.clarity() < 0.6);
    let mut t = PitchTracker::default();
    t.prepare(SR);
    tracker_reading(&mut t, 0.5, |i| (TP * 146.83 * i as f64 / SR).sin() as f32);
    let before = t.frequency();
    t.process(&[0.0; 256]);
    println!(
        "D3 {before:.2} Hz, after a quiet block {:.2}",
        t.frequency()
    );
    assert!(before > 0.0 && t.frequency() > 0.0);
}

#[test]
fn note_names_against_the_reference_a() {
    let (n, c) = note_name(440.0, 440.0);
    assert_eq!((n.as_str(), c), ("A4", 0));
    assert_eq!(note_name(110.0, 440.0).0, "A2");
    let (_, c444) = note_name(444.0, 440.0);
    let (_, c444b) = note_name(444.0, 444.0);
    println!("444 against 440: {c444:+} cents; against 444: {c444b:+}");
    assert!(c444 > 10 && c444 < 20 && c444b == 0);
}

#[test]
fn an_inharmonic_string_reads_its_fundamental_within_half_a_cent() {
    let strs = [
        ("B0", 30.868),
        ("E1", 41.203),
        ("E2", 82.407),
        ("A2", 110.0),
        ("G3", 196.0),
        ("E4", 329.628),
    ];
    let mut worst = (0.0f64, String::new());
    for (name, hz) in strs {
        for b in [0.0, 2.0e-5, 1.0e-4] {
            for envelope in [1.0, 2.0] {
                let p = params(&[]);
                let mut d = make(&p);
                let mut rng = Lcg48::new(11);
                let mut string = PluckedString::new(hz, b, 0.3, 2.5, 0.0, &mut rng, envelope);
                for _ in 0..(SR / BLOCK as f64) as usize {
                    let buf: Vec<f32> = (0..BLOCK).map(|_| string.next()).collect();
                    d.hear(&buf, &p);
                }
                let got = d.tracker().frequency();
                let cents = if got > 0.0 {
                    cents_between(f64::from(got), hz)
                } else {
                    9999.0
                };
                if cents.abs() >= worst.0 {
                    worst = (
                        cents.abs(),
                        format!("{name} b {b} 1/h^{envelope}: {cents:.3}"),
                    );
                }
            }
        }
    }
    println!("worst: {}", worst.1);
    assert!(worst.0 < 0.5);
}

#[test]
fn on_a_strummed_chord_the_refinement_never_moves_a_reading_more_than_15_cents() {
    let mut plain = PitchTracker::default();
    let mut refined = PitchTracker::default();
    plain.prepare(SR);
    refined.prepare(SR);
    refined.set_phase_refinement(true);
    let mut rng = Lcg48::new(5);
    let mut chord: Vec<PluckedString> = [82.407, 110.0, 146.83, 196.0, 246.94, 329.63]
        .iter()
        .map(|&hz| PluckedString::new(hz, 1.0e-4, 0.1, 2.0, 0.0, &mut rng, 1.0))
        .collect();
    let (mut worst, mut compared, mut moved) = (0.0f64, 0, 0);
    for _ in 0..(2.0 * SR / BLOCK as f64) as usize {
        let buf: Vec<f32> = (0..BLOCK)
            .map(|_| chord.iter_mut().map(PluckedString::next).sum())
            .collect();
        plain.process(&buf);
        refined.process(&buf);
        if plain.frequency() > 0.0 && refined.frequency() > 0.0 {
            let c =
                cents_between(f64::from(refined.frequency()), f64::from(plain.frequency())).abs();
            worst = worst.max(c);
            compared += 1;
            moved += usize::from(c > 0.01);
        }
    }
    println!("{worst:.2} cents at worst over {compared} readings, {moved} moved");
    assert!(compared > 100 && worst <= 15.0 + 1e-6);
}

#[test]
fn a_retuned_a_string_reads_its_new_pitch_within_300_ms() {
    let p = params(&[]);
    let mut d = make(&p);
    let (from, to) = (
        110.0 * 2f64.powf(20.0 / 1200.0),
        110.0 * 2f64.powf(-3.0 / 1200.0),
    );
    let change = (SR / BLOCK as f64) as usize;
    let mut phase = 0.0f64;
    for blk in 0..change + (0.3 * SR / BLOCK as f64) as usize {
        let buf: Vec<f32> = (0..BLOCK)
            .map(|_| {
                phase += TP * if blk < change { from } else { to } / SR;
                (1..=8)
                    .map(|h| (0.2 * (h as f64 * phase).sin() / h as f64) as f32)
                    .sum()
            })
            .collect();
        d.hear(&buf, &p);
    }
    let got = d.tracker().frequency();
    let cents = cents_between(f64::from(got), 110.0);
    println!("after the retune: {cents:+.2} cents");
    assert!((cents + 3.0).abs() < 0.5);
}

// --- Tests_PolyTuner.cpp --------------------------------------------------------------------------

#[test]
fn the_tunings_are_lowest_first_named_once_and_standard_is_index_0() {
    let mut names: Vec<&str> = ALL.iter().map(|t| t.name).collect();
    let ascending = ALL
        .iter()
        .all(|t| (1..t.count).all(|s| t.midi[s] > t.midi[s - 1]));
    let sized = ALL.iter().all(|t| (4..=MAX_STRINGS).contains(&t.count));
    names.sort_unstable();
    names.dedup();
    let std6 = tunings::at(0);
    println!("{} tunings, {} names", ALL.len(), names.len());
    assert!(ascending && sized && names.len() == ALL.len());
    assert!(std6.name == "Guitar Standard" && std6.midi[0] == 40 && std6.midi[5] == 64);
    assert!((tunings::string_hz(std6, 1, 0, 440.0) - 110.0).abs() < 0.01);
    assert_eq!(Mode::of(&params(&[])), Mode::Single);
}

#[test]
fn a_standard_strum_reads_every_string() {
    let detune = [7.0, -4.0, 0.0, 12.0, -9.0, 3.0];
    let mut worst = [(Worst::default(), 99usize), (Worst::default(), 99usize)];
    let mut shared_flags = true;
    for seed in [7, 29, 31, 37, 41] {
        let p = params(&[(tuner::MODE, 1.0)]);
        let mut d = make(&p);
        let mut rng = Lcg48::new(seed);
        let mut strings = strum(tunings::at(0), 0, 440.0, &detune, &mut rng);
        for at in 0..2 {
            play(&mut d, &p, &mut strings, if at == 0 { 1.0 } else { 0.5 });
            let w = worst_error(&d, &detune);
            println!(
                "seed {seed} at {}: {w:?}",
                if at == 0 { "1.0 s" } else { "1.5 s" }
            );
            let r = &mut worst[at];
            r.1 = r.1.min(w.heard);
            r.0.clean = r.0.clean.max(w.clean);
            r.0.shared = r.0.shared.max(w.shared);
            if w.clean >= 0.1 || w.shared >= if at == 0 { 2.5 } else { 1.0 } {
                println!("{}", describe(&d, &detune));
            }
        }
        shared_flags &= reading(&d, 4).shared && reading(&d, 5).shared && !reading(&d, 0).shared;
    }
    println!("at 1.0 s {:?}, at 1.5 s {:?}", worst[0], worst[1]);
    assert!(worst[0].0.clean < 0.1 && worst[0].0.shared < 2.5 && worst[0].1 == 6);
    assert!(worst[1].0.clean < 0.1 && worst[1].0.shared < 1.0);
    assert!(shared_flags, "B3 and E4 shared, low E not");
}

#[test]
fn a_lone_low_e_lights_only_the_low_e() {
    for envelope in [1.0, 2.0] {
        for seed in [11, 43] {
            let p = params(&[(tuner::MODE, 1.0)]);
            let mut d = make(&p);
            let mut rng = Lcg48::new(seed);
            let hz = f64::from(tunings::string_hz(tunings::at(0), 0, 0, 440.0));
            let mut e2 = PluckedString::new(hz, 1.0e-4, 0.3, 2.5, 0.0, &mut rng, envelope);
            let mut others = 0;
            for _ in 0..(1.5 * SR / BLOCK as f64).ceil() as usize {
                let buf: Vec<f32> = (0..BLOCK).map(|_| e2.next()).collect();
                d.hear(&buf, &p);
                others = others.max((1..6).filter(|&s| reading(&d, s).heard).count());
            }
            println!(
                "1/h^{envelope}, seed {seed}: low E {}, others at once {others}",
                reading(&d, 0).heard
            );
            assert!(
                reading(&d, 0).heard && others == 0,
                "{}",
                describe(&d, &[0.0; 6])
            );
        }
    }
}

#[test]
fn silence_and_white_noise_light_no_string() {
    let p = params(&[(tuner::MODE, 1.0)]);
    let mut d = make(&p);
    run(&mut d, &p, 1.0, |_| 0.0);
    let mut n = make(&p);
    let mut rng = Lcg48::new(3);
    run(&mut n, &p, 1.0, |_| (rng.next_float() * 2.0 - 1.0) * 0.3);
    println!("heard: silence {}, noise {}", heard_now(&d), heard_now(&n));
    assert_eq!(heard_now(&d) + heard_now(&n), 0);
}

#[test]
fn an_a_string_40_cents_flat_reads_minus_40() {
    let p = params(&[(tuner::MODE, 1.0)]);
    let mut d = make(&p);
    let mut rng = Lcg48::new(5);
    let hz = f64::from(tunings::string_hz(tunings::at(0), 1, 0, 440.0)) * 2f64.powf(-40.0 / 1200.0);
    let mut a2 = PluckedString::new(hz, 1.0e-4, 0.3, 2.5, 0.0, &mut rng, 1.0);
    run(&mut d, &p, 1.5, |_| a2.next());
    let r = reading(&d, 1);
    println!("A2: {:?}", r);
    assert!(r.heard && (r.cents + 40.0).abs() < 1.0);
}

#[test]
fn a_five_string_bass_and_an_eight_string_read_every_string() {
    let bass = 13;
    assert_eq!(tunings::at(bass).name, "5-String Bass");
    let detune = [-6.0, 5.0, 0.0, -3.0, 8.0];
    let p = params(&[(tuner::MODE, 1.0), (tuner::TUNING, f64::from(bass))]);
    let mut d = make(&p);
    let mut rng = Lcg48::new(13);
    let mut strings = strum(tunings::at(bass), 0, 440.0, &detune, &mut rng);
    play(&mut d, &p, &mut strings, 1.5);
    let w = worst_error(&d, &detune);
    println!("bass: {w:?}");
    assert!(
        w.heard == 5 && w.clean.max(w.shared) < 0.1,
        "{}",
        describe(&d, &detune)
    );

    let eight = 10;
    assert_eq!(tunings::at(eight).name, "8-String Standard");
    let detune = [5.0, -7.0, 2.0, -3.0, 9.0, -1.0, 4.0, -6.0];
    let p = params(&[(tuner::MODE, 1.0), (tuner::TUNING, f64::from(eight))]);
    let mut d = make(&p);
    let mut rng = Lcg48::new(23);
    let mut strings = strum(tunings::at(eight), 0, 440.0, &detune, &mut rng);
    play(&mut d, &p, &mut strings, 1.0);
    let w = worst_error(&d, &detune);
    println!("eight: {w:?}");
    assert!(
        w.heard == 8 && w.clean < 0.25 && w.shared < 2.0,
        "{}",
        describe(&d, &detune)
    );
}

fn dying_strum(rng: &mut Lcg48) -> Vec<PluckedString> {
    (0..6)
        .map(|s| {
            let hz = f64::from(tunings::string_hz(tunings::at(0), s, 0, 440.0));
            let decay = if s == 0 { 4.0 } else { 0.25 };
            PluckedString::new(hz, 1.0e-4, 0.08, decay, 0.01 * s as f64, rng, 1.0)
        })
        .collect()
}

#[test]
fn dead_strings_go_dark_while_the_low_e_rings() {
    let p = params(&[(tuner::MODE, 1.0)]);
    let mut d = make(&p);
    let mut rng = Lcg48::new(29);
    let mut strings = dying_strum(&mut rng);
    play(&mut d, &p, &mut strings, 0.5);
    let at_first = heard_now(&d);
    play(&mut d, &p, &mut strings, 1.5);
    let dead_lit = (1..6).filter(|&s| reading(&d, s).heard).count();
    println!("{at_first} lit at the strum, {dead_lit} dead strings lit at 2 s");
    assert!(
        at_first == 6 && reading(&d, 0).heard && dead_lit == 0,
        "{}",
        describe(&d, &[0.0; 6])
    );
}

#[test]
fn a_string_turned_while_ringing_reads_its_new_pitch() {
    let p = params(&[(tuner::MODE, 1.0)]);
    let mut d = make(&p);
    let (from, to) = (
        110.0 * 2f64.powf(15.0 / 1200.0),
        110.0 * 2f64.powf(-2.0 / 1200.0),
    );
    let change = SR as usize;
    let mut phase = 0.0f64;
    run(&mut d, &p, 2.0, |i| {
        phase += TP * if i < change { from } else { to } / SR;
        (0.2 * (1..=8)
            .map(|h| (h as f64 * phase).sin() / h as f64)
            .sum::<f64>()) as f32
    });
    let r = reading(&d, 1);
    println!("A2 after the turn: {:?}", r);
    assert!(r.heard && (r.cents + 2.0).abs() < 0.1);
}

#[test]
fn a_capo_and_a_442_reference_raise_every_target() {
    let detune = [4.0, -2.0, 6.0, -5.0, 2.0, -3.0];
    let p = params(&[
        (tuner::MODE, 1.0),
        (tuner::CAPO, 2.0),
        (tuner::REF_A, 442.0),
    ]);
    let mut d = make(&p);
    let mut rng = Lcg48::new(17);
    let mut strings = strum(tunings::at(0), 2, 442.0, &detune, &mut rng);
    play(&mut d, &p, &mut strings, 1.0);
    let w = worst_error(&d, &detune);
    let target = reading(&d, 0).target_hz;
    println!("capo 2, A = 442: {w:?}; the low target {target:.3} Hz");
    assert!(
        w.heard == 6 && w.clean < 0.1 && w.shared < 2.0,
        "{}",
        describe(&d, &detune)
    );
    assert!((target - tunings::string_hz(tunings::at(0), 0, 2, 442.0)).abs() < 0.001);
}

#[test]
fn a_mode_change_starts_the_analysis_clean() {
    let poly = params(&[(tuner::MODE, 1.0)]);
    let single = params(&[]);
    let mut d = make(&poly);
    let mut rng = Lcg48::new(19);
    let mut strings = strum(tunings::at(0), 0, 440.0, &[0.0; 6], &mut rng);
    play(&mut d, &poly, &mut strings, 1.0);
    run(&mut d, &single, 0.6, |i| {
        (0.3 * (TP * 196.0 * i as f64 / SR).sin()) as f32
    });
    let hz = d.tracker().frequency();
    run(&mut d, &poly, 0.05, |_| 0.0);
    println!(
        "single after poly: {hz:.2} Hz; back in poly {} heard",
        heard_now(&d)
    );
    assert!(cents_between(f64::from(hz), 196.0).abs() < 3.0);
    assert_eq!(heard_now(&d), 0);
}

#[test]
fn auto_enters_poly_at_two_strings_and_leaves_after_half_a_second_of_none() {
    let mut sw = AutoSwitch::default();
    let block = BLOCK as f64 / SR;
    let mut feed = |heard: usize, seconds: f64| {
        let mut poly = sw.shows_poly();
        let mut t = 0.0;
        while t < seconds {
            poly = sw.update(heard, block);
            t += block;
        }
        poly
    };
    assert!(!feed(1, 1.0), "one string is a single note");
    assert!(feed(2, 0.01), "two are a strum");
    assert!(feed(1, 3.0), "one still ringing keeps poly");
    assert!(feed(0, 0.4), "0.4 s of nothing is not enough");
    assert!(
        feed(1, 0.05) && feed(0, 0.4),
        "a string again restarts the quiet"
    );
    assert!(!feed(0, 0.2), "half a second in a row leaves");
    assert!(!feed(1, 0.5), "one string after that is single again");
}

#[test]
fn auto_shows_every_string_after_a_strum_and_one_note_otherwise() {
    let p = params(&[(tuner::MODE, 2.0)]);
    assert_eq!(Mode::of(&p), Mode::Auto);
    let mut d = make(&p);
    let mut rng = Lcg48::new(7);
    let mut strings = strum(tunings::at(0), 0, 440.0, &[0.0; 6], &mut rng);
    play(&mut d, &p, &mut strings, 1.0);
    println!(
        "after a strum: {:?}, {} heard",
        d.display_mode(&p),
        heard_now(&d)
    );
    assert_eq!(d.display_mode(&p), Mode::Poly);

    let mut d = make(&p);
    let mut rng = Lcg48::new(11);
    let hz = f64::from(tunings::string_hz(tunings::at(0), 0, 0, 440.0));
    let mut e2 = PluckedString::new(hz, 1.0e-4, 0.3, 2.5, 0.0, &mut rng, 1.0);
    let mut poly_blocks = 0;
    for _ in 0..(1.5 * SR / BLOCK as f64) as usize {
        let buf: Vec<f32> = (0..BLOCK).map(|_| e2.next()).collect();
        d.hear(&buf, &p);
        poly_blocks += usize::from(d.display_mode(&p) == Mode::Poly);
    }
    let got = d.tracker().frequency();
    let cents = cents_between(f64::from(got), 82.4069);
    println!("a lone low E: {poly_blocks} blocks in poly, single reads {got:.3} Hz ({cents:+.3})");
    assert_eq!(poly_blocks, 0);
    assert!(note_name(got, 440.0).0 == "E2" && cents.abs() < 0.5);
}

#[test]
fn auto_holds_poly_while_a_string_rings_and_returns_to_single() {
    let p = params(&[(tuner::MODE, 2.0)]);
    let mut d = make(&p);
    let mut rng = Lcg48::new(29);
    let mut strings = dying_strum(&mut rng);
    let (mut saw_poly, mut held_on_one, mut dropped_early) = (false, false, false);
    for _ in 0..(2.0 * SR / BLOCK as f64) as usize {
        let buf: Vec<f32> = (0..BLOCK)
            .map(|_| strings.iter_mut().map(PluckedString::next).sum())
            .collect();
        d.hear(&buf, &p);
        let poly = d.display_mode(&p) == Mode::Poly;
        let heard = heard_now(&d);
        saw_poly |= poly;
        held_on_one |= poly && heard == 1;
        dropped_early |= saw_poly && !poly && heard > 0;
    }
    let dead_lit = (1..6).filter(|&s| reading(&d, s).heard).count();
    println!(
        "poly {saw_poly}, held on one {held_on_one}, dropped early {dropped_early}, {dead_lit} dead lit"
    );
    assert!(saw_poly && held_on_one && !dropped_early);
    assert!(reading(&d, 0).heard && dead_lit == 0);
    run(&mut d, &p, 1.5, |_| 0.0);
    assert_eq!(d.display_mode(&p), Mode::Single);
    run(&mut d, &p, 0.8, |i| {
        (0.3 * (TP * 261.63 * i as f64 / SR).sin()) as f32
    });
    let hz = d.tracker().frequency();
    println!("a C4 afterwards: {:?}, {hz:.2} Hz", d.display_mode(&p));
    assert!(d.display_mode(&p) == Mode::Single && cents_between(f64::from(hz), 261.63).abs() < 3.0);
}
