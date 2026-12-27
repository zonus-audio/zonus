//! The rotary's own behaviour: the rotor ramps against their closed form (the block the device
//! runs, `zonus-fx::rotary`, whose rates the editor shows), and `Tests_Rotary.cpp` ported, the
//! rates read from the block as the C++ test reads them from the device and the audio played
//! through the Rust bundle. Every assertion prints the numbers it compares.

use zonus_fx::rotary::{DRUM_HZ, HORN_HZ, Rotary, Settings};

use crate::bundles::rust_bundle;
use crate::rotary::make;

const SR: f64 = 48_000.0;
const SLOW: usize = 1;
const FAST: usize = 2;

fn settings(speed: usize) -> Settings {
    Settings {
        speed,
        horn_ramp: 1.0,
        drum_ramp: 4.0,
        crossover_hz: 800.0,
        doppler: 0.8,
        balance: 0.0,
        width: 0.7,
        mix: 1.0,
        dry_coeff: 0.0,
    }
}

/// `seconds` of silence through the block (the rotors turn regardless).
fn idle(r: &mut Rotary, s: &Settings, seconds: f64) {
    for _ in 0..(seconds * SR) as usize {
        r.process_frame(&mut [0.0; 2], s);
    }
}

fn block_at(speed: usize) -> Rotary {
    let mut r = Rotary::default();
    r.prepare(SR, speed);
    r
}

// --- the ramps against their closed form --------------------------------------------------------

#[test]
fn the_ramps_are_the_exponential_approach_whose_time_constant_is_the_control() {
    for tau in [0.05f64, 1.0, 4.0, 6.0, 12.0] {
        let c = f64::from((-1.0 / (tau * SR)).exp() as f32);
        let effective = -1.0 / (c.ln() * SR);
        // Half a float's step below 1 (2^-25) against the coefficient's distance from 1, 1 / (tau
        // sr): the longer the ramp, the less exactly a float says it (1.7 % at 12 s), in the C++
        // as here.
        let bound = tau * SR / f64::from(1u32 << 25);
        println!(
            "ramp {tau} s: the float coefficient's time constant {effective:.5} s ({:+.3} %, at most {:.3} %)",
            (effective / tau - 1.0) * 100.0,
            bound * 100.0
        );
        assert!((effective / tau - 1.0).abs() <= bound * 1.01);
    }
    // Each step rounds the rate to a float, and a step smaller than half the rate's last bit does
    // not move it: the ramp stops short of its target by up to half that bit times tau sr (0.011
    // Hz for the horn at 1 s, 0.046 for the drum at 4 s), in the C++ as here. So the closed form
    // is held to that much, and the stall is what Tests_Rotary's "within 0.05 Hz" allows.
    let stall = |a: f32, b: f32, tau: f64| {
        let top = a.abs().max(b.abs());
        0.5 * f64::from(f32::from_bits(top.to_bits() + 1) - top) * tau * SR
    };
    let mut worst = 0.0f64;
    for (from, to, horn_tau, drum_tau) in [
        (SLOW, FAST, 1.0, 4.0),
        (FAST, SLOW, 1.0, 4.0),
        (FAST, 0, 0.25, 1.0),
        (0, FAST, 6.0, 12.0),
    ] {
        let mut r = block_at(from);
        let s = Settings {
            horn_ramp: horn_tau as f32,
            drum_ramp: drum_tau as f32,
            ..settings(to)
        };
        let mut n = 0usize;
        for t in [0.1, 0.5, 1.0, 2.0, 4.0, 8.0] {
            while (n as f64) < t * SR {
                r.process_frame(&mut [0.0; 2], &s);
                n += 1;
            }
            // The closed form with the step the C++ takes: its coefficient `exp (-1 / (tau sr))`
            // rounded to a float, which is the time constant the ramp really has.
            let at = |start: f32, target: f32, tau: f64| {
                let c = f64::from((-1.0 / (tau * SR)).exp() as f32);
                f64::from(target) + f64::from(start - target) * c.powf(n as f64)
            };
            let horn = at(HORN_HZ[from], HORN_HZ[to], horn_tau);
            let drum = at(DRUM_HZ[from], DRUM_HZ[to], drum_tau);
            let (sh, sd) = (
                stall(HORN_HZ[from], HORN_HZ[to], horn_tau),
                stall(DRUM_HZ[from], DRUM_HZ[to], drum_tau),
            );
            let (dh, dd) = (
                (f64::from(r.horn_rate_hz()) - horn).abs(),
                (f64::from(r.drum_rate_hz()) - drum).abs(),
            );
            println!(
                "speed {from} -> {to}, ramps {horn_tau} / {drum_tau} s, {t} s: horn {:.5} Hz \
                 (closed form {horn:.5}, off {dh:.1e}, allowed {sh:.1e}), drum {:.5} Hz \
                 (closed form {drum:.5}, off {dd:.1e}, allowed {sd:.1e})",
                r.horn_rate_hz(),
                r.drum_rate_hz()
            );
            worst = worst.max(dh / sh).max(dd / sd);
        }
    }
    println!("the ramps off their closed form by {worst:.3} of the rounding's allowance at worst");
    assert!(worst <= 1.0, "{worst}");
}

#[test]
fn the_rotors_turn_at_their_rate_and_start_half_a_turn_apart() {
    let mut r = block_at(SLOW);
    let s = settings(SLOW);
    println!(
        "at the start: horn {} turns, drum {} turns",
        r.horn_angle(),
        r.drum_angle()
    );
    assert_eq!((r.horn_angle(), r.drum_angle()), (0.0, 0.5));
    idle(&mut r, &s, 0.5);
    // At a steady slow speed the horn makes 0.8 turns a second and the drum 0.65.
    let (h, d) = (r.horn_angle(), r.drum_angle());
    println!("after 0.5 s slow: horn {h} turns (want 0.4), drum {d} turns (want 0.825)");
    assert!((h - 0.4).abs() < 1.0e-4 && (d - 0.825).abs() < 1.0e-4);
}

// --- Tests_Rotary.cpp ---------------------------------------------------------------------------

#[test]
fn the_two_rotors_are_not_the_same_rotor() {
    let mut r = block_at(SLOW);
    idle(&mut r, &settings(FAST), 30.0);
    let (h, d) = (r.horn_rate_hz(), r.drum_rate_hz());
    println!(
        "after 30 s fast: horn {h} Hz (want {}), drum {d} Hz (want {})",
        HORN_HZ[2], DRUM_HZ[2]
    );
    assert!(
        (h - HORN_HZ[2]).abs() < 0.05,
        "the horn reaches its fast speed"
    );
    assert!(
        (d - DRUM_HZ[2]).abs() < 0.05,
        "and the drum its own, which is slower"
    );
    assert!(h > d + 0.5, "two rotors at different speeds");
}

fn progress(rate: f32, slow: f32, fast: f32) -> f32 {
    (rate - slow) / (fast - slow)
}

#[test]
fn flipping_the_speed_is_a_ramp_and_the_horn_wins() {
    let mut r = block_at(SLOW);
    idle(&mut r, &settings(SLOW), 8.0);
    println!("settled slow: horn {} Hz", r.horn_rate_hz());
    assert!((r.horn_rate_hz() - HORN_HZ[1]).abs() < 0.05);
    idle(&mut r, &settings(FAST), 1.2);
    let hp = progress(r.horn_rate_hz(), HORN_HZ[1], HORN_HZ[2]);
    let dp = progress(r.drum_rate_hz(), DRUM_HZ[1], DRUM_HZ[2]);
    println!("1.2 s after the switch: horn {hp:.3} of the way, drum {dp:.3}");
    assert!(hp > 0.6, "the horn most of the way up");
    assert!(dp < 0.4, "the drum still gathering itself");
    assert!(hp > dp + 0.25, "the horn well before the drum");
    idle(&mut r, &settings(FAST), 20.0);
    println!("20 s later: drum {} Hz", r.drum_rate_hz());
    assert!((r.drum_rate_hz() - DRUM_HZ[2]).abs() < 0.05);
}

#[test]
fn the_ramp_times_are_controls() {
    let (mut slow, mut fast) = (block_at(SLOW), block_at(SLOW));
    let with = |speed, horn: f32| Settings {
        horn_ramp: horn,
        ..settings(speed)
    };
    idle(&mut slow, &with(SLOW, 4.0), 6.0);
    idle(&mut fast, &with(SLOW, 0.1), 6.0);
    idle(&mut slow, &with(FAST, 4.0), 0.5);
    idle(&mut fast, &with(FAST, 0.1), 0.5);
    let (s, f) = (slow.horn_rate_hz(), fast.horn_rate_hz());
    println!("0.5 s after the switch: a 4 s ramp at {s} Hz, a 0.1 s ramp at {f} Hz");
    assert!(f > s + 1.0);
}

#[test]
fn stop_stops_and_a_stopped_rotor_stays_put() {
    let mut r = block_at(SLOW);
    idle(&mut r, &settings(FAST), 8.0);
    idle(&mut r, &settings(0), 30.0);
    let (h, d) = (r.horn_rate_hz(), r.drum_rate_hz());
    println!("after 30 s stopped: horn {h} Hz, drum {d} Hz");
    assert!(h < 0.05 && d < 0.05);
    let parked = r.horn_angle();
    idle(&mut r, &settings(0), 1.0);
    println!(
        "a second later the horn is at {} (parked at {parked})",
        r.horn_angle()
    );
    assert!((r.horn_angle() - parked).abs() < 1.0e-4);
}

/// A tone through the Rust bundle's device, after `settle` seconds of silence: the left channel.
fn tone(patch: &[(&str, f64)], settle: f64, seconds: f64, hz: f64) -> Vec<Vec<f32>> {
    let lib = rust_bundle();
    let block = 256;
    let mut i = make(&lib, block, patch);
    let silence = vec![vec![0.0f32; block]; 2];
    for _ in 0..(settle * SR) as usize / block {
        i.process(&silence, &[]);
    }
    let total = (seconds * SR) as usize;
    let mut out = vec![Vec::with_capacity(total), Vec::with_capacity(total)];
    for at in (0..total).step_by(block) {
        let x: Vec<f32> = (at..(at + block).min(total))
            .map(|n| (0.5 * (std::f64::consts::TAU * hz * n as f64 / SR).sin()) as f32)
            .collect();
        let y = i.process(&[x.clone(), x], &[]);
        out[0].extend_from_slice(&y[0]);
        out[1].extend_from_slice(&y[1]);
    }
    out
}

fn base(speed: f64, doppler: f64, width: f64) -> Vec<(&'static str, f64)> {
    vec![
        ("speed", speed),
        ("hornaccel", 1.0),
        ("drumaccel", 4.0),
        ("xover", 800.0),
        ("depth", doppler),
        ("balance", 0.0),
        ("width", width),
        ("mix", 1.0),
    ]
}

/// The spread of the instantaneous frequency from zero crossings in 1024-frame windows, Hz.
fn pitch_spread(x: &[f32]) -> (f32, f32) {
    let rates: Vec<f32> = x
        .chunks_exact(1024)
        .map(|w| {
            let crossings = w
                .windows(2)
                .filter(|p| (p[0] <= 0.0) != (p[1] <= 0.0))
                .count();
            crossings as f32 * 0.5 * SR as f32 / 1024.0
        })
        .collect();
    let inner = &rates[2..rates.len() - 2];
    (
        inner.iter().copied().fold(f32::INFINITY, f32::min),
        inner.iter().copied().fold(0.0, f32::max),
    )
}

#[test]
fn there_is_real_doppler_pitch_and_not_only_level() {
    let (lo, hi) = pitch_spread(&tone(&base(2.0, 1.0, 0.7), 6.0, 1.0, 2000.0)[0]);
    println!("2 kHz at Doppler 1: {lo:.0}..{hi:.0} Hz");
    assert!(
        hi - lo > 20.0,
        "the pitch rises and falls with the rotation"
    );
    let (flo, fhi) = pitch_spread(&tone(&base(2.0, 0.0, 0.7), 6.0, 1.0, 2000.0)[0]);
    println!("2 kHz at Doppler 0: {flo:.0}..{fhi:.0} Hz");
    assert!(fhi - flo < 8.0, "at Doppler 0 only the level moves");
}

fn rms_of_second_half(x: &[f32]) -> f32 {
    let h = &x[x.len() / 2..];
    (h.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / h.len() as f64).sqrt() as f32
}

#[test]
fn the_crossover_really_splits_the_two_rotors() {
    let with_balance = |b: f64| {
        let mut p = base(1.0, 0.8, 0.7);
        p.push(("balance", b));
        p
    };
    let horn = rms_of_second_half(&tone(&with_balance(1.0), 0.0, 0.6, 120.0)[0]);
    let drum = rms_of_second_half(&tone(&with_balance(-1.0), 0.0, 0.6, 120.0)[0]);
    println!("120 Hz through the horn alone {horn}, the drum alone {drum}");
    assert!(
        drum > horn * 4.0,
        "a tone below the crossover is the drum's"
    );
}

#[test]
fn mic_width_is_what_makes_it_stereo() {
    let side = |x: &[Vec<f32>]| {
        let n = x[0].len();
        let s: f64 = (n / 2..n)
            .map(|i| f64::from(0.5 * (x[0][i] - x[1][i])).powi(2))
            .sum();
        (s / (n - n / 2) as f64).sqrt() as f32
    };
    let mono = side(&tone(&base(2.0, 0.8, 0.0), 6.0, 1.0, 2000.0));
    let wide = side(&tone(&base(2.0, 0.8, 1.0), 6.0, 1.0, 2000.0));
    println!("side level: width 0 {mono:e}, width 1 {wide}");
    assert!(mono < 1.0e-5, "at width 0 both microphones hear the same");
    assert!(wide > 0.02, "wide open they hear opposite sides");
}

#[test]
fn mix_zero_is_a_bypass() {
    let mut p = base(2.0, 0.8, 0.7);
    p.push(("mix", 0.0));
    let out = tone(&p, 0.0, 0.2, 440.0);
    let worst = out[0]
        .iter()
        .enumerate()
        .map(|(n, y)| {
            (y - (0.5 * (std::f64::consts::TAU * 440.0 * n as f64 / SR).sin()) as f32).abs()
        })
        .fold(0.0f32, f32::max);
    println!("mix 0: within {worst:e} of the input");
    assert!(worst <= 1.0e-5);
}

#[test]
fn four_seconds_of_noise_at_full_depth_stay_bounded() {
    let lib = rust_bundle();
    let mut i = make(&lib, 256, &base(2.0, 1.0, 1.0));
    let x = zonus_device_testkit::null::noise(3, (4.0 * SR) as usize);
    let mut worst = 0.0f32;
    for c in x.chunks(256) {
        let v: Vec<f32> = c.iter().map(|s| s * 0.4).collect();
        let y = i.process(&[v.clone(), v], &[]);
        worst = y.iter().flatten().fold(worst, |m, s| m.max(s.abs()));
    }
    println!("peak over four seconds: {worst}");
    assert!(worst < 4.0 && worst.is_finite());
}

#[test]
fn the_rotary_is_in_the_registry_with_its_bank() {
    let lib = rust_bundle();
    let i = lib.create(&zonus_device_sdk::plugin_id("rotary")).unwrap();
    let presets = i.factory_presets();
    println!("{} factory presets", presets.len());
    assert_eq!(presets.len(), 10);
}
