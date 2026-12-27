//! Wave 2d (time): `devices/tests/Tests_PlexDelay.cpp` ported to the Rust plex delay -- the second
//! half of `time_delays.rs`, whose helpers it shares. The network's own functions (`Settings`,
//! `line_length_ms`, `echo_envelope`) are called directly; everything audible is played through the
//! Rust bundle at 48 kHz, as the C++ ran.

use zonus_device_testkit::Instance;
use zonus_device_testkit::null::noise;
use zonus_devices::plexdelay;

use crate::null::{RATE, apply, rust_bundle};
use crate::time_delays::{Patch, impulse_response, make, params_of, peak, rms, run2, sine_from};

/// Wet only, no filtering, no modulation, eight lines.
fn plain(decay_sec: f64, diffusion: f64) -> Patch {
    vec![
        ("lines", 6.0),
        ("sync", 0.0),
        ("time", 300.0),
        ("div", 2.0),
        ("dmod", 0.0),
        ("size", 0.5),
        ("decay", decay_sec),
        ("diff", diffusion),
        ("predelay", 0.0),
        ("lowcut", 20.0),
        ("highcut", 20_000.0),
        ("modrate", 0.4),
        ("moddepth", 0.0),
        ("width", 1.0),
        ("hold", 0.0),
        ("mix", 1.0),
        ("output", 0.0),
    ]
}

fn with(mut p: Patch, extra: &[(&'static str, f64)]) -> Patch {
    p.extend_from_slice(extra);
    p
}

/// What the device's settings are for `patch` (the C++ `currentSettings`).
fn plex_settings(patch: &Patch) -> plexdelay::Settings {
    let p = params_of(&plexdelay::DEF, patch);
    plexdelay::Settings::of(&p, plexdelay::base_ms(&p, 120.0))
}

/// Noise that differs between the channels, as the C++ `fillNoise`: the network takes the mono
/// sum, so `n` and `-n` would send it nothing; two seeds are two independent signals.
fn noise2(seed: u64, frames: usize) -> [Vec<f32>; 2] {
    [
        noise(seed, frames),
        noise(seed.wrapping_mul(31).wrapping_add(17), frames),
    ]
}

/// Frames for `seconds` rounded up to whole `window`s, as the C++ loops `at < seconds * SR`.
fn frames_for(seconds: f64, window: usize) -> usize {
    ((seconds * RATE) as usize).div_ceil(window) * window
}

/// The peak of both channels in each `window` of `out`.
fn window_peaks(out: &[Vec<f32>; 2], window: usize) -> Vec<f32> {
    out[0]
        .chunks(window)
        .zip(out[1].chunks(window))
        .map(|(l, r)| peak(l).max(peak(r)))
        .collect()
}

/// An impulse through and the peak of every `window` over `seconds` (the C++ `impulseTail`).
fn impulse_tail(d: &mut Instance, seconds: f64, window: usize) -> Vec<f32> {
    let frames = frames_for(seconds, window);
    window_peaks(&impulse_response(d, frames, true, true), window)
}

/// How long the tail takes to fall 60 dB after 1.5 s of noise is cut off, in 4096-sample windows of
/// the left channel's energy (the C++ `measuredT60`).
fn measured_t60(d: &mut Instance, listen_seconds: f64) -> f64 {
    const WINDOW: usize = 4096;
    let fill = noise2(2024, frames_for(1.5, WINDOW));
    run2(d, &fill[0], &fill[1]);
    let silence = vec![0.0f32; frames_for(listen_seconds, WINDOW)];
    let out = run2(d, &silence, &silence);
    let rms: Vec<f32> = out[0].chunks(WINDOW).map(rms).collect();
    if rms.is_empty() || rms[0] <= 0.0 {
        return 0.0;
    }
    rms.iter()
        .position(|v| *v < rms[0] * 0.001)
        .unwrap_or(rms.len()) as f64
        * WINDOW as f64
        / RATE
}

/// The fraction of an envelope more than 30 dB under its peak: are the echoes still separate.
fn gap_fraction(env: &[f32]) -> f32 {
    env.iter().filter(|v| **v < 0.0316).count() as f32 / env.len().max(1) as f32
}

/// Noise for `seconds`, then `hold` on, then `held_seconds` of silence: the rms of the 256-sample
/// window that straddles one second in, and of the last one.
fn held_levels(patch: &Patch, seed: u64) -> (f32, f32) {
    const WINDOW: usize = 256;
    let mut d = make("plexdelay", patch);
    let fill = noise2(seed, frames_for(1.0, WINDOW));
    run2(&mut d, &fill[0], &fill[1]);
    apply(&mut d, &vec![("hold", 1.0)]);
    let silence = vec![0.0f32; frames_for(5.0, WINDOW)];
    let out = run2(&mut d, &silence, &silence);
    let windows: Vec<f32> = out[0].chunks(WINDOW).map(rms).collect();
    (windows[RATE as usize / WINDOW], *windows.last().unwrap())
}

#[test]
fn plex_matrix_cannot_run_away_at_any_diffusion() {
    let (mut worst_seen, mut worst_at, mut bounded) = (0.0f32, 0.0f64, true);
    for diff in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let mut d = make("plexdelay", &with(plain(30.0, diff), &[("output", 12.0)]));
        let x = noise2(99, frames_for(12.0, 256));
        let worst = peak(&run2(&mut d, &x[0], &x[1]).concat());
        println!("diffusion {diff}: peak {worst} over twelve seconds of noise");
        if !worst.is_finite() || worst > 40.0 {
            bounded = false;
        }
        if worst > worst_seen {
            (worst_seen, worst_at) = (worst, diff);
        }
    }
    println!("worst {worst_seen} at d={worst_at}");
    assert!(
        bounded,
        "eight lines cross-feeding stay finite and bounded at every diffusion"
    );
}

#[test]
fn plex_decay_is_the_time_the_knob_says_whatever_the_diffusion() {
    let mut right = true;
    for want in [1.0, 3.0, 8.0] {
        let mut d = make("plexdelay", &with(plain(want, 0.7), &[("time", 150.0)]));
        let got = measured_t60(&mut d, want * 2.0 + 1.0);
        println!("decay {want} s -> T60 {got:.2} s");
        if got < want * 0.6 || got > want * 1.5 {
            right = false;
        }
    }
    assert!(
        right,
        "the tail takes the number of seconds the DECAY knob says"
    );

    let ta = measured_t60(&mut make("plexdelay", &plain(2.0, 0.0)), 5.0);
    let tb = measured_t60(&mut make("plexdelay", &plain(2.0, 1.0)), 5.0);
    println!("diffusion 0: {ta:.2} s, diffusion 1: {tb:.2} s");
    assert!(
        (ta - tb).abs() < 1.0,
        "diffusion changes the DENSITY, not the length"
    );
}

#[test]
fn plex_diffusion_fills_the_gaps_between_the_echoes() {
    let mut s = plex_settings(&plain(3.0, 0.0));
    s.base_ms = 150.0;
    s.decay_sec = 20.0;
    s.diffusion = 0.0;
    let separate = plexdelay::echo_envelope(&s, RATE, 360, 1.5);
    s.diffusion = 1.0;
    let smeared = plexdelay::echo_envelope(&s, RATE, 360, 1.5);
    let (apart, full) = (gap_fraction(&separate), gap_fraction(&smeared));
    println!(
        "gaps: {:.0} % with the lines separate, {:.0} % fully crossed",
        apart * 100.0,
        full * 100.0
    );
    assert!(
        apart > full + 0.2,
        "cross-feeding fills the gaps between the echoes"
    );
    assert!(
        apart > 0.25,
        "...and with diffusion at zero the echoes are genuinely separate"
    );
}

#[test]
fn plex_picture_and_audio_put_the_first_echo_at_the_shortest_line() {
    let s = plex_settings(&plain(3.0, 0.5));
    let shortest = (0..plexdelay::MAX_LINES)
        .map(|i| plexdelay::line_length_ms(&s, i))
        .fold(f32::MAX, f32::min);
    let env = plexdelay::echo_envelope(&s, RATE, 360, 1.5);
    let first_bucket = env.iter().position(|v| *v > 0.05).unwrap_or(env.len());
    let drawn = first_bucket as f32 / env.len() as f32 * 1500.0;

    let peaks = impulse_tail(&mut make("plexdelay", &plain(3.0, 0.5)), 1.5, 64);
    let first_block = peaks
        .iter()
        .skip(1)
        .position(|v| *v > 0.02)
        .map_or(peaks.len(), |i| i + 1);
    let heard = first_block as f32 * 64.0 / RATE as f32 * 1000.0;
    println!("shortest line {shortest:.0} ms; drawn {drawn:.0} ms; heard {heard:.0} ms");
    assert!(
        (drawn - shortest).abs() < 20.0,
        "the first echo in the drawing lands at the shortest line"
    );
    assert!(
        (heard - shortest).abs() < 20.0,
        "...and so does the first echo you actually hear"
    );
}

#[test]
fn plex_lines_never_collapse_onto_each_other() {
    let mut s = plex_settings(&plain(3.0, 0.8));
    s.base_ms = 300.0;
    let mut closest = f32::MAX;
    for size in [0.0, 0.25, 0.5, 0.75, 1.0] {
        s.size = size;
        for i in 1..plexdelay::MAX_LINES {
            closest = closest.min(
                (plexdelay::line_length_ms(&s, i) - plexdelay::line_length_ms(&s, i - 1)).abs(),
            );
        }
    }
    println!("the closest two lines get: {closest:.1} ms");
    assert!(
        closest >= 1.0,
        "no Size setting makes two lines the same length"
    );
}

#[test]
fn plex_hold_keeps_what_is_in_the_matrix_and_lets_nothing_in() {
    let (at_one, at_five) = held_levels(&plain(0.6, 0.8), 7);
    println!("held on a 0.6 s decay: {at_one:.3} -> {at_five:.3} rms");
    assert!(
        at_one > 0.001 && at_five > at_one * 0.8,
        "held, the matrix keeps what is in it"
    );

    let mut e = make("plexdelay", &with(plain(0.6, 0.8), &[("hold", 1.0)]));
    let quiet = impulse_tail(&mut e, 1.0, 256);
    let loud = quiet.iter().skip(1).fold(0.0f32, |m, v| m.max(*v));
    println!("an impulse into a held matrix: {loud}");
    assert!(loud < 0.01, "...and nothing new gets in while it is held");
}

#[test]
fn plex_at_zero_mix_is_a_wire() {
    let mut d = make("plexdelay", &with(plain(10.0, 1.0), &[("mix", 0.0)]));
    let x = noise(3, frames_for(0.5, 256));
    let out = run2(&mut d, &x, &x);
    // The mix glides (20 ms), so the first quarter second is a crossfade, not yet a wire.
    let from = frames_for(0.25, 256);
    let worst = out[0][from..]
        .iter()
        .zip(&x[from..])
        .fold(0.0f32, |m, (o, i)| m.max((o - i).abs()));
    println!("worst error at zero mix: {worst:e}");
    assert!(
        worst < 1.0e-4,
        "at zero mix the device is a wire, however hard the matrix is running"
    );
}

#[test]
fn plex_pitch_off_is_bit_for_bit_the_plain_delay() {
    let s = with(plain(3.0, 0.8), &[("moddepth", 0.0)]);
    let a = impulse_tail(&mut make("plexdelay", &s), 1.5, 256);
    let b = impulse_tail(
        &mut make(
            "plexdelay",
            &with(
                s.clone(),
                &[("shift", 0.0), ("detune", 0.0), ("grain", 200.0)],
            ),
        ),
        1.5,
        256,
    );
    let worst = a
        .iter()
        .zip(&b)
        .fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    println!("worst difference with the shifters at zero: {worst}");
    assert_eq!(
        worst, 0.0,
        "with shift and detune at zero the shifters are out of the loop"
    );
}

#[test]
fn plex_shift_in_the_loop_compounds_and_the_tail_climbs() {
    let s = with(
        plain(4.0, 0.3),
        &[
            ("time", 200.0),
            ("moddepth", 0.0),
            ("highcut", 20_000.0),
            ("shift", 12.0),
            ("grain", 80.0),
        ],
    );
    let mut d = make("plexdelay", &s);
    let burst: Vec<f32> = sine_from(220.0, 0.4, 0, frames_for(0.4, 512));
    run2(&mut d, &burst, &burst);
    let mut crossings_over = |seconds: f64| {
        let silence = vec![0.0f32; frames_for(seconds, 512)];
        let out = run2(&mut d, &silence, &silence);
        let (mut n, mut prev) = (0, 0.0f32);
        for &v in &out[0] {
            if prev <= 0.0 && v > 0.0 && v.abs() > 1.0e-4 {
                n += 1;
            }
            prev = v;
        }
        f64::from(n) / seconds
    };
    let early = crossings_over(0.6);
    let late = crossings_over(1.2);
    println!("{early:.0} crossings/s early, {late:.0} late");
    assert!(
        late > early * 1.3,
        "a shift in the feedback path compounds - the tail climbs"
    );
}

#[test]
fn plex_detune_spreads_the_voices_and_the_settings_know_it() {
    let s = with(plain(3.0, 0.6), &[("moddepth", 0.0), ("detune", 40.0)]);
    let tail = impulse_tail(&mut make("plexdelay", &s), 2.0, 256);
    let loud = tail.iter().fold(0.0f32, |m, v| m.max(*v));
    let (on, off) = (
        plex_settings(&s).pitch_active(),
        plex_settings(&plain(3.0, 0.6)).pitch_active(),
    );
    println!("detuned tail peak {loud}; pitch active {on}, without {off}");
    assert!(
        loud > 0.01 && loud.is_finite(),
        "eight voices detuned across 40 cents still make a tail"
    );
    assert!(on, "...and the device knows the shifters are running");
    assert!(!off, "...and that they are not, when they are not");
}

#[test]
fn plex_shimmer_stays_bounded() {
    let s = with(
        plain(12.0, 0.95),
        &[
            ("time", 180.0),
            ("shift", 12.0),
            ("detune", 15.0),
            ("highcut", 6000.0),
            ("output", 6.0),
        ],
    );
    let mut d = make("plexdelay", &s);
    let x = noise2(11, frames_for(15.0, 256));
    let worst = peak(&run2(&mut d, &x[0], &x[1]).concat());
    println!("a shimmer at a twelve-second decay on fifteen seconds of noise: peak {worst}");
    assert!(worst.is_finite() && worst < 40.0, "a shimmer stays bounded");
}

#[test]
fn plex_held_with_a_shift_the_bed_holds_instead_of_climbing() {
    let (at_one, at_five) = held_levels(&with(plain(3.0, 0.8), &[("shift", 12.0)]), 5);
    println!("held with a shift: {at_one:.3} -> {at_five:.3} rms");
    assert!(
        at_one > 0.001 && at_five > at_one * 0.8,
        "held with a shift set, the bed holds"
    );
}

#[test]
fn plex_registry_knows_it() {
    let made = rust_bundle()
        .create(&zonus_device_sdk::plugin_id("plexdelay"))
        .is_ok();
    println!("made by id: {made}; named {:?}", plexdelay::DEF.name);
    assert!(
        made && plexdelay::DEF.name == "Plex Delay",
        "the factory makes one by id"
    );
}
