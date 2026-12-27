//! Wave 2e: the C++ tests of the detune, the harmoniser and the whammy (`Tests_Detune.cpp`,
//! `Tests_Harmoniser.cpp`, `Tests_Whammy.cpp`) played through the Rust bundle. The C++ reads
//! `reportedLatencySamples`, `currentInterval`, `detectedHz` and `currentSemitones` off the device;
//! a test instance has no metering, so the latency is the host's query (the number the host is
//! told), and the rest is read from the audio or from the Rust pure functions the device runs.

use std::f64::consts::PI;

use zonus_device_testkit::{Input, Instance};
use zonus_devices::harmoniser::{Scale, diatonic_interval};
use zonus_devices::pitch_tracker::PitchTracker;
use zonus_devices::whammy::{Mode, semitones_for};

use crate::null::{RATE, apply, open, rust_bundle};

pub(crate) type Patch = Vec<(&'static str, f64)>;

/// The C++ tests' block.
const BLOCK: usize = 256;

pub(crate) fn make(device: &str, patch: &Patch) -> Instance {
    let mut d = open(&rust_bundle(), device);
    apply(&mut d, patch);
    d
}

/// Twelve partials at 1/k: a played note rather than a sine (a vocoder locks onto peaks, and a
/// single peak is the hard case).
pub(crate) fn rich_tone(i: usize, hz: f64) -> f32 {
    let s: f64 = (1..=12)
        .map(|k| (2.0 * PI * hz * k as f64 * i as f64 / RATE).sin() / k as f64)
        .sum();
    (0.5 * s * 2.0 / PI) as f32
}

/// One block of both channels through `d`.
pub(crate) fn block(d: &mut Instance, l: Vec<f32>, r: Vec<f32>) -> [Vec<f32>; 2] {
    let o = d
        .run(&Input {
            main: &[l, r],
            sidechains: &[],
            params: &[],
            notes: &[],
            midi: &[],
        })
        .main;
    [o[0].clone(), o[1].clone()]
}

/// `seconds` of `sample` on both channels, a block at a time; both channels out.
pub(crate) fn run(
    d: &mut Instance,
    mut sample: impl FnMut(usize) -> f32,
    seconds: f64,
) -> [Vec<f32>; 2] {
    let total = (seconds * RATE) as usize;
    let mut out = [Vec::new(), Vec::new()];
    let mut at = 0;
    while at < total {
        let x: Vec<f32> = (at..at + BLOCK).map(&mut sample).collect();
        let [l, r] = block(d, x.clone(), x);
        out[0].extend_from_slice(&l);
        out[1].extend_from_slice(&r);
        at += BLOCK;
    }
    out
}

/// The fundamental through the tracker, as the C++ tests read it: the median of the 1024-sample
/// hops whose clarity passes 0.9, or 0 when none does.
pub(crate) fn measure_fundamental(v: &[f32], from: usize, to: usize) -> f64 {
    let to = to.min(v.len());
    let mut tracker = PitchTracker::default();
    tracker.prepare(RATE);
    let mut good = Vec::new();
    let mut at = from;
    while at + 1024 <= to {
        tracker.process(&v[at..at + 1024]);
        if tracker.clarity() > 0.9 {
            good.push(f64::from(tracker.frequency()));
        }
        at += 1024;
    }
    if good.is_empty() {
        return 0.0;
    }
    good.sort_by(f64::total_cmp);
    good[good.len() / 2]
}

pub(crate) fn cents(got: f64, want: f64) -> f64 {
    if got > 0.0 {
        1200.0 * (got / want).log2()
    } else {
        1.0e9
    }
}

/// A narrow band-pass (the cookbook's, constant peak gain), so a beat is the fundamental's alone.
pub(crate) fn isolate(v: &mut [f32], centre: f64, q: f64) {
    let w0 = 2.0 * PI * centre / RATE;
    let alpha = w0.sin() / (2.0 * q);
    let (b0, b2) = (alpha, -alpha);
    let (a0, a1, a2) = (1.0 + alpha, -2.0 * w0.cos(), 1.0 - alpha);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for s in v.iter_mut() {
        let x = f64::from(*s);
        let y = (b0 * x + b2 * x2 - a1 * y1 - a2 * y2) / a0;
        x2 = x1;
        x1 = x;
        y2 = y1;
        y1 = y;
        *s = y as f32;
    }
}

/// How fast the envelope rises and falls, Hz: two voices a few cents apart beat at their
/// difference. Four poles at 25 Hz on the rectified signal, mean crossings with hysteresis at a
/// quarter of the depth; no modulation is no beat.
pub(crate) fn beat_rate(v: &[f32], from: usize, to: usize) -> f64 {
    let to = to.min(v.len());
    if from + 2 >= to {
        return 0.0;
    }
    let coef = 1.0 - (-2.0 * PI * 25.0 / RATE).exp();
    let (mut s1, mut s2, mut s3, mut s4) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let env: Vec<f64> = v[from..to]
        .iter()
        .map(|x| {
            s1 += coef * (f64::from(x.abs()) - s1);
            s2 += coef * (s1 - s2);
            s3 += coef * (s2 - s3);
            s4 += coef * (s3 - s4);
            s4
        })
        .collect();
    let mean = env.iter().sum::<f64>() / env.len() as f64;
    let (lo, hi) = env
        .iter()
        .fold((env[0], env[0]), |(l, h), e| (l.min(*e), h.max(*e)));
    if mean <= 1.0e-9 || (hi - lo) / mean < 0.05 {
        return 0.0;
    }
    let h = 0.25 * (hi - lo);
    let (mut crossings, mut first, mut last, mut armed) = (0usize, 0usize, 0usize, false);
    for i in 1..env.len() {
        if env[i] < mean - h {
            armed = true;
        } else if armed && env[i - 1] <= mean && env[i] > mean {
            armed = false;
            if crossings == 0 {
                first = i;
            }
            crossings += 1;
            last = i;
        }
    }
    if crossings < 2 || last == first {
        return 0.0;
    }
    (crossings - 1) as f64 * RATE / (last - first) as f64
}

/// A linear chirp at half scale: it matches a delayed copy of itself at one lag only.
pub(crate) fn chirp(from: f64, to: f64, seconds: f64) -> Vec<f32> {
    let n = (seconds * RATE) as usize;
    let mut phase = 0.0f64;
    (0..n)
        .map(|i| {
            let hz = from + (to - from) * (i as f64 / n as f64);
            phase += 2.0 * PI * hz / RATE;
            (0.5 * phase.sin()) as f32
        })
        .collect()
}

/// The lag at which `out` best matches `input`.
pub(crate) fn best_lag(input: &[f32], out: &[f32], max_lag: usize) -> usize {
    let window = 8192;
    let base = max_lag + window;
    (0..=max_lag)
        .map(|lag| {
            let dot: f64 = (0..window)
                .map(|i| f64::from(input[base + i - lag]) * f64::from(out[base + i]))
                .sum();
            (lag, dot)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0, |(lag, _)| lag)
}

fn rms_from(v: &[f32], from: usize) -> f64 {
    let s: f64 = v[from..].iter().map(|x| f64::from(*x).powi(2)).sum();
    (s / (v.len() - from).max(1) as f64).sqrt()
}

fn peak(v: &[f32]) -> f32 {
    v.iter().fold(0.0f32, |m, x| m.max(x.abs()))
}

// --- the detune ----------------------------------------------------------------------------------

#[test]
fn detune_beats_at_roughly_the_rate_its_interval_implies_and_faster_with_more_cents() {
    let mut beats = Vec::new();
    for c in [12.0f64, 25.0, 40.0] {
        // Width 0 so both voices are in both channels; mix 1 so the dry is not in the way.
        let mut d = make(
            "detune",
            &vec![
                ("cents", c),
                ("mix", 1.0),
                ("width", 0.0),
                ("quality", 2.0),
                ("output", 0.0),
            ],
        );
        let [mut l, _] = run(&mut d, |i| rich_tone(i, 220.0), 7.0);
        isolate(&mut l, 220.0, 12.0);
        let from = d.latency() as usize * 2 + RATE as usize / 2;
        let got = beat_rate(&l, from, from + (RATE * 4.0) as usize);
        let want = 220.0 * (2f64.powf(c / 1200.0) - 2f64.powf(-c / 1200.0));
        println!(
            "{c} cents on 220 Hz: predicted {want:.2} Hz beat, measured {got:.2} Hz ({:.1} effective cents)",
            got / 0.254
        );
        // Held to the order, as the C++ is: the shifter lands small downward shifts short.
        assert!(got > want * 0.55 && got < want * 1.45);
        beats.push(got);
    }
    println!("more cents, a faster beat: {beats:?}");
    assert!(beats[0] < beats[1] && beats[1] < beats[2]);
}

#[test]
fn detune_at_zero_cents_is_one_voice_and_nothing_beats() {
    let mut d = make(
        "detune",
        &vec![
            ("cents", 0.0),
            ("mix", 1.0),
            ("width", 0.0),
            ("quality", 2.0),
        ],
    );
    let [mut l, _] = run(&mut d, |i| rich_tone(i, 220.0), 7.0);
    isolate(&mut l, 220.0, 12.0);
    let from = d.latency() as usize * 2 + RATE as usize / 2;
    let got = beat_rate(&l, from, from + (RATE * 4.0) as usize);
    println!("zero cents: {got:.2} Hz of beating");
    assert!(got < 0.5);
}

#[test]
fn detune_delays_the_dry_by_exactly_what_the_wet_costs_and_tells_the_host() {
    let mut d = make(
        "detune",
        &vec![("cents", 12.0), ("mix", 0.0), ("quality", 1.0)],
    );
    let input = chirp(200.0, 2000.0, 4.0);
    let [l, _] = run(&mut d, |i| input.get(i).copied().unwrap_or(0.0), 4.0);
    let reported = d.latency() as usize;
    let measured = best_lag(&input, &l, reported * 2);
    println!("dry path: reported {reported} samples, measured {measured}");
    assert!(reported > 0);
    assert!(measured.abs_diff(reported) <= 64);
}

#[test]
fn detune_moves_the_dry_delay_with_quality_mid_play() {
    let mut d = make(
        "detune",
        &vec![("cents", 12.0), ("mix", 0.0), ("quality", 0.0)],
    );
    let input = chirp(200.0, 2000.0, 4.0);
    // A block boundary about a second in.
    let switch_at = RATE as usize / BLOCK * BLOCK;
    let mut out = Vec::new();
    let mut before = 0;
    let mut at = 0;
    while at + BLOCK <= input.len() {
        if at == switch_at {
            before = d.latency();
            apply(&mut d, &vec![("quality", 2.0)]);
        }
        let x = input[at..at + BLOCK].to_vec();
        out.extend(block(&mut d, x.clone(), x)[0].clone());
        at += BLOCK;
    }
    let after = d.latency();
    let measured = best_lag(
        &input[switch_at..out.len()],
        &out[switch_at..],
        after as usize * 2,
    );
    println!("dry across Low -> High mid-play: reported {before} -> {after}, measured {measured}");
    assert!(after > before);
    assert_eq!(measured, after as usize);
}

#[test]
fn detune_quality_is_a_latency_and_moving_it_republishes() {
    let mut d = make("detune", &vec![("quality", 0.0)]);
    block(&mut d, vec![0.0; BLOCK], vec![0.0; BLOCK]);
    let low = d.latency();
    apply(&mut d, &vec![("quality", 2.0)]);
    block(&mut d, vec![0.0; BLOCK], vec![0.0; BLOCK]);
    let high = d.latency();
    let calls = d.host_calls();
    println!("latency: low {low}, high {high}; the host asked to restart: {calls:?}");
    assert!(high > low);
    // Told the host, from the main thread (CLAP: a restart while active).
    assert!(d.idle());
}

#[test]
fn detune_width_places_the_voices_apart() {
    let tone = |i| rich_tone(i, 220.0);
    let mut wide = make(
        "detune",
        &vec![
            ("cents", 25.0),
            ("mix", 1.0),
            ("width", 1.0),
            ("quality", 2.0),
        ],
    );
    let mut mono = make(
        "detune",
        &vec![
            ("cents", 25.0),
            ("mix", 1.0),
            ("width", 0.0),
            ("quality", 2.0),
        ],
    );
    let [wl, wr] = run(&mut wide, tone, 3.0);
    let [ml, mr] = run(&mut mono, tone, 3.0);
    let from = wide.latency() as usize * 2 + RATE as usize / 2;
    let difference = |a: &[f32], b: &[f32]| {
        let to = (from + RATE as usize).min(a.len());
        (from..to)
            .map(|i| (f64::from(a[i]) - f64::from(b[i])).abs())
            .sum::<f64>()
            / (to - from) as f64
    };
    let (w, m) = (difference(&wl, &wr), difference(&ml, &mr));
    println!("L-R difference: width 1 {w:.4}, width 0 {m:.6}");
    assert!(m < 1.0e-5 && w > 0.01);
}

#[test]
fn detune_harmoniser_and_whammy_are_made_by_id() {
    for (id, name) in [
        ("detune", "Detune"),
        ("harmoniser", "Harmoniser"),
        ("whammy", "Whammy"),
    ] {
        let d = open(&rust_bundle(), id);
        let def = zonus_devices::DEVICES.iter().find(|d| d.id == id).unwrap();
        println!("{id}: {} parameters, named {}", d.params().len(), def.name);
        assert_eq!(def.name, name);
        assert_eq!(def.category, "Pitch");
    }
}

// --- the harmoniser: the diatonic mapping is arithmetic -----------------------------------------

/// The interval each degree of the scale gets, from `from_midi` (the tonic) up.
fn across_the_scale(key: i32, scale: Scale, degrees: i32, from_midi: i32) -> Vec<i32> {
    let steps = match scale {
        Scale::Major => [0, 2, 4, 5, 7, 9, 11],
        Scale::Minor => [0, 2, 3, 5, 7, 8, 10],
    };
    steps
        .iter()
        .map(|s| diatonic_interval(from_midi + s, key, scale, degrees))
        .collect()
}

#[test]
fn harmoniser_diatonic_intervals_are_the_scales_arithmetic() {
    let thirds = across_the_scale(0, Scale::Major, 2, 60);
    let fifths = across_the_scale(0, Scale::Major, 4, 60);
    let sixths = across_the_scale(0, Scale::Major, 5, 60);
    let below = across_the_scale(0, Scale::Major, -2, 60);
    println!(
        "C major: thirds {thirds:?}, fifths {fifths:?}, sixths {sixths:?}, thirds below {below:?}"
    );
    assert_eq!(thirds, [4, 3, 3, 4, 4, 3, 3]);
    // The tritone on the seventh is what counting degrees means.
    assert_eq!(fifths, [7, 7, 7, 7, 7, 7, 6]);
    assert_eq!(sixths, [9, 9, 8, 9, 9, 8, 8]);
    assert_eq!(below, [-3, -3, -4, -3, -3, -4, -4]);
    assert_eq!(across_the_scale(0, Scale::Major, 7, 60), [12; 7]);
    assert_eq!(across_the_scale(0, Scale::Major, -7, 60), [-12; 7]);
    assert_eq!(across_the_scale(0, Scale::Major, 0, 60), [0; 7]);

    // A minor's thirds are C major's rotated to its sixth degree: a relative minor.
    let minor = across_the_scale(9, Scale::Minor, 2, 69);
    let rotated: Vec<i32> = (0..7).map(|i| thirds[(i + 5) % 7]).collect();
    println!("A minor thirds {minor:?}, C major's rotated {rotated:?}");
    assert_eq!(minor, [3, 3, 4, 3, 3, 4, 4]);
    assert_eq!(minor, rotated);

    let in_g = across_the_scale(7, Scale::Major, 2, 67);
    println!("thirds in G {in_g:?}");
    assert_eq!(thirds, in_g);

    // A passing note still gets a harmony.
    let f_sharp = diatonic_interval(66, 0, Scale::Major, 2);
    println!("F# in C major, a third up: {f_sharp}");
    assert!(f_sharp == 3 || f_sharp == 4);
}

#[test]
fn harmoniser_fixed_plays_the_semitones_it_is_given() {
    let mut d = make(
        "harmoniser",
        &vec![
            ("mode", 0.0),
            ("v1", 7.0),
            ("lvl1", 0.0),
            ("lvl2", -60.0),
            ("mix", 1.0),
            ("quality", 2.0),
            ("output", 0.0),
        ],
    );
    let [l, _] = run(&mut d, |i| rich_tone(i, 220.0), 5.0);
    let from = d.latency() as usize * 2 + RATE as usize / 2;
    let got = measure_fundamental(&l, from, from + 2 * RATE as usize);
    let want = 220.0 * 2f64.powf(7.0 / 12.0);
    println!(
        "fixed +7 on 220 Hz: wanted {want:.1} Hz, measured {got:.1} Hz ({:.1} ct)",
        cents(got, want)
    );
    assert!(cents(got, want).abs() < 15.0);
    // `currentInterval (0) == 7` reads the device's metering: in fixed it is the setting.
    assert_eq!(zonus_devices::harmoniser::voice_steps(&[0.0, 7.0], 0), 7);
}

#[test]
fn harmoniser_diatonic_derives_the_interval_from_the_note() {
    // A is the tonic of A minor and gets a minor third; C, its third degree, a major one.
    for (hz, want_interval, what) in [
        (110.0, 3, "A, the tonic"),
        (130.81, 4, "C, the third degree"),
    ] {
        let mut d = make(
            "harmoniser",
            &vec![
                ("mode", 1.0),
                ("v1", 2.0),
                ("key", 9.0),
                ("scale", 1.0),
                ("lvl1", 0.0),
                ("lvl2", -60.0),
                ("mix", 1.0),
                ("quality", 2.0),
                ("output", 0.0),
            ],
        );
        let [l, _] = run(&mut d, |i| rich_tone(i, hz), 5.0);
        let midi = zonus_devices::harmoniser::midi_of(hz as f32);
        let interval = diatonic_interval(midi, 9, Scale::Minor, 2);
        let from = d.latency() as usize * 2 + RATE as usize;
        let got = measure_fundamental(&l, from, from + 2 * RATE as usize);
        let want = hz * 2f64.powf(f64::from(want_interval) / 12.0);
        println!(
            "a third over {what} of A minor: {interval} semitones; the audio {got:.1} Hz against \
             {want:.1} ({:.1} ct)",
            cents(got, want)
        );
        assert_eq!(interval, want_interval);
        assert!(cents(got, want).abs() < 20.0);
    }
}

#[test]
fn harmoniser_whammy_report_their_latency_to_the_host() {
    for (id, patch) in [
        ("harmoniser", vec![("mix", 0.0), ("quality", 1.0)]),
        ("whammy", vec![("quality", 1.0)]),
    ] {
        let mut d = make(id, &patch);
        block(&mut d, vec![0.0; BLOCK], vec![0.0; BLOCK]);
        println!("{id}: the host is told {} samples", d.latency());
        assert!(d.latency() > 0);
    }
}

fn tone(i: usize) -> f32 {
    rich_tone(i, 220.0)
}

#[test]
fn harmoniser_a_third_voice_sounds_only_once_voices_reaches_it() {
    let only3 = |count: f64| {
        vec![
            ("mix", 1.0),
            ("lvl1", -60.0),
            ("lvl2", -60.0),
            ("lvl3", 0.0),
            ("voices", count),
        ]
    };
    let r2 = rms_from(
        &run(&mut make("harmoniser", &only3(2.0)), tone, 1.0)[0],
        RATE as usize / 2,
    );
    let r3 = rms_from(
        &run(&mut make("harmoniser", &only3(3.0)), tone, 1.0)[0],
        RATE as usize / 2,
    );
    println!("voice 3 alone: rms {r2:e} with two voices, {r3:.4} with three");
    assert!(r2 < 1.0e-6 && r3 > 0.01);
}

#[test]
fn harmoniser_a_voices_pan_is_a_balance() {
    let stereo_rms = |patch: &Patch| {
        let o = run(&mut make("harmoniser", patch), tone, 1.0);
        let half = RATE as usize / 2;
        [rms_from(&o[0], half), rms_from(&o[1], half)]
    };
    let [ll, lr] = stereo_rms(&vec![("mix", 1.0), ("voices", 1.0), ("pan1", -1.0)]);
    let [cl, cr] = stereo_rms(&vec![("mix", 1.0), ("voices", 1.0)]);
    println!("hard left {ll:.4} / {lr:e}; centre {cl:.4} / {cr:.4}");
    assert!(lr < 1.0e-9 && (ll - cl).abs() < 1.0e-9 && (cl - cr).abs() < 1.0e-9 && cl > 0.01);
}

#[test]
fn harmoniser_a_voice_added_back_starts_clean() {
    let mut d = make(
        "harmoniser",
        &vec![
            ("mix", 1.0),
            ("voices", 3.0),
            ("lvl1", -60.0),
            ("lvl2", -60.0),
            ("lvl3", 0.0),
        ],
    );
    run(&mut d, tone, 0.5);
    apply(&mut d, &vec![("voices", 1.0)]);
    run(&mut d, |_| 0.0, 0.05);
    apply(&mut d, &vec![("voices", 3.0)]);
    let back = run(&mut d, |_| 0.0, 0.5);
    let p = peak(&back[0]).max(peak(&back[1]));
    println!("a voice added back over silence: peak {p:e}");
    assert!(p < 1.0e-6);
}

#[test]
fn harmoniser_between_notes_diatonic_keeps_the_last_note_heard() {
    // The C++ reads `currentInterval` and `detectedClarity` off the device in the silence after a
    // note; a test instance has no metering. What it rests on is checked here: the tracker is unsure
    // in that silence, and every voice's interval is the arithmetic on the note held — not a stored
    // interval, so a QUALITY switch or a voice added between notes cannot drop it to unison.
    let mut t = PitchTracker::default();
    t.prepare(RATE);
    let note: Vec<f32> = (0..2 * RATE as usize)
        .map(|i| rich_tone(i, 130.81))
        .collect();
    for c in note.chunks(BLOCK) {
        t.process(c);
    }
    let heard = t.frequency();
    let held = zonus_devices::harmoniser::midi_of(heard);
    for _ in 0..(RATE as usize / 2) / BLOCK {
        t.process(&[0.0; BLOCK]);
    }
    let clarity = t.clarity();
    let third = diatonic_interval(held, 9, Scale::Minor, 2);
    let fifth = diatonic_interval(held, 9, Scale::Minor, 4);
    println!(
        "C3 heard as {heard:.1} Hz (midi {held}); clarity {clarity:.2} after silence; \
         a third {third}, a fifth {fifth}"
    );
    assert_eq!(held, 48);
    assert!(clarity <= zonus_devices::harmoniser::SURE_CLARITY);
    // C to E and to G: what voices 1 and 3 keep playing however QUALITY or VOICES move.
    assert_eq!((third, fifth), (4, 7));
}

// --- the whammy ----------------------------------------------------------------------------------

#[test]
fn whammy_heel_is_home_and_the_toe_the_interval() {
    for m in [Mode::Up1Oct, Mode::Up2Oct, Mode::Down1Oct, Mode::Down2Oct] {
        println!(
            "{m:?}: heel {}, toe {}",
            semitones_for(m, 0.0),
            semitones_for(m, 1.0)
        );
        assert_eq!(semitones_for(m, 0.0), 0.0);
    }
    assert_eq!(semitones_for(Mode::Up1Oct, 1.0), 12.0);
    assert_eq!(semitones_for(Mode::Up2Oct, 1.0), 24.0);
    assert_eq!(semitones_for(Mode::Down1Oct, 1.0), -12.0);
    assert_eq!(semitones_for(Mode::Down2Oct, 1.0), -24.0);
    // The whammy mode: in tune in the middle.
    let w = [0.0, 0.5, 1.0].map(|p| semitones_for(Mode::Whammy, p));
    println!("whammy mode: {w:?}");
    assert_eq!(w, [-12.0, 0.0, 12.0]);
}

#[test]
fn whammy_sweep_is_continuous_monotonic_and_clamped() {
    let mut previous = semitones_for(Mode::Up2Oct, 0.0);
    let (mut monotonic, mut moved) = (true, true);
    for i in 1..=100 {
        let st = semitones_for(Mode::Up2Oct, i as f32 / 100.0);
        monotonic &= st > previous;
        moved &= (st - previous).abs() > 1.0e-4;
        previous = st;
    }
    let (below, past) = (
        semitones_for(Mode::Up1Oct, -5.0),
        semitones_for(Mode::Up1Oct, 99.0),
    );
    println!(
        "monotonic {monotonic}, no plateau {moved}; below the heel {below}, past the toe {past}"
    );
    assert!(monotonic && moved && below == 0.0 && past == 12.0);
}

#[test]
fn whammy_the_pedal_map_is_what_reaches_the_audio() {
    for (pedal, ratio, what) in [
        (0.0f64, 1.0f64, "heel: unshifted"),
        (1.0, 2.0, "toe: an octave up"),
        (0.5, 2f64.powf(6.0 / 12.0), "halfway: a tritone"),
    ] {
        let patch = vec![
            ("pedal", pedal),
            ("mode", 0.0),
            ("mix", 1.0),
            ("quality", 2.0),
            ("output", 0.0),
        ];
        let mut d = make("whammy", &patch);
        let [l, _] = run(&mut d, |i| rich_tone(i, 220.0), 5.0);
        let from = d.latency() as usize * 2 + RATE as usize;
        let got = measure_fundamental(&l, from, from + 2 * RATE as usize);
        let want = 220.0 * ratio;
        let st = zonus_devices::whammy::pedal_semitones(&[pedal, 0.0]);
        println!(
            "{what}: wanted {want:.1} Hz, measured {got:.1} Hz ({:.1} ct); the map says {st} st",
            cents(got, want)
        );
        assert!(cents(got, want).abs() < 25.0);
        assert!((st - semitones_for(Mode::Up1Oct, pedal as f32)).abs() < 1.0e-4);
    }
}
