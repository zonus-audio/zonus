//! The IR player's own claims, each an arithmetic one (C++ `Tests_Ir.cpp` ported, and what the
//! Rust device adds): the convolver puts a tap exactly where it is across every partition boundary,
//! is the exact convolution to within rounding, and rewrites its response a bounded amount per
//! block; the resampler's measured criteria; and the device through the Rust bundle: a wire with
//! nothing loaded, zero latency, a delay, a comb, the decay, the trims (live, the person's accepted
//! deviation), a response stored at another rate, the four-second cap, a state load while playing
//! and the allocation guard (the worst block, hostile nodes: `irplayer_robust.rs`). Every assertion prints what it compares.

use zonus_device_testkit::null::{noise, peak};
use zonus_devices::irplayer::audio_file::read;
use zonus_devices::irplayer::convolver::Engine;
use zonus_devices::irplayer::impulse::{Cut, Impulse, Window};
use zonus_devices::irplayer::load_file;
use zonus_devices::irplayer::resample::{frames_at, resample};

use crate::bundles::rust_bundle;
use crate::irplayer::{B, id_of, opened, run, state_blob};
use crate::irplayer_fixtures as fixtures;

const SR: f64 = 48_000.0;

fn cut_of(response: &[Vec<f32>], start_ms: f32, length_ms: f32) -> Cut {
    Cut::new(
        response,
        Window::new(response[0].len(), SR, start_ms, length_ms).unwrap(),
    )
}

/// `x` through `e` (lane 0) in blocks of `block`.
fn through(e: &mut Engine, x: &[f32], block: usize) -> Vec<f32> {
    let mut y = x.to_vec();
    for piece in y.chunks_mut(block) {
        e.process(0, 0, piece);
    }
    y
}

fn impulse(n: usize) -> Vec<f32> {
    let mut v = vec![0.0; n];
    v[0] = 1.0;
    v
}

#[test]
fn convolver_puts_a_tap_exactly_where_it_is_across_every_partition_boundary() {
    for k in [
        0usize, 1, 127, 128, 129, 191, 192, 1023, 1024, 1025, 1535, 1536, 8191, 8192, 8193, 12_288,
        30_000,
    ] {
        let mut h = vec![0.0f32; 40_000];
        h[k] = 1.0;
        let response = vec![h];
        let cut = cut_of(&response, 0.0, 4000.0);
        let mut e = Engine::new(&response, 40_000, 2, cut.window);
        assert_eq!(e.cut(), cut, "the engine's gain is the cut's");
        let y = through(&mut e, &impulse(45_000), 300);
        let (at, v) =
            y.iter().enumerate().fold(
                (0, 0.0f32),
                |b, (i, v)| if v.abs() > b.1.abs() { (i, *v) } else { b },
            );
        let stray = y
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != k)
            .fold(0.0f32, |m, (_, v)| m.max(v.abs()));
        println!(
            "tap at {k:>5}: out {v:.7} at {at:>5} (the cut's gain {:.7}), elsewhere at most {stray:.1e}",
            cut.scale
        );
        assert_eq!(at, k);
        assert!((v - cut.scale).abs() <= 1e-6 * cut.scale && stray <= 1e-6 * cut.scale);
    }
}

#[test]
fn convolver_is_the_exact_convolution_to_within_rounding() {
    // A response reaching every stage, a signal, and the convolution in f64 by its definition.
    let h: Vec<f32> = noise(7, 12_000)
        .iter()
        .enumerate()
        .map(|(i, v)| v * (-(i as f32) / 3000.0).exp())
        .collect();
    let response = vec![h];
    let cut = cut_of(&response, 0.0, 4000.0);
    let taps: Vec<f64> = (0..cut.window.take)
        .map(|i| f64::from(cut.tap(&response[0], i)))
        .collect();
    let x = noise(8, 20_000);
    let exact: Vec<f64> = (0..x.len())
        .map(|n| {
            (0..=n.min(taps.len() - 1))
                .map(|k| taps[k] * f64::from(x[n - k]))
                .sum()
        })
        .collect();
    for block in [64usize, 512, 997] {
        let mut e = Engine::new(&response, 12_000, 2, cut.window);
        let y = through(&mut e, &x, block);
        let worst = y
            .iter()
            .zip(&exact)
            .fold(0.0f64, |m, (a, b)| m.max((f64::from(*a) - b).abs()));
        let level = exact.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let db = 20.0 * (worst / level).log10();
        println!("blocks of {block}: worst {worst:.2e} against a peak of {level:.3}: {db:.1} dB");
        assert!(
            db <= -110.0,
            "the criterion is -110 dB under the output's peak"
        );
    }
}

#[test]
fn convolver_rewrites_a_bounded_amount_per_block_then_plays_what_a_fresh_one_plays() {
    let response = vec![noise(3, 192_000), noise(4, 192_000)];
    let (a, b) = (
        cut_of(&response, 0.0, 4000.0),
        cut_of(&response, 12.0, 2500.0),
    );
    let x = noise(5, 96_000);
    let mut e = Engine::new(&response, 192_001, 2, a.window);
    let mut y = x.clone();
    let mut blocks = 0;
    e.request(b.window);
    for (i, piece) in y.chunks_mut(B).enumerate() {
        if e.rewriting() {
            blocks += 1;
            if !e.advance(&response, piece.len()) {
                println!(
                    "the rewrite of a 2.5 s stereo cut took {blocks} blocks of {B} (done in block {i})"
                );
            }
        }
        e.process(0, 0, piece);
    }
    assert!(blocks > 1 && blocks < 64, "{blocks} blocks");
    assert_eq!(
        e.cut(),
        b,
        "the gain summed a piece at a time is the gain summed at once"
    );
    let mut fresh = Engine::new(&response, 192_001, 2, b.window);
    let z = through(&mut fresh, &x, B);
    let tail = (blocks * B + 2 * 8192)..x.len();
    let worst = y[tail.clone()]
        .iter()
        .zip(&z[tail.clone()])
        .fold(0.0f32, |m, (p, q)| m.max((p - q).abs()));
    println!(
        "after it, against a fresh engine on the same input: worst {worst:.2e} from {}",
        tail.start
    );
    assert!(worst <= 1e-6);
}

#[test]
fn convolver_follows_a_window_moving_every_block_and_settles_on_the_last() {
    // START dragged: a new window every block for 400 blocks, then still. Only the newest waits,
    // so rewrites keep completing while it moves, and the last one is what plays after.
    let response = vec![noise(6, 192_000), noise(7, 192_000)];
    let x = noise(8, 600 * B);
    let first = cut_of(&response, 0.0, 4000.0).window;
    let mut e = Engine::new(&response, 192_001, 2, first);
    let mut y = x.clone();
    let mut played = vec![first.from];
    let mut last = first;
    for (i, piece) in y.chunks_mut(B).enumerate() {
        if i < 400 {
            last = cut_of(&response, i as f32 * 0.25, 4000.0).window;
            e.request(last);
        }
        e.advance(&response, piece.len());
        e.process(0, 0, piece);
        if played.last() != Some(&e.cut().window.from) {
            played.push(e.cut().window.from);
        }
    }
    println!(
        "while START moved, {} windows played (first sample {:?}); after: {:?}, the last asked {:?}",
        played.len(),
        played,
        e.cut().window,
        last
    );
    assert!(played.len() > 4, "rewrites complete while it moves");
    assert_eq!(e.cut().window, last, "and the last window is what plays");
    assert!(!e.rewriting());
    let mut fresh = Engine::new(&response, 192_001, 2, last);
    let z = through(&mut fresh, &x, B);
    let tail = (500 * B)..x.len();
    let worst = y[tail.clone()]
        .iter()
        .zip(&z[tail])
        .fold(0.0f32, |m, (p, q)| m.max((p - q).abs()));
    println!("from block 500, against a fresh engine with the last window: worst {worst:.2e}");
    assert!(worst <= 1e-6);
}

fn sine(hz: f64, rate: f64, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| ((std::f64::consts::TAU * hz * i as f64 / rate).sin() * 0.5) as f32)
        .collect()
}

#[test]
fn resampler_meets_its_measured_criteria() {
    // Criteria named from a probe of 2026-11-27: four-point
    // Lagrange's own droop and error, nothing better claimed.
    let x = noise(9, 1000);
    assert_eq!(resample(&x, 1.0, 1000), x, "at one, a copy");
    for (from, to) in [
        (44_100.0, 48_000.0),
        (48_000.0, 44_100.0),
        (48_000.0, 96_000.0),
    ] {
        for (hz, max_gain_db, max_error_db) in [
            (1000.0, 0.01, -95.0),
            (5000.0, 0.05, -40.0),
            (10_000.0, 0.5, -20.0),
        ] {
            let n = 20_000;
            let m = frames_at(n, from, to);
            let y = resample(&sine(hz, from, n), from / to, m);
            let ideal = sine(hz, to, m);
            let (a, b) = (500, m - 500);
            let (mut s, mut c) = (0.0f64, 0.0f64);
            for k in a..b {
                let w = std::f64::consts::TAU * hz * k as f64 / to;
                s += f64::from(y[k]) * w.sin();
                c += f64::from(y[k]) * w.cos();
            }
            let gain = 20.0 * (2.0 * (s * s + c * c).sqrt() / (b - a) as f64 / 0.5).log10();
            let delay = -c.atan2(s) / (std::f64::consts::TAU * hz / to);
            let err = (a..b).fold(0.0f64, |e, k| e.max(f64::from((y[k] - ideal[k]).abs())));
            let err_db = 20.0 * (err / 0.5).log10();
            println!(
                "{from} -> {to}, {hz} Hz: gain {gain:+.4} dB, delay {delay:+.4} samples, error {err_db:.1} dB"
            );
            assert!(gain.abs() <= max_gain_db && delay.abs() <= 0.01 && err_db <= max_error_db);
        }
    }
    // An impulse lands where the ratio puts it.
    let mut x = vec![0.0f32; 2000];
    x[441] = 1.0;
    let y = resample(&x, 44_100.0 / 48_000.0, 2200);
    let centroid: f64 = y
        .iter()
        .enumerate()
        .map(|(k, v)| k as f64 * f64::from(*v))
        .sum::<f64>()
        / y.iter().map(|v| f64::from(*v)).sum::<f64>();
    println!("a sample at 441 of 44.1 kHz: centroid {centroid:.4} at 48 kHz (480)");
    assert!((centroid - 480.0).abs() < 1e-3);
    // Moving down folds what lies above the new Nyquist back, unfiltered: held as measured.
    let y = resample(&sine(30_000.0, 96_000.0, 20_000), 2.0, 10_000);
    let folded = 20.0 * (f64::from(peak(&[y[500..9500].to_vec()])) / 0.5).log10();
    println!("30 kHz at 96 kHz moved to 48 kHz: at 18 kHz, {folded:.1} dB of its level");
    assert!(folded > -0.5, "no anti-alias filter, as recorded");
}

/// A response with taps (sample, gain), `n` long, as a mono impulse at 48 kHz.
fn taps(list: &[(usize, f32)], n: usize) -> Impulse {
    let mut c = vec![0.0f32; n];
    for &(at, g) in list {
        c[at] = g;
    }
    Impulse {
        channels: vec![c],
        rate: SR,
        name: "taps".into(),
    }
}

fn mono_in(x: Vec<f32>) -> Vec<Vec<f32>> {
    vec![x.clone(), x]
}

fn loudest(x: &[f32]) -> (usize, f32) {
    x.iter().enumerate().fold(
        (0, 0.0f32),
        |b, (i, v)| if v.abs() > b.1.abs() { (i, *v) } else { b },
    )
}

fn amplitude_at(x: &[f32], hz: f64, from: usize) -> f64 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate().skip(from) {
        let w = std::f64::consts::TAU * hz * i as f64 / SR;
        re += f64::from(*v) * w.cos();
        im += f64::from(*v) * w.sin();
    }
    2.0 * (re * re + im * im).sqrt() / (x.len() - from) as f64
}

#[test]
fn ir_player_is_a_wire_with_nothing_loaded_and_has_no_latency_with_a_response() {
    let lib = rust_bundle();
    let mut empty = lib
        .create(&zonus_device_sdk::plugin_id("irplayer"))
        .unwrap();
    empty.activate(SR, B as u32);
    let x = mono_in(noise(3, 4096));
    let y = run(&mut empty, &x, &[]);
    println!("nothing loaded: the output is the input: {}", y == x);
    assert_eq!(y, x);

    let mut i = opened(&lib, &state_blob(&taps(&[(0, 1.0)], 512), &[]), SR);
    let y = run(&mut i, &mono_in(impulse(4096)), &[]);
    println!(
        "a tap at 0: latency {}, first sample out {:.6}, the loudest at {:?}",
        i.latency(),
        y[0][0],
        loudest(&y[0])
    );
    assert_eq!(i.latency(), 0);
    assert_eq!(loudest(&y[0]).0, 0);
    assert!(y[0][0] > 0.05);
}

#[test]
fn ir_player_delays_by_a_tap_and_combs_with_two() {
    let lib = rust_bundle();
    // Tests_Ir: 480 samples in, to within the tone controls' own group delay.
    let mut i = opened(
        &lib,
        &state_blob(&taps(&[(480, 1.0)], 2048), &[("mix", 1.0)]),
        SR,
    );
    let y = run(&mut i, &mono_in(impulse(2048)), &[]);
    let (at, v) = loudest(&y[0]);
    println!("a tap at 480: the loudest out at {at} ({v:.4})");
    assert!(at.abs_diff(480) <= 3);

    // Two taps 48 samples apart cancel at 500 Hz and add at 1 kHz.
    let comb = state_blob(&taps(&[(0, 0.5), (48, 0.5)], 1024), &[]);
    let play = |hz: f64| {
        let mut i = opened(&lib, &comb, SR);
        amplitude_at(
            &run(&mut i, &mono_in(sine(hz, SR, 24_000)), &[])[0],
            hz,
            8000,
        )
    };
    let (at_null, at_peak) = (play(500.0), play(1000.0));
    println!("two taps 48 apart: {at_null:.5} at 500 Hz, {at_peak:.5} at 1 kHz");
    assert!(at_peak > at_null * 8.0);
}

#[test]
fn ir_player_decays_as_its_response_does_and_then_stops() {
    let lib = rust_bundle();
    let f = fixtures::named("room-stereo-48k-24bit.wav");
    let imp = load_file(&f.path(), SR).unwrap();
    let mut i = opened(&lib, &state_blob(&imp, &[("lowcut", 20.0)]), SR);
    let y = run(&mut i, &mono_in(impulse(48_000)), &[]);
    // The left channel's 60 dB in 0.4 s: 15 dB per 100 ms, measured over 50 to 200 ms.
    let level = |c: &[f32], ms: usize| {
        let at = ms * 48;
        let e: f64 = c[at..at + 480].iter().map(|v| f64::from(*v).powi(2)).sum();
        10.0 * (e / 480.0).log10()
    };
    for (c, rt60) in [(0usize, 0.4f64), (1, 0.3)] {
        let slope = (level(&y[c], 200) - level(&y[c], 50)) / 1.5;
        let want = -6.0 / rt60;
        println!("channel {c}: {slope:.2} dB per 100 ms (the file's {want:.2})");
        assert!((slope - want).abs() < 1.0);
    }
    // Past the response's 250 ms and the low cut's ring, nothing.
    let after = peak(&[y[0][24_000..].to_vec(), y[1][24_000..].to_vec()]);
    println!("from 500 ms on: peak {after:.2e}");
    assert!(after < 1e-6);
}

#[test]
fn ir_player_trims_while_it_plays_and_takes_a_new_state_without_allocating() {
    let lib = rust_bundle();
    let before = lib.rt_violations();
    // Tests_Ir: LENGTH throws the tail away, a tap at 0 and one at 900, LENGTH to 10 ms (480
    // samples) while playing. The C++ rebuilds on the message thread, through an async update;
    // here the audio thread rewrites it a bounded amount per block.
    let two = taps(&[(0, 1.0), (900, 1.0)], 2048);
    let mut i = opened(&lib, &state_blob(&two, &[]), SR);
    let energy_after = |x: &[f32], from: usize| -> f64 {
        x[from..]
            .iter()
            .map(|v| f64::from(*v).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let whole = run(&mut i, &mono_in(impulse(2048)), &[]);
    let length = id_of(&i, "length");
    run(&mut i, &mono_in(vec![0.0; 4 * B]), &[(100, length, 10.0)]);
    let cropped = run(&mut i, &mono_in(impulse(2048)), &[]);
    let (w, c) = (energy_after(&whole[0], 800), energy_after(&cropped[0], 800));
    println!("past 800 samples: {w:.4} with the whole response, {c:.4} with LENGTH at 10 ms");
    assert!(w > c * 8.0);

    // START moved while playing: the tap at 900 moves to 900 - 5 ms. Two windows asked in one
    // block: the second waits for the first, and for its steps on the old set to end (4096
    // samples) before it is written.
    let start = id_of(&i, "start");
    run(
        &mut i,
        &mono_in(vec![0.0; 24 * B]),
        &[(7, length, 4000.0), (9, start, 5.0)],
    );
    let moved = run(&mut i, &mono_in(impulse(2048)), &[]);
    println!("START at 5 ms: the loudest at {:?}", loudest(&moved[0]));
    assert!(loudest(&moved[0]).0.abs_diff(900 - 240) <= 3);

    // A state loaded while playing replaces the response at the next block.
    assert!(i.load_state(&state_blob(&taps(&[(300, 1.0)], 2048), &[("start", 0.0)])));
    let replaced = run(&mut i, &mono_in(impulse(2048)), &[]);
    println!(
        "a state loaded while active: the loudest at {:?}",
        loudest(&replaced[0])
    );
    assert!(loudest(&replaced[0]).0.abs_diff(300) <= 3);
    let after = lib.rt_violations();
    println!("allocations inside process: before {before:?}, after {after:?}");
    assert_eq!(before, after);
}

#[test]
fn ir_player_resamples_a_response_stored_at_another_rate() {
    // The person's deviation: the C++ plays a 44.1 kHz response unconverted at 48 kHz; this one
    // moves it, so a tap 10 ms in (441 samples) is heard 10 ms in (480).
    let lib = rust_bundle();
    let mut imp = taps(&[(441, 1.0)], 2048);
    imp.rate = 44_100.0;
    let mut i = opened(&lib, &state_blob(&imp, &[]), SR);
    let y = run(&mut i, &mono_in(impulse(4096)), &[]);
    println!(
        "a tap at 441 stored at 44.1 kHz, played at 48: the loudest at {:?}",
        loudest(&y[0])
    );
    assert!(loudest(&y[0]).0.abs_diff(480) <= 3);

    // A file at 8 kHz, five seconds long: four seconds of it, at 48 kHz.
    let hall = load_file(&fixtures::named("hall-mono-8k-8bit.wav").path(), SR).unwrap();
    println!(
        "the 5 s hall at 8 kHz loads as {} frames at {} Hz",
        hall.frames(),
        hall.rate
    );
    assert_eq!((hall.frames(), hall.rate), (192_000, SR));
    let plate_path = fixtures::named("plate-mono-44k1-float.wav").path();
    let plate = load_file(&plate_path, SR).unwrap();
    let stored = read(&plate_path, f64::INFINITY).unwrap();
    assert_eq!(stored.rate, 44_100.0);
    assert_eq!(
        plate.frames(),
        frames_at(stored.channels[0].len(), stored.rate, SR)
    );
    assert_eq!(
        plate.channels[0],
        resample(&stored.channels[0], stored.rate / SR, plate.frames())
    );
}

#[test]
fn ir_player_carries_its_response_in_its_state_and_cuts_the_low_end() {
    let lib = rust_bundle();
    // Tests_Ir, "the one that matters": the samples survive a save and a load, sample for sample,
    // and the restored device makes the same sound.
    let room: Vec<f32> = noise(17, 1024)
        .iter()
        .enumerate()
        .map(|(i, v)| {
            if i < 400 {
                v * 0.5 * (-(i as f32) / 120.0).exp()
            } else {
                0.0
            }
        })
        .collect();
    let imp = Impulse {
        channels: vec![room],
        rate: SR,
        name: "a room".into(),
    };
    let mut original = opened(&lib, &state_blob(&imp, &[]), SR);
    let blob = original.save_state();
    let mut restored = opened(&lib, &blob, SR);
    let back = zonus_device_sdk::State::from_bytes(&restored.save_state()).unwrap();
    let back = Impulse::from_state(&back).unwrap();
    println!(
        "{} samples, named {:?}, in {} bytes of state",
        back.frames(),
        back.name,
        blob.len()
    );
    assert_eq!(back, imp);
    let x = mono_in(impulse(1024));
    assert_eq!(run(&mut original, &x, &[]), run(&mut restored, &x, &[]));

    // LOW CUT at 500 Hz through a wire of a response.
    let wire = state_blob(&taps(&[(0, 1.0)], 512), &[("lowcut", 500.0)]);
    let level = |hz: f64| {
        let mut i = opened(&lib, &wire, SR);
        amplitude_at(
            &run(&mut i, &mono_in(sine(hz, SR, 24_000)), &[])[0],
            hz,
            8000,
        )
    };
    let (low, mid) = (level(80.0), level(2000.0));
    println!("LOW CUT 500 Hz: {low:.4} at 80 Hz, {mid:.4} at 2 kHz");
    assert!(mid > low * 4.0);
    assert!(
        lib.plugin_ids()
            .contains(&zonus_device_sdk::plugin_id("irplayer"))
    );
    assert_eq!(zonus_devices::irplayer::DEF.name, "IR Player");
}
