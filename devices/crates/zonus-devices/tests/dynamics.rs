//! The compressor and the gate family: the C++ `Tests_Compressor.cpp` and `Tests_GateFamily.cpp`
//! ported (the gain computer, the detector's high pass and LISTEN, the external sidechain, the
//! reported gain reduction; each law's level), and the class B criteria of wave 2b against the
//! frozen C++ devices: the static curve and the step response.

use zonus_device_testkit::{Input, Instance, Library};
use zonus_devices::compressor::transfer_db;

use crate::bundles::rust_bundle;
use crate::null::{BLOCK, RATE};

fn make(lib: &Library, patch: &[(&str, f64)]) -> Instance {
    make_device(lib, "compressor", patch)
}

pub(crate) fn make_device(lib: &Library, device: &str, patch: &[(&str, f64)]) -> Instance {
    let mut i = lib.create(&zonus_device_sdk::plugin_id(device)).unwrap();
    i.activate(RATE, BLOCK as u32);
    let ids: std::collections::HashMap<String, u32> = i
        .params()
        .into_iter()
        .map(|p| (p.key.unwrap(), p.id))
        .collect();
    let v: Vec<(u32, f64)> = patch.iter().map(|(k, x)| (ids[*k], *x)).collect();
    i.set_values(&v);
    i
}

/// `main` (both channels) and `side` (both sidechain channels) through `c`; the left channel.
pub(crate) fn run(c: &mut Instance, main: &[f32], side: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(main.len());
    for (m, s) in main.chunks(BLOCK).zip(side.chunks(BLOCK)) {
        let sc = vec![vec![s.to_vec(), s.to_vec()]];
        let o = c.run(&Input {
            main: &[m.to_vec(), m.to_vec()],
            sidechains: &sc,
            params: &[],
            notes: &[],
            midi: &[],
        });
        out.extend_from_slice(&o.main[0]);
    }
    out
}

pub(crate) fn sine(hz: f64, amp: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / RATE).sin()) as f32)
        .collect()
}

pub(crate) fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn compressor_gain_computer_is_the_cpp_curve() {
    let hard = |i, t, r, m| transfer_db(i, t, r, m, 0.0);
    assert!(
        close(hard(-40.0, -18.0, 4.0, 0.0), -40.0),
        "below threshold passes"
    );
    assert!(close(hard(-18.0, -18.0, 4.0, 0.0), -18.0));
    assert!(
        close(hard(-12.0, -18.0, 4.0, 0.0), -16.5),
        "4:1 divides the excess by four"
    );
    assert!(close(hard(0.0, -18.0, 4.0, 0.0), -13.5));
    assert!(
        close(hard(-6.0, -24.0, 1.0, 0.0), -6.0),
        "1:1 leaves it alone"
    );
    assert!(
        close(hard(-40.0, -18.0, 4.0, 6.0), -34.0) && close(hard(-12.0, -18.0, 4.0, 6.0), -10.5)
    );
    assert!(close(hard(-6.0, -24.0, 0.0, 0.0), -6.0) && close(hard(-6.0, -24.0, -4.0, 0.0), -6.0));
    let (t, r, w) = (-18.0, 4.0, 12.0);
    assert!(
        close(transfer_db(-30.0, t, r, 0.0, w), -30.0)
            && close(transfer_db(-24.0, t, r, 0.0, w), -24.0)
    );
    assert!(close(
        transfer_db(-6.0, t, r, 0.0, w),
        hard(-6.0, t, r, 0.0)
    ));
    let soft = transfer_db(t, t, r, 0.0, w);
    println!("a 12 dB knee at the threshold: {soft:.3} dB");
    assert!(
        soft < t - 0.05 && soft > t - 2.0,
        "a soft knee pulls down gently at the threshold"
    );
    let (mut prev, mut jump) = (f32::MIN, 0.0f32);
    for k in 0..=600 {
        let x = -60.0 + k as f32 * 0.1;
        let y = transfer_db(x, t, r, 0.0, w);
        assert!(y >= prev, "monotonic");
        if prev > f32::MIN {
            jump = jump.max(y - prev);
        }
        prev = y;
    }
    assert!(jump < 0.11, "no step at either knee edge: {jump}");
}

#[test]
fn compressor_detector_high_pass_and_listen_and_the_external_sidechain() {
    let lib = rust_bundle();
    let n = 4096 * 8;
    let silent = vec![0.0f32; n];
    let compressed = |hz: f64, sc: f64, listen: bool| {
        let mut c = make(
            &lib,
            &[
                ("threshold", -30.0),
                ("ratio", 8.0),
                ("attack", 1.0),
                ("release", 40.0),
                ("makeup", 0.0),
                ("knee", 0.0),
                ("scfreq", sc),
                ("sclisten", if listen { 1.0 } else { 0.0 }),
            ],
        );
        let out = run(&mut c, &sine(hz, 0.6, n), &silent);
        rms(&out[n - 4096..])
    };
    let (bass, bass_hp) = (
        compressed(50.0, 20.0, false),
        compressed(50.0, 500.0, false),
    );
    let (high, high_hp) = (
        compressed(2000.0, 20.0, false),
        compressed(2000.0, 500.0, false),
    );
    let (listen, listen_hp) = (compressed(50.0, 20.0, true), compressed(50.0, 500.0, true));
    println!(
        "50 Hz: {bass:.3} -> {bass_hp:.3} with a 500 Hz detector high pass; 2 kHz {high:.3} / {high_hp:.3}; listen {listen:.3} / {listen_hp:.4}"
    );
    assert!(bass_hp > bass * 1.5, "the bass stops triggering it");
    assert!((high_hp - high).abs() < 0.02, "above the cutoff as before");
    assert!(
        (listen - 0.6 * 0.707).abs() < 0.02,
        "listen with no filter is the input"
    );
    assert!(
        listen_hp < listen * 0.1,
        "listen with the filter: the bass is gone"
    );

    let ext = |external: bool, amp: f64| {
        let mut c = make(
            &lib,
            &[
                ("threshold", -30.0),
                ("ratio", 10.0),
                ("attack", 1.0),
                ("release", 60.0),
                ("makeup", 0.0),
                ("knee", 0.0),
                ("scext", if external { 1.0 } else { 0.0 }),
            ],
        );
        let frames = 2048 * 10;
        let out = run(
            &mut c,
            &sine(440.0, 0.02, frames),
            &sine(110.0, amp, frames),
        );
        rms(&out[frames - 2048..])
    };
    let (internal, loud, none) = (ext(false, 0.9), ext(true, 0.9), ext(true, 0.0));
    println!(
        "quiet signal: internal {internal:.4}, external loud {loud:.4}, external silent {none:.4}"
    );
    assert!(internal > 0.013 && loud < internal * 0.5 && (none - internal).abs() < 0.002);
}

#[test]
fn compressor_reports_the_reduction_it_applied_and_lets_go_in_silence() {
    let lib = rust_bundle();
    let mut c = make(&lib, &[]);
    let loud = sine(1000.0, 0.9, 4096 * 4);
    run(&mut c, &loud, &vec![0.0; loud.len()]);
    let gr = c.gain_reduction_db().unwrap();
    run(&mut c, &vec![0.0; 4096 * 40], &vec![0.0; 4096 * 40]);
    let after = c.gain_reduction_db().unwrap();
    println!("gain reduction on a loud tone {gr:.2} dB, after silence {after:.4} dB");
    assert!(gr < -1.0 && after > -0.01);
}

/// Every factory preset's settings, as (name, values).
pub(crate) fn presets(device: &str) -> Vec<(String, Vec<(String, f64)>)> {
    let i = make_device(&rust_bundle(), device, &[]);
    i.factory_presets()
        .into_iter()
        .map(|p| (p.name, p.values))
        .collect()
}

/// The gain a gate-family device applies to a steady 300 Hz tone of `amp`, settled.
fn applied(device: &str, patch: &[(&str, f64)], amp: f64) -> f64 {
    let mut d = make_device(&rust_bundle(), device, patch);
    let n = (0.8 * RATE) as usize;
    let out = run(&mut d, &sine(300.0, amp, n), &vec![0.0; n]);
    rms(&out[n / 2..]) / (amp * std::f64::consts::FRAC_1_SQRT_2)
}

fn common(thr: f64, range: f64) -> Vec<(&'static str, f64)> {
    vec![
        ("threshold", thr),
        ("range", range),
        ("attack", 0.5),
        ("release", 30.0),
        ("hold", 0.0),
        ("hyst", 0.0),
        ("scext", 0.0),
        ("sclisten", 0.0),
        ("scfreq", 20.0),
    ]
}

#[test]
fn gate_family_laws_apply_the_gains_they_say() {
    let (loud, quiet) = (0.5, 0.005);
    let with = |mut v: Vec<(&'static str, f64)>, k, x| {
        v.push((k, x));
        v
    };
    let g = [
        applied("gate", &common(-30.0, -60.0), loud),
        applied("gate", &common(-30.0, -60.0), quiet),
        applied("gate", &common(-30.0, -12.0), quiet),
        applied("ducker", &common(-30.0, -12.0), loud),
        applied("ducker", &common(-30.0, -12.0), quiet),
        applied("expander", &with(common(-30.0, -60.0), "ratio", 2.0), quiet),
        applied("expander", &with(common(-30.0, -60.0), "ratio", 2.0), loud),
        applied("expander", &with(common(-10.0, -60.0), "ratio", 1.0), quiet),
        applied(
            "expander",
            &with(common(-30.0, -10.0), "ratio", 20.0),
            quiet,
        ),
    ];
    println!(
        "gate: loud {:.3}, quiet {:.4}, quiet at a -12 dB range {:.3}; ducker: loud {:.3}, quiet {:.3}; expander 2:1: quiet {:.1} dB, loud {:.3}; 1:1 quiet {:.3}; 20:1 floored at -10 dB {:.3}",
        g[0],
        g[1],
        g[2],
        g[3],
        g[4],
        20.0 * g[5].log10(),
        g[6],
        g[7],
        g[8]
    );
    assert!(g[0] > 0.9 && g[1] < 0.01 && g[2] > 0.15 && g[2] < 0.35);
    assert!(
        g[3] > 0.15 && g[3] < 0.35 && g[4] > 0.9,
        "the ducker is the gate inverted"
    );
    assert!((20.0 * g[5].log10() - -16.0).abs() < 2.0 && g[6] > 0.9);
    assert!(g[7] > 0.9 && g[8] > 0.2 && g[8] < 0.45);
    let keys = |d: &zonus_device_sdk::DeviceDef| d.params.iter().map(|p| p.key).collect::<Vec<_>>();
    assert!(!keys(&zonus_devices::gate::GATE_DEF).contains(&"ratio"));
    assert!(keys(&zonus_devices::gate::EXPANDER_DEF).contains(&"ratio"));
    for d in [
        &zonus_devices::gate::GATE_DEF,
        &zonus_devices::gate::DUCKER_DEF,
        &zonus_devices::gate::EXPANDER_DEF,
    ] {
        assert_eq!(d.sidechains, ["Sidechain"]);
        assert!(!presets(d.id).is_empty());
    }
}
