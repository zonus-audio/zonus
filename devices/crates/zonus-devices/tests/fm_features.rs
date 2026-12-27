//! What FM Six does beyond the C++ device, played through the Rust bundle: each feature against an
//! analytic expectation (a ratio, a decay, a difference) rather than against C++, which has none of
//! it. A patch that uses none of it is held to C++ by `null.rs`.

use std::collections::HashMap;

use zonus_device_testkit::{Instance, MidiMsg, NoteEvent, ParamEvent};

use crate::null::{BLOCK, RATE, apply, open, rust_bundle};

/// A key down at `at` and up at `off` (frames), velocity 0..=127.
#[derive(Clone, Copy)]
pub struct Key {
    pub at: usize,
    pub off: usize,
    pub key: i16,
    pub velocity: u8,
}

pub fn key(at: usize, off: usize, key: i16, velocity: u8) -> Key {
    Key {
        at,
        off,
        key,
        velocity,
    }
}

/// Plays `keys` and `midi` (frame, message) for `total` frames on a fresh FM Six after `patch`;
/// returns the left and right channels whole.
pub fn render(
    patch: &[(&str, f64)],
    keys: &[Key],
    midi: &[(usize, [u8; 3])],
    total: usize,
) -> (Vec<f32>, Vec<f32>) {
    let lib = rust_bundle();
    let mut fm = open(&lib, "fmsix");
    let patch: Vec<(&'static str, f64)> = patch
        .iter()
        .map(|(k, v)| (&*Box::leak(k.to_string().into_boxed_str()), *v))
        .collect();
    apply(&mut fm, &patch);
    run(&mut fm, keys, midi, &[], total)
}

pub fn run(
    fm: &mut Instance,
    keys: &[Key],
    midi: &[(usize, [u8; 3])],
    automation: &[(usize, u32, f64)],
    total: usize,
) -> (Vec<f32>, Vec<f32>) {
    let silence = vec![vec![0.0f32; BLOCK]; 2];
    let blocks = total.div_ceil(BLOCK);
    let (mut left, mut right) = (Vec::with_capacity(total), Vec::with_capacity(total));
    for b in 0..blocks {
        let (lo, hi) = (b * BLOCK, (b + 1) * BLOCK);
        let mut notes = Vec::new();
        for k in keys {
            if (lo..hi).contains(&k.at) {
                notes.push(NoteEvent {
                    time: (k.at - lo) as u32,
                    on: true,
                    key: k.key,
                    velocity: f64::from(k.velocity) / 127.0,
                });
            }
            if (lo..hi).contains(&k.off) {
                notes.push(NoteEvent {
                    time: (k.off - lo) as u32,
                    on: false,
                    key: k.key,
                    velocity: 0.5,
                });
            }
        }
        let msgs: Vec<MidiMsg> = midi
            .iter()
            .filter(|(at, _)| (lo..hi).contains(at))
            .map(|(at, d)| MidiMsg {
                time: (*at - lo) as u32,
                data: *d,
            })
            .collect();
        let params: Vec<ParamEvent> = automation
            .iter()
            .filter(|(at, _, _)| (lo..hi).contains(at))
            .map(|(at, id, v)| ParamEvent {
                time: (*at - lo) as u32,
                id: *id,
                value: *v,
            })
            .collect();
        let out = fm.process_events(&silence, &params, &notes, &msgs);
        left.extend_from_slice(&out[0]);
        right.extend_from_slice(&out[1]);
    }
    (left, right)
}

/// The frequency of a clean tone in `x[from..to]`, from its rising zero crossings (interpolated).
pub fn frequency(x: &[f32], from: usize, to: usize) -> f64 {
    let mut crossings = Vec::new();
    for i in from + 1..to {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            crossings.push(i as f64 - 1.0 + f64::from(-x[i - 1]) / f64::from(x[i] - x[i - 1]));
        }
    }
    assert!(
        crossings.len() > 4,
        "a tone to measure ({} crossings)",
        crossings.len()
    );
    (crossings.len() - 1) as f64 / (crossings[crossings.len() - 1] - crossings[0]) * RATE
}

pub fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

/// The energy of `x` at `hz` (Goertzel), as an RMS-like figure.
pub fn tone_at(x: &[f32], hz: f64) -> f64 {
    let w = std::f64::consts::TAU * hz / RATE;
    let (mut c, mut s) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        c += f64::from(*v) * (w * i as f64).cos();
        s += f64::from(*v) * (w * i as f64).sin();
    }
    (c * c + s * s).sqrt() / x.len() as f64 * 2.0
}

pub fn hz(note: i32) -> f64 {
    440.0 * 2.0f64.powf(f64::from(note - 69) / 12.0)
}

const A440: i16 = 69;
const SECOND: usize = 48_000;

fn held_a() -> Vec<Key> {
    vec![key(0, SECOND * 2, A440, 100)]
}

#[test]
fn pitch_bend_moves_the_note_by_the_bend_range() {
    // A pure sine (the default patch is one operator). Full bend up of the default two semitones.
    let max = [0xE0, 127, 127]; // 16383: all the way up
    let (plain, _) = render(&[], &held_a(), &[], SECOND);
    let (bent, _) = render(&[], &held_a(), &[(100, max)], SECOND);
    let (f0, f1) = (
        frequency(&plain, 4_000, 40_000),
        frequency(&bent, 4_000, 40_000),
    );
    let ratio = f1 / f0;
    let want = 2.0f64.powf(2.0 * (16383.0 - 8192.0) / 8192.0 / 12.0);
    println!("A440 measures {f0:.2} Hz, bent up {f1:.2} Hz, ratio {ratio:.5} (want {want:.5})");
    assert!((f0 - 440.0).abs() < 0.5);
    assert!((ratio - want).abs() < 0.001);

    // A bend range of twelve is an octave.
    let (octave, _) = render(&[("bendrange", 12.0)], &held_a(), &[(100, max)], SECOND);
    let r = frequency(&octave, 4_000, 40_000) / f0;
    println!("bend range 12: ratio {r:.4}");
    assert!((r - 2.0).abs() < 0.01);

    // Bend down, and back to the centre (8192 = lsb 0, msb 64).
    let (down, _) = render(
        &[("bendrange", 12.0)],
        &held_a(),
        &[(100, [0xE0, 0, 0])],
        SECOND,
    );
    assert!(
        (frequency(&down, 4_000, 40_000) / f0 - 0.5).abs() < 0.01,
        "full bend down is an octave below"
    );
    let (centre, _) = render(
        &[("bendrange", 12.0)],
        &held_a(),
        &[(100, max), (20_000, [0xE0, 0, 64])],
        SECOND,
    );
    assert!(
        (frequency(&centre, 30_000, 44_000) / f0 - 1.0).abs() < 0.002,
        "back at the centre it is in tune"
    );
}

#[test]
fn controllers_that_drive_nothing_change_nothing() {
    let (plain, _) = render(&[("algo", 5.0), ("op2level", 80.0)], &held_a(), &[], SECOND);
    // The wheel, aftertouch and expression at full, with brightness depth 0 and bend never sent.
    let moved = [
        (10, [0xB0, 1, 127]),
        (10, [0xD0, 127, 0]),
        (10, [0xB0, 11, 127]),
    ];
    let (same, _) = render(
        &[("algo", 5.0), ("op2level", 80.0)],
        &held_a(),
        &moved,
        SECOND,
    );
    assert_eq!(plain, same, "bit for bit");
}

#[test]
fn the_mod_wheel_and_aftertouch_open_the_modulators() {
    let patch = [
        ("algo", 5.0),
        ("op2level", 60.0),
        ("op4level", 60.0),
        ("op6level", 60.0),
    ];
    let (dull, _) = render(&patch, &held_a(), &[], SECOND);
    let wheel_patch = [patch.as_slice(), &[("mwbright", 99.0)]].concat();
    let (shut, _) = render(&wheel_patch, &held_a(), &[], SECOND);
    let (open, _) = render(&wheel_patch, &held_a(), &[(10, [0xB0, 1, 127])], SECOND);
    assert_eq!(dull, shut, "depth set, wheel at rest: nothing");
    let (a, b) = (rms(&dull[10_000..40_000]), rms(&open[10_000..40_000]));
    println!("wheel at rest rms {a:.4}, wheel up {b:.4}");
    assert!(
        open != dull && (b - a).abs() > 0.01,
        "the wheel changes the sound"
    );

    let after = [patch.as_slice(), &[("atbright", 99.0)]].concat();
    let (touched, _) = render(&after, &held_a(), &[(10, [0xD0, 127, 0])], SECOND);
    assert!(
        touched != dull,
        "channel pressure changes it with its own depth"
    );
    let (poly, _) = render(&after, &held_a(), &[(10, [0xA0, A440 as u8, 127])], SECOND);
    assert!(poly != dull, "so does the pressure of that one key");
}

#[test]
fn expression_scales_the_level() {
    let (full, _) = render(&[], &held_a(), &[], SECOND);
    let (half, _) = render(&[], &held_a(), &[(10, [0xB0, 11, 64])], SECOND);
    let r = rms(&half[10_000..40_000]) / rms(&full[10_000..40_000]);
    println!("expression 64 gives {r:.4} of the level");
    assert!((r - 64.0 / 127.0).abs() < 0.002);
}

#[test]
fn the_sustain_pedal_holds_what_was_let_go() {
    let note = [key(0, 10_000, A440, 100)];
    let (free, _) = render(&[], &note, &[], SECOND);
    let (held, _) = render(
        &[],
        &note,
        &[(5_000, [0xB0, 64, 127]), (30_000, [0xB0, 64, 0])],
        SECOND,
    );
    let (a, b) = (rms(&free[15_000..28_000]), rms(&held[15_000..28_000]));
    println!("after the key is up: {a:.5} without the pedal, {b:.5} with it");
    assert!(a < 0.001 && b > 0.1, "the pedal keeps it sounding");
    assert!(
        rms(&held[40_000..47_000]) < 0.001,
        "and when the pedal comes up it ends"
    );
}

#[test]
fn a_softer_velocity_curve_speaks_sooner() {
    // OP1's velocity sensitivity makes the level depend on how hard the key was hit.
    let at = |curve: f64| {
        let (x, _) = render(
            &[("op1vs", 7.0), ("velcurve", curve)],
            &[key(0, SECOND, A440, 64)],
            &[],
            SECOND,
        );
        rms(&x[10_000..40_000])
    };
    let (linear, soft, hard) = (at(0.0), at(1.0), at(2.0));
    println!("velocity 64: linear {linear:.4}, soft {soft:.4}, hard {hard:.4}");
    assert!(soft > linear && linear > hard);
}

#[test]
fn the_voice_limit_decides_which_note_is_taken() {
    // Nine held notes, the first the lowest: with eight voices it is stolen, with sixteen it stays.
    let keys: Vec<Key> = (0..9)
        .map(|i| key(2_000 * i, SECOND * 2, 48 + i as i16 * 2, 100))
        .collect();
    let lowest = hz(48);
    let heard = |voices: f64| {
        let (x, _) = render(&[("voices", voices)], &keys, &[], SECOND);
        tone_at(&x[30_000..46_000], lowest)
    };
    let (eight, sixteen) = (heard(0.0), heard(1.0));
    println!("the lowest note at {lowest:.1} Hz: {eight:.5} with 8 voices, {sixteen:.5} with 16");
    // What is left at that pitch with eight voices is its neighbours' leakage, not the note.
    assert!(eight < sixteen * 0.1 && sixteen > 0.1);
}

#[test]
fn unison_stacks_voices_spread_across_the_stereo_field() {
    let plain = render(&[], &held_a(), &[], SECOND);
    assert_eq!(
        plain.0, plain.1,
        "one voice is the same on both sides, as the C++ device"
    );

    let stack = [("unison", 3.0), ("unidetune", 25.0), ("unispread", 1.0)];
    let (l, r) = render(&stack, &held_a(), &[], SECOND);
    assert!(l != r, "a spread stack differs left to right");
    // Three voices at -25, 0 and +25 cents: energy at the centre and at both detunes.
    let (centre, down, up) = (
        tone_at(&l, 440.0) + tone_at(&r, 440.0),
        tone_at(&l, 440.0 * 2.0f64.powf(-25.0 / 1200.0)),
        tone_at(&r, 440.0 * 2.0f64.powf(25.0 / 1200.0)),
    );
    println!("centre {centre:.4}, detuned down (left) {down:.4}, up (right) {up:.4}");
    assert!(
        down > 0.02 && up > 0.02,
        "the outer voices sit on their sides"
    );

    // Letting go releases the whole stack.
    let (gone, _) = render(&stack, &[key(0, 20_000, A440, 100)], &[], SECOND);
    assert!(
        rms(&gone[30_000..46_000]) < 0.001,
        "no voice of the stack is left holding"
    );
}

#[test]
fn the_extra_parameters_are_off_or_neutral_by_default() {
    let lib = rust_bundle();
    let fm = open(&lib, "fmsix");
    let by_key: HashMap<String, f64> = fm
        .params()
        .into_iter()
        .map(|p| (p.key.unwrap(), p.default))
        .collect();
    for (key, want) in [
        ("bendrange", 2.0),
        ("velcurve", 0.0),
        ("voices", 1.0),
        ("unison", 1.0),
        ("mwbright", 0.0),
        ("atbright", 0.0),
        ("egattack", 1.0),
        ("egrelease", 1.0),
    ] {
        assert_eq!(by_key[key], want, "{key}");
    }
}

// --- phase 2: modulation, filter, effects ---------------------------------------------------------

/// The frequency over consecutive windows of `window` frames, from `from`.
fn frequencies(x: &[f32], from: usize, window: usize, count: usize) -> Vec<f64> {
    (0..count)
        .map(|i| frequency(x, from + i * window, from + (i + 1) * window))
        .collect()
}

fn spread(v: &[f64]) -> (f64, f64) {
    (
        v.iter().cloned().fold(f64::INFINITY, f64::min),
        v.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
    )
}

#[test]
fn an_lfo_makes_vibrato_of_the_depth_it_is_given() {
    // A 4 Hz sine LFO with one semitone of depth: the pitch swings a semitone either side of 440.
    let (x, _) = render(
        &[("lfo1rate", 4.0), ("lfo1pitch", 1.0)],
        &held_a(),
        &[],
        SECOND * 2,
    );
    let f = frequencies(&x, 2_000, 1_200, 70);
    let (lo, hi) = spread(&f);
    println!(
        "pitch between {lo:.1} and {hi:.1} Hz (want {:.1} and {:.1})",
        440.0 * 2.0f64.powf(-1.0 / 12.0),
        440.0 * 2.0f64.powf(1.0 / 12.0)
    );
    assert!(
        (hi / 440.0 - 2.0f64.powf(1.0 / 12.0)).abs() < 0.012
            && (lo / 440.0 - 2.0f64.powf(-1.0 / 12.0)).abs() < 0.012
    );
    // With no depth the pitch does not move.
    let (still, _) = render(&[("lfo1rate", 4.0)], &held_a(), &[], SECOND * 2);
    let (lo, hi) = spread(&frequencies(&still, 2_000, 1_200, 70));
    assert!(hi - lo < 0.5, "{lo} {hi}");
}

#[test]
fn the_lfo_fades_in_and_can_restart_at_each_note() {
    let patch = [("lfo1rate", 4.0), ("lfo1pitch", 2.0), ("lfo1fade", 1.0)];
    let (x, _) = render(&patch, &held_a(), &[], SECOND * 2);
    let early = spread(&frequencies(&x, 1_000, 1_200, 5));
    let late = spread(&frequencies(&x, 60_000, 1_200, 30));
    println!(
        "early swing {:.2} Hz, late swing {:.2} Hz",
        early.1 - early.0,
        late.1 - late.0
    );
    assert!(
        (late.1 - late.0) > 6.0 * (early.1 - early.0).max(0.2),
        "the depth grows over the fade"
    );

    // Free: the second note meets the LFO wherever it is; Key: it starts the cycle again, as the first.
    let notes = [key(0, 20_000, A440, 100), key(23_000, 50_000, A440, 100)];
    let start = |retrigger: f64| {
        let (x, _) = render(
            &[
                ("lfo1rate", 2.0),
                ("lfo1pitch", 3.0),
                ("lfo1wave", 2.0),
                ("lfo1key", retrigger),
            ],
            &notes,
            &[],
            60_000,
        );
        (frequency(&x, 600, 3_000), frequency(&x, 23_600, 26_000))
    };
    let (free_a, free_b) = start(0.0);
    let (key_a, key_b) = start(1.0);
    println!(
        "first note {free_a:.1} / {key_a:.1}, second {free_b:.1} Hz free / {key_b:.1} Hz restarted"
    );
    assert!(
        (key_a - key_b).abs() < 3.0,
        "restarted: both notes open the same way"
    );
    assert!(
        (free_a - free_b).abs() > 8.0,
        "free: the second one meets the LFO elsewhere"
    );
}

#[test]
fn the_wheel_brings_in_vibrato() {
    let patch = [("lfo1rate", 5.0), ("mwvibrato", 2.0)];
    let (still, _) = render(&patch, &held_a(), &[], SECOND);
    let (moved, _) = render(&patch, &held_a(), &[(10, [0xB0, 1, 127])], SECOND);
    let (a, b) = (
        spread(&frequencies(&still, 2_000, 1_000, 40)),
        spread(&frequencies(&moved, 2_000, 1_000, 40)),
    );
    println!(
        "wheel down: {:.2} Hz swing, wheel up: {:.2} Hz",
        a.1 - a.0,
        b.1 - b.0
    );
    assert!(a.1 - a.0 < 0.5 && b.1 - b.0 > 20.0);
}

#[test]
fn an_lfo_makes_tremolo_and_breathes_one_operator() {
    let envelope = |x: &[f32]| -> (f64, f64) {
        let r: Vec<f64> = (0..40)
            .map(|i| rms(&x[2_000 + i * 1_000..2_000 + (i + 1) * 1_000]))
            .collect();
        (
            r.iter().cloned().fold(f64::INFINITY, f64::min),
            r.iter().cloned().fold(0.0, f64::max),
        )
    };
    let (x, _) = render(
        &[("lfo1rate", 4.0), ("lfo1amp", 1.0)],
        &held_a(),
        &[],
        SECOND,
    );
    let (lo, hi) = envelope(&x);
    println!("tremolo: level between {lo:.3} and {hi:.3}");
    assert!(lo < 0.15 * hi, "full depth goes to silence");
    // OP1's own LFO amplitude: up to twelve decibels down.
    let (y, _) = render(
        &[("lfo1rate", 4.0), ("op1ams", 99.0)],
        &held_a(),
        &[],
        SECOND,
    );
    let (lo, hi) = envelope(&y);
    let db = 20.0 * (lo / hi).log10();
    println!("operator amplitude modulation: {db:.1} dB deep (want about -12)");
    assert!((-14.0..-10.0).contains(&db));
}

#[test]
fn operators_can_be_fixed_in_frequency_have_other_waves_and_the_instrument_transposes() {
    // A fixed 1 kHz is 1 kHz whichever key plays it.
    let fixed = [("op1fixed", 1.0), ("op1fixhz", 1000.0)];
    for note in [48, 60, 84] {
        let (x, _) = render(&fixed, &[key(0, SECOND, note, 100)], &[], SECOND);
        let f = frequency(&x, 4_000, 40_000);
        assert!((f - 1000.0).abs() < 1.5, "note {note} gives {f}");
    }
    // Half and absolute waves: no negative half, and the absolute one at twice the pitch.
    let (half, _) = render(&[("op1wave", 1.0)], &held_a(), &[], SECOND);
    assert!(
        half[10_000..30_000].iter().all(|s| *s >= -1e-6),
        "the half wave has no negative half"
    );
    let (abs, _) = render(&[("op1wave", 2.0)], &held_a(), &[], SECOND);
    assert!(abs[10_000..30_000].iter().all(|s| *s >= -1e-6));
    let (double, _) = render(&[("op1wave", 3.0)], &held_a(), &[], SECOND);
    assert!(
        (frequency(&double, 4_000, 40_000) / 440.0 - 2.0).abs() < 0.01,
        "the double wave is an octave up"
    );
    // Transpose.
    let (up, _) = render(&[("transpose", 12.0)], &held_a(), &[], SECOND);
    assert!((frequency(&up, 4_000, 40_000) / 440.0 - 2.0).abs() < 0.005);
}

#[test]
fn the_filter_cuts_follows_the_key_and_opens_with_its_envelope() {
    let level = |patch: &[(&str, f64)], note: i16| {
        let (x, _) = render(patch, &[key(0, SECOND, note, 100)], &[], SECOND);
        rms(&x[10_000..40_000])
    };
    let open = level(&[], 69);
    let closed = level(&[("fltmode", 1.0), ("fltcut", 100.0), ("fltres", 0.0)], 69);
    let wide = level(&[("fltmode", 1.0), ("fltcut", 8000.0), ("fltres", 0.0)], 69);
    println!(
        "a 440 Hz sine: {open:.4} open, {closed:.4} through a 100 Hz lowpass, {wide:.4} through an 8 kHz one"
    );
    assert!(closed < 0.1 * open && wide > 0.97 * open);

    // Key tracking: with it, the cutoff moves with the key, so two keys an octave apart are cut alike.
    let track = |t: f64| {
        let p = [
            ("fltmode", 1.0),
            ("fltcut", 500.0),
            ("fltres", 0.0),
            ("fltkey", t),
        ];
        (
            level(&p, 81) / level(&[], 81),
            level(&p, 57) / level(&[], 57),
        )
    };
    let (high_off, low_off) = track(0.0);
    let (high_on, low_on) = track(1.0);
    println!(
        "high key / low key through the filter: {:.3}/{:.3} untracked, {:.3}/{:.3} tracked",
        high_off, low_off, high_on, low_on
    );
    assert!(high_off < 0.5 * low_off && (high_on / low_on - 1.0).abs() < 0.25);

    // The envelope: a high start that closes, so the note is brighter at first and duller later.
    let (x, _) = render(
        &[
            ("fltmode", 1.0),
            ("fltcut", 100.0),
            ("fltenv", 6.0),
            ("fltatk", 0.001),
            ("fltdec", 0.08),
            ("fltsus", 0.0),
        ],
        &held_a(),
        &[],
        SECOND,
    );
    let (early, late) = (rms(&x[500..4_000]), rms(&x[30_000..45_000]));
    println!("filter envelope: {early:.4} at first, {late:.4} later");
    assert!(early > 5.0 * late);
}

#[test]
fn the_effects_dress_the_sound_and_are_silent_until_their_mix_is_up() {
    let click = [
        ("op1r1", 99.0),
        ("op1l1", 99.0),
        ("op1r2", 99.0),
        ("op1l2", 0.0),
        ("op1l3", 0.0),
    ];
    let note = [key(0, 3_000, A440, 100)];
    let play = |fx: &[(&str, f64)]| render(&[click.as_slice(), fx].concat(), &note, &[], SECOND).0;
    let dry = play(&[]);
    // Delay: an echo a tenth of a second on.
    let echo = play(&[("delaymix", 0.5), ("delaytime", 100.0), ("delayfb", 0.0)]);
    let (at_echo, between) = (
        rms(&echo[4_800 + 100..4_800 + 4_000]),
        rms(&echo[20_000..24_000]),
    );
    println!("echo window {at_echo:.4}, quiet between {between:.5}");
    assert!(at_echo > 20.0 * between.max(1e-6) && rms(&dry[4_900..8_800]) < 0.001);
    // Reverb: a tail where there was silence.
    let room = play(&[("reverbmix", 0.4), ("reverbdecay", 3.0)]);
    assert!(
        rms(&room[20_000..40_000]) > 0.002 && rms(&dry[20_000..40_000]) < 1e-6,
        "a tail rings out"
    );
    // Chorus: the sound changes and keeps its level.
    let chorus = play(&[("chorusmix", 0.5)]);
    assert!(chorus != dry && rms(&chorus[100..3_000]) > 0.3 * rms(&dry[100..3_000]));
    assert_eq!(
        play(&[("delaymix", 0.0), ("reverbmix", 0.0), ("chorusmix", 0.0)]),
        dry,
        "all mixes at 0: the dry sound exactly"
    );
}

#[test]
fn a_muted_operator_is_silent_and_the_rest_play_on() {
    // Algorithm 32 has six carriers; OP1 and OP2 sound, one a fifth above the other.
    let patch = [("algo", 32.0), ("op2level", 99.0), ("op2coarse", 3.0)];
    let (both, _) = render(&patch, &held_a(), &[], SECOND);
    let muted = [patch.as_slice(), &[("op2mute", 1.0)]].concat();
    let (one, _) = render(&muted, &held_a(), &[], SECOND);
    let (f, f3) = (440.0, 1320.0);
    let (a, b) = (
        tone_at(&both[10_000..30_000], f3),
        tone_at(&one[10_000..30_000], f3),
    );
    println!(
        "the OP2 partial: {a:.4} playing, {b:.5} muted; OP1's stays {:.4}",
        tone_at(&one[10_000..30_000], f)
    );
    assert!(a > 0.05 && b < 0.002 && tone_at(&one[10_000..30_000], f) > 0.05);
}

/// A fresh FM Six after `patch`, the host's tempo `bpm` (0 for a host with none), played for `total`.
fn render_at_tempo(
    patch: &[(&'static str, f64)],
    bpm: f64,
    keys: &[Key],
    total: usize,
) -> Vec<f32> {
    let lib = rust_bundle();
    let mut fm = open(&lib, "fmsix");
    apply(&mut fm, &patch.to_vec());
    fm.set_tempo(bpm);
    run(&mut fm, keys, &[], &[], total).0
}

#[test]
fn lfos_and_the_delay_follow_the_hosts_tempo_when_given_a_note_value() {
    // Full-depth tremolo: the level touches silence once per LFO period. 1/4 at 120 BPM is 2 Hz,
    // so 24 000 frames; at 90 BPM it is 32 000.
    let minima = |x: &[f32]| -> Vec<usize> {
        let r: Vec<f64> = (0..x.len() / 500)
            .map(|i| rms(&x[i * 500..(i + 1) * 500]))
            .collect();
        let top = r.iter().cloned().fold(0.0, f64::max);
        let mut out = Vec::new();
        let mut i = 4;
        while i < r.len() {
            if r[i] < 0.05 * top {
                let mut j = i;
                while j + 1 < r.len() && r[j + 1] < 0.05 * top {
                    j += 1;
                }
                out.push((i + j) / 2 * 500);
                i = j + 1;
            } else {
                i += 1;
            }
        }
        out
    };
    let held = [key(0, 4 * SECOND, A440, 100)];
    let sync = [("lfo1amp", 1.0), ("lfo1sync", 4.0), ("lfo1rate", 9.0)];
    for (bpm, period) in [(120.0, 24_000.0), (90.0, 32_000.0)] {
        let x = render_at_tempo(&sync, bpm, &held, 4 * SECOND);
        let m = minima(&x);
        println!("{bpm} BPM: minima at {m:?}");
        assert!(m.len() >= 3, "it breathes");
        for w in m.windows(2) {
            let got = (w[1] - w[0]) as f64;
            assert!(
                (got - period).abs() < 1_500.0,
                "{bpm} BPM: a period of {got} frames, not {period}"
            );
        }
    }
    // With no tempo from the host it is 120.
    let x = render_at_tempo(&sync, 0.0, &held, 4 * SECOND);
    let m = minima(&x);
    assert!((m[1] - m[0]) as f64 > 22_000.0 && ((m[1] - m[0]) as f64) < 26_000.0);
    // Free means the knob rules, whatever the tempo.
    let free = [("lfo1amp", 1.0), ("lfo1rate", 4.0)];
    let m = minima(&render_at_tempo(&free, 90.0, &held, 4 * SECOND));
    assert!(((m[1] - m[0]) as f64 - 12_000.0).abs() < 1_500.0);

    // The delay: 1/8 at 120 BPM is 250 ms, 12 000 frames after a short note.
    let blip = [key(0, 600, A440, 100)];
    let patch = [
        ("delaymix", 0.5),
        ("delayfb", 0.0),
        ("delaysync", 5.0),
        ("delaytime", 700.0),
    ];
    let echo_at = |bpm: f64| -> usize {
        let x = render_at_tempo(&patch, bpm, &blip, SECOND);
        (3_000..SECOND - 500)
            .step_by(100)
            .max_by(|a, b| rms(&x[*a..a + 500]).total_cmp(&rms(&x[*b..b + 500])))
            .unwrap()
    };
    let (e120, e60) = (echo_at(120.0), echo_at(60.0));
    println!("echo near frame {e120} at 120 BPM, {e60} at 60");
    assert!((e120 as f64 - 12_000.0).abs() < 1_500.0);
    assert!((e60 as f64 - 24_000.0).abs() < 1_500.0);
}

// --- every operator's attack and release at once ---------------------------------------------------

/// The first frame from which a 5 ms window's RMS reaches half the loudest one, and the first after
/// `after` at which it falls below `fraction` of that loudest.
fn rise_and_fall(x: &[f32], fraction: f64, after: usize) -> (usize, usize) {
    const W: usize = 240;
    let windows: Vec<f64> = x.chunks(W).map(rms).collect();
    let peak = windows.iter().copied().fold(0.0, f64::max);
    let rise = windows.iter().position(|w| *w >= peak * 0.5).unwrap() * W;
    let fall = windows
        .iter()
        .enumerate()
        .skip(after / W)
        .find(|(_, w)| **w < peak * fraction)
        .map_or(x.len(), |(i, _)| i * W);
    (rise, fall)
}

#[test]
fn attack_and_release_for_all_operators_stretch_every_envelope_by_their_factor() {
    // Two sounding operators (algorithm 32: all carriers) with slow attacks and releases of their
    // own, different from each other.
    let base = [
        ("algo", 32.0),
        ("op1r1", 45.0),
        ("op1r4", 50.0),
        ("op2level", 99.0),
        ("op2r1", 50.0),
        ("op2r4", 55.0),
    ];
    let note = [key(0, SECOND, A440, 100)];
    let total = SECOND * 4;
    let measure = |extra: &[(&str, f64)]| {
        let patch: Vec<(&str, f64)> = base.iter().chain(extra).copied().collect();
        let (l, _) = render(&patch, &note, &[], total);
        // The release is a straight line in dB: measured to -40 dB, where it has taken time.
        rise_and_fall(&l, 0.01, SECOND)
    };
    let (rise, fall) = measure(&[]);
    let (rise2, _) = measure(&[("egattack", 2.0)]);
    let (_, fall_half) = measure(&[("egrelease", 0.5)]);
    let release = |f: usize| (f - SECOND) as f64;
    println!(
        "to half level: {rise} frames, {rise2} at attack x2; release to -40 dB: {} frames, {} at x0.5",
        release(fall),
        release(fall_half)
    );
    let a = rise2 as f64 / rise as f64;
    let r = release(fall_half) / release(fall);
    assert!(
        (a - 2.0).abs() < 0.15,
        "the attack took {a:.3} times as long"
    );
    assert!(
        (r - 0.5).abs() < 0.05,
        "the release took {r:.3} times as long"
    );

    // At 1 nothing moves, to the sample.
    let patch: Vec<(&str, f64)> = base.to_vec();
    let neutral: Vec<(&str, f64)> = base
        .iter()
        .copied()
        .chain([("egattack", 1.0), ("egrelease", 1.0)])
        .collect();
    assert_eq!(
        render(&patch, &note, &[], SECOND).0,
        render(&neutral, &note, &[], SECOND).0
    );
}

#[test]
fn attack_and_release_at_one_are_exactly_neutral_after_the_hosts_rounding() {
    // A value set by a host, a preset or Init passes `sanitise` (a step held in f32): 1.0 must come
    // out as 1.0, or every envelope would move by a hair.
    use zonus_devices::fm::{device, params as p};
    let mut values: Vec<f64> = p::PARAMS.iter().map(|s| s.default).collect();
    for i in [p::EG_ATTACK, p::EG_RELEASE] {
        values[i] = p::PARAMS[i].sanitise(1.0);
        println!("{} sanitised from 1.0: {:.10}", p::PARAMS[i].key, values[i]);
    }
    let cfg = device::build_config(&values);
    assert!(
        cfg.op.iter().all(|o| o.eg.time == [1.0; 4]),
        "every stage at exactly 1"
    );
}
