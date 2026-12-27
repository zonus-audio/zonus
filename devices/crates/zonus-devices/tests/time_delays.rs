//! Wave 2d (time): the C++ tests of the delays ported to the Rust devices -- the delay's part of
//! the app's `tests/Tests_FxDeviceDsp.cpp` (and its checks in `devices/tests/Tests_MiniView.cpp`),
//! `devices/tests/Tests_Multitap.cpp` and (in `time_delays_more.rs`) `Tests_PlexDelay.cpp`. The
//! arithmetic is called directly; everything audible is played through the Rust bundle and read
//! off the buffer. The C++ ran at 44.1 kHz where it said so; here everything runs at 48 kHz, so
//! the sample positions are the same times at the bundle's rate.

use zonus_device_sdk::DeviceDef;
use zonus_device_testkit::{Input, Instance};
use zonus_devices::{delay, multitap};

use crate::null::{BLOCK, RATE, apply, open, rust_bundle};

pub(crate) type Patch = Vec<(&'static str, f64)>;

pub(crate) fn make(device: &str, patch: &[(&'static str, f64)]) -> Instance {
    let mut d = open(&rust_bundle(), device);
    apply(&mut d, &patch.to_vec());
    d
}

/// `l` and `r` through `d`, a block at a time.
pub(crate) fn run2(d: &mut Instance, l: &[f32], r: &[f32]) -> [Vec<f32>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    let mut at = 0;
    while at < l.len() {
        let len = BLOCK.min(l.len() - at);
        let m = [l[at..at + len].to_vec(), r[at..at + len].to_vec()];
        let o = d
            .run(&Input {
                main: &m,
                sidechains: &[],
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

/// A unit impulse at frame 0 on the sides asked for, `frames` long.
fn impulse_on(frames: usize, left: bool, right: bool) -> [Vec<f32>; 2] {
    let mut x = [vec![0.0f32; frames], vec![0.0f32; frames]];
    x[0][0] = if left { 1.0 } else { 0.0 };
    x[1][0] = if right { 1.0 } else { 0.0 };
    x
}

pub(crate) fn impulse_response(
    d: &mut Instance,
    frames: usize,
    left: bool,
    right: bool,
) -> [Vec<f32>; 2] {
    let x = impulse_on(frames, left, right);
    run2(d, &x[0], &x[1])
}

/// Where the loudest sample in `from..to` is, and how loud.
fn loudest(x: &[f32], from: usize, to: usize) -> (usize, f32) {
    let mut best = (from, 0.0f32);
    for (i, v) in x.iter().enumerate().take(to.min(x.len())).skip(from) {
        if v.abs() > best.1 {
            best = (i, v.abs());
        }
    }
    best
}

pub(crate) fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

pub(crate) fn rms(x: &[f32]) -> f32 {
    let s = x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
    (s / x.len().max(1) as f64).sqrt() as f32
}

/// A sine at `hz` and `amp`, from sample `start` of an unbroken phase, `frames` long.
pub(crate) fn sine_from(hz: f64, amp: f64, start: usize, frames: usize) -> Vec<f32> {
    (start..start + frames)
        .map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / RATE).sin()) as f32)
        .collect()
}

/// The device's parameters at their defaults with `patch` over them, in parameter order.
pub(crate) fn params_of(def: &DeviceDef, patch: &[(&str, f64)]) -> Vec<f64> {
    let mut p: Vec<f64> = def.params.iter().map(|s| s.default).collect();
    for (k, v) in patch {
        let i = def.params.iter().position(|s| s.key == *k).unwrap();
        p[i] = *v;
    }
    p
}

// --- the delay (Tests_FxDeviceDsp.cpp) -----------------------------------------------------------

/// What `run` in the C++ test does: an impulse on the left (and on the right when `both`) through
/// a fresh delay set to `patch`.
fn delay_run(
    patch: &[(&'static str, f64)],
    bpm: Option<f64>,
    frames: usize,
    both: bool,
) -> [Vec<f32>; 2] {
    let mut d = make("delay", patch);
    if let Some(bpm) = bpm {
        d.set_tempo(bpm);
    }
    impulse_response(&mut d, frames, true, both)
}

#[test]
fn delay_at_full_mix_removes_the_dry_and_lands_the_echo_on_time() {
    // 10 ms is 480 samples at 48 kHz, a whole sample, so the echo is not split by the interpolator.
    let out = delay_run(
        &[("time", 10.0), ("feedback", 0.0), ("mix", 1.0)],
        None,
        2048,
        true,
    );
    let (dry, pk, at480) = (out[0][0], peak(&out[0]), out[0][480]);
    println!("sample 0 {dry}, peak {pk}, sample 480 {at480}");
    assert!(dry.abs() < 0.01, "delay removes dry at mix=1");
    assert!(pk > 0.5, "delay produces a delayed copy");
    assert!(
        (at480 - 1.0).abs() < 1.0e-4,
        "and it lands exactly on time, at unity"
    );
}

#[test]
fn delay_note_values_are_dotted_one_and_a_half_and_triplets_two_thirds() {
    let cases = [
        (2.0, 0.0, 1.0, "1/4 is one beat"),
        (3.0, 0.0, 0.5, "1/8 is half of it"),
        (3.0, 1.0, 0.75, "a dotted 1/8 is 1.5x"),
        (3.0, 2.0, 1.0 / 3.0, "a triplet 1/8 is 2/3"),
    ];
    for (div, modifier, want, what) in cases {
        let got = delay::division_beats(div, modifier);
        println!("{what}: {got} (want {want})");
        assert!((got - want).abs() < 1.0e-9, "{what}");
    }
}

#[test]
fn delay_audible_repeats_count_to_the_floor_and_stop_at_the_cap() {
    let floor = 0.012f32;
    let none = delay::audible_passes(0.0, 0.3, floor, 32);
    let mid = delay::audible_passes(0.5, 0.3, floor, 32);
    let high = delay::audible_passes(0.9, 0.3, floor, 32);
    let capped = delay::audible_passes(0.95, 0.3, floor, 32);
    let quiet = delay::audible_passes(0.9, 0.001, floor, 32);
    let amp = 0.3f32 * 0.5f32.powf((mid - 1) as f32);
    println!(
        "no feedback {none}; 0.5 -> {mid}, 0.9 -> {high}; 0.95 capped {capped}; quiet mix {quiet}; \
         the last counted at {amp}, the next at {} against the floor {floor}",
        amp * 0.5
    );
    assert_eq!(none, 1, "no feedback is one repeat");
    assert!(mid > 1 && mid < high, "more feedback is more repeats");
    assert_eq!(
        capped, 32,
        "and it stops at the cap rather than running away"
    );
    assert!(
        amp >= floor && amp * 0.5 < floor,
        "the count lands exactly on the floor"
    );
    assert_eq!(
        quiet, 1,
        "a mix quieter than the floor never gets past the first"
    );
}

#[test]
fn delay_tail_is_the_last_repeats_time_and_the_host_is_told_it() {
    let p = |off: f64, fb: f64, mix: f64, ping_pong: bool| {
        let mode = if ping_pong { 1.0 } else { 0.0 };
        params_of(
            &delay::DEF,
            &[
                ("offset", off),
                ("feedback", fb),
                ("mix", mix),
                ("mode", mode),
            ],
        )
    };
    let n = delay::audible_passes(0.5, 0.3, 0.012, 32);
    let t100 = delay::tail_ms(100.0, &p(0.0, 0.5, 0.3, false));
    let t200 = delay::tail_ms(200.0, &p(0.0, 0.5, 0.3, false));
    let t_more = delay::tail_ms(100.0, &p(0.0, 0.8, 0.3, false));
    let straight = delay::tail_ms(100.0, &p(50.0, 0.5, 0.3, false));
    let crossed = delay::tail_ms(100.0, &p(50.0, 0.5, 0.3, true));
    println!(
        "{n} repeats: 100 ms -> {t100} ms, 200 ms -> {t200}, feedback 0.8 -> {t_more}; \
         offset 50 %: stereo {straight}, ping-pong {crossed}"
    );
    assert!(
        (t100 - 100.0 * f64::from(n)).abs() < 1.0e-6,
        "the tail is the last repeat's time"
    );
    assert!(
        t200 > t100 * 1.9,
        "halve the tempo and the tail roughly doubles"
    );
    assert!(t_more > t100, "and more feedback rings for longer");
    assert!(
        (straight - 100.0 * f64::from(n)).abs() < 1.0e-6,
        "Stereo stays on the left side's time"
    );
    assert!(
        crossed > straight,
        "ping-pong picks up the offset side on every other hop"
    );

    let mut d = make("delay", &[("time", 300.0), ("feedback", 0.5), ("mix", 0.3)]);
    run2(&mut d, &[0.0; 512], &[0.0; 512]);
    let tail = d.tail().map(|s| f64::from(s) / RATE);
    println!("the device reports a tail of {tail:?} s");
    assert!(
        tail.is_some_and(|t| t > 1.0),
        "and the device tells its host a real tail length"
    );
}

#[test]
fn delay_synced_time_comes_from_the_hosts_tempo() {
    // The C++ read the resolved time off `currentDelayMs`; the Rust device publishes it only to its
    // editor's meter, so the echo's position in the buffer is the measurement here.
    let frames = 30_000;
    let echo_ms = |patch: &[(&'static str, f64)], bpm: f64| {
        let out = delay_run(patch, Some(bpm), frames, false);
        loudest(&out[0], 1, frames).0 as f64 / RATE * 1000.0
    };
    let base: Patch = vec![("sync", 1.0), ("div", 3.0), ("feedback", 0.0), ("mix", 1.0)];
    let with = |extra: &[(&'static str, f64)]| [base.as_slice(), extra].concat();
    let sync8 = echo_ms(&with(&[("dmod", 0.0), ("time", 999.0)]), 120.0);
    let dotted = echo_ms(&with(&[("dmod", 1.0)]), 120.0);
    let halved = echo_ms(&with(&[("dmod", 0.0)]), 60.0);
    println!("1/8 at 120 BPM {sync8} ms, dotted {dotted} ms, 1/8 at 60 BPM {halved} ms");
    assert!(
        (sync8 - 250.0).abs() < 1.0,
        "a synced 1/8 at 120 BPM is 250 ms, whatever the knob says"
    );
    assert!(
        (dotted - 375.0).abs() < 1.0,
        "and its dotted version is 375 ms"
    );
    assert!(
        (halved - 500.0).abs() < 1.0,
        "halve the tempo and the echo doubles"
    );
}

#[test]
fn delay_ping_pong_crosses_each_repeat_and_stereo_keeps_it() {
    let (d480, d960, d1440) = (480, 960, 1440);
    let pp = delay_run(
        &[
            ("sync", 0.0),
            ("time", 10.0),
            ("feedback", 0.5),
            ("mix", 1.0),
            ("mode", 1.0),
        ],
        None,
        2048,
        false,
    );
    let st = delay_run(
        &[
            ("sync", 0.0),
            ("time", 10.0),
            ("feedback", 0.5),
            ("mix", 1.0),
            ("mode", 0.0),
        ],
        None,
        2048,
        false,
    );
    println!(
        "ping-pong: L/R at 480 {}/{}, at 960 {}/{}, L at 1440 {}; stereo L/R at 960 {}/{}",
        pp[0][d480], pp[1][d480], pp[0][d960], pp[1][d960], pp[0][d1440], st[0][d960], st[1][d960]
    );
    assert!(
        (pp[0][d480] - 1.0).abs() < 1.0e-3,
        "ping-pong: first repeat on the played side"
    );
    assert!(
        pp[1][d480].abs() < 1.0e-3,
        "...and nothing yet on the other"
    );
    assert!(
        (pp[1][d960] - 0.5).abs() < 1.0e-3,
        "the second has crossed over"
    );
    assert!(pp[0][d960].abs() < 1.0e-3, "and left the side it came from");
    assert!(
        (pp[0][d1440] - 0.25).abs() < 1.0e-3,
        "the third is back again - it walks"
    );
    assert!(
        (st[0][d960] - 0.5).abs() < 1.0e-3,
        "in Stereo mode it repeats where it started"
    );
    assert!(
        st[1][d960].abs() < 1.0e-3,
        "and the other side stays out of it"
    );
}

#[test]
fn delay_offset_moves_the_right_side_against_the_left() {
    let out = delay_run(
        &[
            ("time", 20.0),
            ("feedback", 0.0),
            ("mix", 1.0),
            ("offset", 50.0),
        ],
        None,
        2048,
        true,
    );
    println!(
        "L at 960 {}, R at 1440 {}, R at 960 {}",
        out[0][960], out[1][1440], out[1][960]
    );
    assert!(
        (out[0][960] - 1.0).abs() < 1.0e-3,
        "the left side keeps the set time"
    );
    assert!(
        (out[1][1440] - 1.0).abs() < 1.0e-3,
        "the right one is offset by half again"
    );
    assert!(
        out[1][960].abs() < 1.0e-3,
        "and is no longer where the left one is"
    );
}

#[test]
fn delay_feedback_filters_are_out_of_the_way_until_moved() {
    let plain = delay_run(
        &[("time", 10.0), ("feedback", 0.0), ("mix", 1.0)],
        None,
        2048,
        false,
    );
    let dark = delay_run(
        &[
            ("time", 10.0),
            ("feedback", 0.0),
            ("mix", 1.0),
            ("highcut", 500.0),
        ],
        None,
        2048,
        false,
    );
    let (open_echo, dark_peak) = (plain[0][480], peak(&dark[0]));
    println!("wide open the echo is {open_echo}; with a 500 Hz high cut the peak is {dark_peak}");
    assert!(
        (open_echo - 1.0).abs() < 1.0e-4,
        "wide open, the echo is the input untouched"
    );
    assert!(
        dark_peak < 0.3,
        "a low high-cut takes the edge off it - the filter is in the path"
    );
}

#[test]
fn delay_moving_the_time_glides_instead_of_clicking() {
    let mut d = make("delay", &[("time", 20.0), ("feedback", 0.0), ("mix", 1.0)]);
    let history = 4 * 2048;
    let x = sine_from(700.0, 0.5, 0, history);
    run2(&mut d, &x, &x);
    apply(&mut d, &vec![("time", 60.0)]); // 960 -> 2880 samples, mid-note
    let x = sine_from(700.0, 0.5, history, 2048);
    let out = run2(&mut d, &x, &x);
    let biggest = out[0]
        .windows(2)
        .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    // The C++ asked `currentDelayMs`; here an impulse once the glide is over lands at the new time.
    let silence = vec![0.0f32; 48_000];
    run2(&mut d, &silence, &silence);
    let ir = impulse_response(&mut d, 4096, true, true);
    let (at, level) = loudest(&ir[0], 1, 4096);
    println!("biggest step while gliding {biggest}; afterwards the echo lands at {at} ({level})");
    assert!(
        at.abs_diff(2880) <= 1 && level > 0.9,
        "the delay took the new time"
    );
    assert!(
        biggest < 0.15,
        "changing the time glides instead of clicking"
    );
}

// --- the delay's mini view (Tests_MiniView.cpp) -------------------------------------------------

/// Every pixel's distance from the background, weighted by where it is (the C++ `fingerprint`).
fn fingerprint(px: &[u8], w: usize, bg: u32) -> f64 {
    let (bb, bgg, br) = (
        (bg & 0xff) as f64,
        ((bg >> 8) & 0xff) as f64,
        ((bg >> 16) & 0xff) as f64,
    );
    px.chunks(4)
        .enumerate()
        .map(|(i, p)| {
            let c = ((f64::from(p[2]) - br).abs()
                + (f64::from(p[1]) - bgg).abs()
                + (f64::from(p[0]) - bb).abs())
                / 3.0
                / 255.0;
            c * ((i % w) + 1) as f64 * ((i / w) + 1) as f64
        })
        .sum()
}

#[test]
fn delay_mini_view_follows_the_feedback_and_has_no_handles() {
    let (w, h, bg) = (60u32, 40u32, 0xff20_2228u32);
    let dry = make("delay", &[("feedback", 0.0), ("mix", 0.1)]);
    let wet = make("delay", &[("feedback", 0.75), ("mix", 0.5)]);
    let a = dry
        .mini_view_render(w, h, bg)
        .map(|p| fingerprint(&p, w as usize, bg));
    let b = wet
        .mini_view_render(w, h, bg)
        .map(|p| fingerprint(&p, w as usize, bg));
    let handle = dry.mini_view_handle_at(w, h, w as i32 / 2, h as i32 / 2);
    println!(
        "has {}, live {}; fingerprints {a:?} against {b:?}; handle at the centre {handle}",
        dry.mini_view_has(),
        dry.mini_view_is_live()
    );
    assert!(dry.mini_view_has(), "the delay still draws a mini view");
    assert!(
        handle < 0,
        "...with no handles, which is an answer rather than a gap"
    );
    assert!(
        !dry.mini_view_is_live(),
        "a delay's rhythm is its settings, not live"
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert!(
        (a - b).abs() > 1.0,
        "the delay mini view follows the feedback"
    );
}

// Tests_Routing.cpp's synced delay on a tempo curve runs the app's transport and track graph, which
// are C++ only; the sync itself is held above against the transport's tempo.

// --- the multitap (Tests_Multitap.cpp) -----------------------------------------------------------

/// The key of tap `t`'s `what` (0-based tap, as the C++ `tapParamId`).
fn tap(t: usize, what: &str) -> &'static str {
    let key = format!("t{}{what}", t + 1);
    multitap::DEF
        .params
        .iter()
        .find(|s| s.key == key)
        .unwrap()
        .key
}

/// Fully wet, no feedback, tap 0 alone on; everything else off.
fn one_tap(pos: f64, level: f64, pan: f64) -> Patch {
    let mut s: Patch = (0..multitap::MAX_TAPS)
        .map(|t| (tap(t, "on"), 0.0))
        .collect();
    s.extend([
        (tap(0, "on"), 1.0),
        (tap(0, "pos"), pos),
        (tap(0, "lvl"), level),
        (tap(0, "pan"), pan),
        ("sync", 0.0),
        ("time", 100.0),
        ("feedback", 0.0),
        ("mix", 1.0),
        ("lowcut", 20.0),
        ("highcut", 20_000.0),
    ]);
    s
}

fn tap_ir(patch: &Patch, seconds: f64) -> [Vec<f32>; 2] {
    let mut d = make("multitap", patch);
    impulse_response(&mut d, (seconds * RATE) as usize, true, true)
}

const QUARTER_SECOND: usize = (0.25 * RATE) as usize;

#[test]
fn multitap_tap_lands_at_its_fraction_of_the_base_period() {
    let ir = tap_ir(&one_tap(0.5, 1.0, 0.0), 0.3);
    let (at, pk) = loudest(&ir[0], 10, QUARTER_SECOND);
    println!("a tap at 0.5 of 100 ms: {at} samples, {pk}");
    assert!(
        at.abs_diff(2400) <= 2,
        "a tap at 0.5 of a 100 ms base lands at 50 ms"
    );
    assert!(pk > 0.5, "...and it is actually there");

    let mut s = one_tap(0.5, 1.0, 0.0);
    s.push(("time", 200.0));
    let ir = tap_ir(&s, 0.4);
    let (at, pk) = loudest(&ir[0], 10, (0.35 * RATE) as usize);
    println!("the same tap of a 200 ms base: {at} samples, {pk}");
    assert!(
        at.abs_diff(4800) <= 2,
        "doubling the base period doubles where the tap lands"
    );
    assert!(pk > 0.5, "...still audibly");
}

#[test]
fn multitap_level_is_honoured_and_the_pan_is_constant_power() {
    let full = loudest(&tap_ir(&one_tap(0.5, 1.0, 0.0), 0.3)[0], 10, QUARTER_SECOND).1;
    let half = loudest(&tap_ir(&one_tap(0.5, 0.5, 0.0), 0.3)[0], 10, QUARTER_SECOND).1;
    let ratio = half / full.max(1.0e-6);
    let ir_l = tap_ir(&one_tap(0.5, 1.0, -1.0), 0.3);
    let (l, r) = (
        loudest(&ir_l[0], 10, QUARTER_SECOND).1,
        loudest(&ir_l[1], 10, QUARTER_SECOND).1,
    );
    let centre = full / l.max(1.0e-6);
    println!("half level / full {ratio}; hard left L {l} R {r}; centre / hard left {centre}");
    assert!(
        (ratio - 0.5).abs() < 0.05,
        "a tap at half level comes back half as loud"
    );
    assert!(
        l > 0.5 && r < 0.02,
        "a tap panned hard left comes back on the left only"
    );
    assert!(
        (centre - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.03,
        "centre is 3 dB down per side, not 6"
    );
}

#[test]
fn multitap_several_taps_are_several_echoes() {
    let mut s = one_tap(0.25, 1.0, 0.0);
    s.extend([
        (tap(1, "on"), 1.0),
        (tap(1, "pos"), 0.75),
        (tap(1, "lvl"), 1.0),
        (tap(1, "pan"), 0.0),
    ]);
    let ir = tap_ir(&s, 0.3);
    let (a, b, between) = (
        loudest(&ir[0], 1000, 1400).1,
        loudest(&ir[0], 3400, 3800).1,
        loudest(&ir[0], 1600, 3200).1,
    );
    println!("25 ms {a}, 75 ms {b}, between {between}");
    assert!(a > 0.4, "the first tap is at its own position");
    assert!(b > 0.4, "and the second at its own, from one line");
    assert!(between < 0.05, "with nothing between them");
}

#[test]
fn multitap_feedback_repeats_the_pattern_at_the_base_period() {
    let mut s = one_tap(0.5, 1.0, 0.0);
    s.push(("feedback", 0.7));
    let ir = tap_ir(&s, 0.5);
    let (first, again, not_at_100) = (
        loudest(&ir[0], 2300, 2500).1,
        loudest(&ir[0], 7100, 7300).1,
        loudest(&ir[0], 4600, 4900).1,
    );
    println!("50 ms {first}, 150 ms {again}, 100 ms {not_at_100}");
    assert!(first > 0.4, "the tap itself, at 50 ms");
    assert!(again > 0.15, "and again at 150 ms - one base period later");
    assert!(
        not_at_100 < 0.05,
        "not at 100 ms: the feedback loops the pattern"
    );
}

#[test]
fn multitap_tap_model_counts_what_is_on() {
    // The C++ `activeTapCount`/`firstFreeSlot`/`setTapOn` are device methods the Rust port does not
    // have; the editor asks `multitap::is_on` over the parameters, which is what is held here.
    let mut p = params_of(&multitap::DEF, &one_tap(0.5, 1.0, 0.0));
    let count = |p: &[f64]| {
        (0..multitap::MAX_TAPS)
            .filter(|t| multitap::is_on(p, *t))
            .count()
    };
    let free = (0..multitap::MAX_TAPS).find(|t| !multitap::is_on(&p, *t));
    let one = count(&p);
    p[multitap::param(3, multitap::ON)] = 1.0;
    let two = count(&p);
    p[multitap::param(0, multitap::ON)] = 0.0;
    let after = count(&p);
    println!("{one} on, first free {free:?}; one more on {two}; tap 0 off {after}");
    assert_eq!(one, 1, "the test preset leaves one tap on");
    assert_eq!(free, Some(1), "the first free slot is the second");
    assert_eq!(two, 2, "turning one on adds it to the pattern");
    assert!(
        after == 1 && !multitap::is_on(&p, 0),
        "and turning one off removes it"
    );
}

#[test]
fn multitap_factory_bank_is_wired_and_its_presets_are_patterns() {
    let mut d = make("multitap", &[]);
    let bank = d.factory_presets();
    println!("{} factory presets", bank.len());
    assert!(
        !bank.is_empty(),
        "its factory bank loads from resources/presets/multitap.json"
    );
    let patch: Patch = bank[0]
        .values
        .iter()
        .filter_map(|(k, v)| {
            multitap::DEF
                .params
                .iter()
                .find(|s| s.key == k.as_str())
                .map(|s| (s.key, *v))
        })
        .collect();
    apply(&mut d, &patch);
    let ids: Vec<(String, u32)> = d
        .params()
        .into_iter()
        .map(|p| (p.key.unwrap(), p.id))
        .collect();
    let on = (0..multitap::MAX_TAPS)
        .filter(|t| {
            let key = tap(*t, "on");
            let id = ids.iter().find(|(k, _)| k == key).unwrap().1;
            d.value(id).unwrap() > 0.5
        })
        .count();
    println!("{:?}: {on} taps on", bank[0].name);
    assert!(
        on > 1,
        "a factory preset really is a pattern rather than one tap"
    );
}

#[test]
fn multitap_with_no_taps_on_is_silence_not_a_pass_through() {
    let mut s = one_tap(0.5, 1.0, 0.0);
    s.push((tap(0, "on"), 0.0));
    let pk = loudest(&tap_ir(&s, 0.3)[0], 10, QUARTER_SECOND).1;
    println!("every tap off, fully wet: {pk}");
    assert!(
        pk < 0.001,
        "with every tap off and the mix fully wet there is nothing to hear"
    );
}
