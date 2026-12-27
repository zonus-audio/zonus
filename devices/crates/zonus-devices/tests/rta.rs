//! Wave 2f: the realtime analyser's C++ tests (`Tests_Rta.cpp`). The audio passes through
//! bit-identical to the frozen C++ in every null case (`port.rs`). A test instance has no metering,
//! so the tap is held through the parts the device runs: `Source::reduce`, `Tap` and `read_tap`,
//! and the spectrum through `zonus-device-ui::spectrum`, the editor's analyser. Not ported: "with no
//! editor open the tap stays empty" — a Rust device cannot tell whether an editor watches, so it
//! writes the tap always.

use std::cell::RefCell;

use zonus_device_testkit::Input;
use zonus_device_ui::spectrum::{Analyser, FFT_SIZE};
use zonus_devices::rta::{
    self, HI_HZ, LO_HZ, Source, TAP_SLOTS, Tap, band_edges, num_bands, read_tap,
};

use crate::null::{open, rust_bundle};

const SR: f64 = 48_000.0;

fn sine(hz: f64, amp: f32, i: usize) -> f32 {
    amp * (std::f64::consts::TAU * hz * i as f64 / SR).sin() as f32
}

/// `left` and `right` (as functions of the sample index) through a tap reduced to `source`, for
/// `seconds`; the slots it wrote.
fn tapped(
    source: Source,
    seconds: f64,
    left: impl Fn(usize) -> f32,
    right: impl Fn(usize) -> f32,
) -> Vec<f32> {
    let slots = RefCell::new(vec![0.0f32; 1 + TAP_SLOTS]);
    let mut tap = Tap::default();
    let total = (seconds * SR) as usize;
    for start in (0..total).step_by(256) {
        for i in start..(start + 256).min(total) {
            tap.push_one(source.reduce(left(i), right(i)), |s, v| {
                slots.borrow_mut()[s] = v
            });
        }
        tap.publish(|s, v| slots.borrow_mut()[s] = v);
    }
    slots.into_inner()
}

fn analysed(slots: &[f32]) -> Analyser {
    let mut recent = vec![0.0; FFT_SIZE];
    read_tap(|s| slots[s], &mut recent);
    let mut a = Analyser::new();
    for _ in 0..8 {
        a.update(&recent);
    }
    a
}

fn defaults() -> Vec<f64> {
    rta::DEF.params.iter().map(|p| p.default).collect()
}

#[test]
fn the_analyser_does_not_touch_the_audio() {
    let mut d = open(&rust_bundle(), "rta");
    let mut worst = 0.0f32;
    let mut seed = 17u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
    };
    for _ in 0..(0.5 * SR) as usize / 256 {
        let l: Vec<f32> = (0..256).map(|_| next()).collect();
        let r: Vec<f32> = (0..256).map(|_| next()).collect();
        let o = d
            .run(&Input {
                main: &[l.clone(), r.clone()],
                sidechains: &[],
                params: &[],
                notes: &[],
                midi: &[],
            })
            .main;
        for (out, sent) in o.iter().zip([&l, &r]) {
            for (a, b) in out.iter().zip(sent.iter()) {
                worst = worst.max((a - b).abs());
            }
        }
    }
    println!("worst difference {worst}");
    assert_eq!(worst, 0.0);
}

#[test]
fn the_bands_are_log_spaced_over_the_range() {
    let p = defaults();
    let n = num_bands(&p);
    let (lo0, _) = band_edges(n, 0);
    let (_, hi_last) = band_edges(n, n - 1);
    let ratios: Vec<f32> = (0..n)
        .map(|b| {
            let (lo, hi) = band_edges(n, b);
            hi / lo
        })
        .collect();
    let even = ratios.iter().all(|r| (r - ratios[0]).abs() <= 0.001);
    println!("{n} bands, {lo0} .. {hi_last} Hz, each x{:.4}", ratios[0]);
    assert_eq!(n, 64);
    assert!((lo0 - LO_HZ).abs() < 0.01 && (hi_last - HI_HZ).abs() < 1.0 && even);
    let mut fine = p.clone();
    fine[rta::BANDS] = 2.0;
    let (flo, fhi) = band_edges(num_bands(&fine), 0);
    println!("128 bands: the first x{:.4}", fhi / flo);
    assert_eq!(num_bands(&fine), 128);
    assert!(fhi / flo < ratios[0]);
}

#[test]
fn a_tone_lands_in_its_band_and_reads_about_right() {
    let slots = tapped(
        Source::Sum,
        0.4,
        |i| sine(1000.0, 0.5, i),
        |i| sine(1000.0, 0.5, i),
    );
    let a = analysed(&slots);
    let n = 64;
    let at = (0..n)
        .find(|&b| {
            let (lo, hi) = band_edges(n, b);
            (lo..hi).contains(&1000.0)
        })
        .unwrap();
    let (lo, hi) = band_edges(n, at);
    let on = a.band_level_db(lo, hi, SR);
    let (alo, ahi) = band_edges(n, at.saturating_sub(12));
    let away = a.band_level_db(alo, ahi, SR);
    println!("band {at}: {on:.1} dB on the tone, {away:.1} dB two octaves down");
    assert!(on > away + 30.0);
    assert!((on + 6.0).abs() < 3.0, "a half-scale sine is about -6 dBFS");
}

#[test]
fn the_source_chooses_the_channel() {
    let loudest = |source| {
        let slots = tapped(source, 0.2, |_| 0.0, |i| sine(1000.0, 0.5, i));
        let mut probe = vec![0.0f32; 256];
        read_tap(|s| slots[s], &mut probe);
        probe.iter().fold(0.0f32, |m, v| m.max(v.abs()))
    };
    let (l, r, s) = (
        loudest(Source::Left),
        loudest(Source::Right),
        loudest(Source::Sum),
    );
    println!("a tone on the right only: left {l}, right {r}, sum {s}");
    assert!(l < 1.0e-6 && r > 0.1 && s > 0.05);
}

#[test]
fn a_band_of_three_partials_reads_louder_than_one() {
    let x = |i| 0.2 * (sine(1000.0, 1.0, i) + sine(1150.0, 1.0, i) + sine(1320.0, 1.0, i));
    let a = analysed(&tapped(Source::Sum, 0.4, x, x));
    let band = a.band_level_db(900.0, 1500.0, SR);
    let one = a.level_db_at(1000.0, SR);
    println!("the band {band:.1} dB, one partial {one:.1} dB");
    assert!(band > one + 2.0);
}

#[test]
fn the_tap_reads_back_oldest_first_across_its_wrap() {
    // More than a ring's worth, so the read crosses the wrap.
    let slots = tapped(
        Source::Left,
        (TAP_SLOTS + 300) as f64 / SR,
        |i| i as f32,
        |_| 0.0,
    );
    let mut out = vec![0.0f32; 512];
    read_tap(|s| slots[s], &mut out);
    let total = TAP_SLOTS + 300;
    println!("the last 512 of {total}: {} .. {}", out[0], out[511]);
    assert!(
        out.iter()
            .enumerate()
            .all(|(k, &v)| v == (total - 512 + k) as f32)
    );
}

#[test]
fn the_registry_makes_one_by_id() {
    let d = open(&rust_bundle(), "rta");
    println!("{}: {} parameters", rta::DEF.name, d.params().len());
    assert_eq!(rta::DEF.name, "Realtime Analyser");
}
