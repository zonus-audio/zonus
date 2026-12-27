//! Wave 2g: `Tests_Cab.cpp` ported (`runCabTests` and `runAmpSpeakerTests`): what follows from the
//! physics rather than from taste. The speaker's impedance peaks where a measured one does, the
//! amplifier's divider lifts it by what an amplifier does, two microphones comb at c / 2d, moving a
//! microphone off the cap loses the top, close up is fat, the drawn curve is the one the audio goes
//! through, the drivers and the microphones differ as their makers say; and the amp's RESONANCE acts
//! only where the speaker is not a resistor. Driven on the processors themselves (`Cab::render`,
//! `Amp::render`, what `process` runs), 48 kHz in blocks of 256, as the C++ tests are.

use zonus_device_sdk::{DeviceDef, Processor};
use zonus_devices::amp::{self, Amp};
use zonus_devices::cab::{self, Cab, Design, response_db, speaker_load};
use zonus_devices::speaker_load::{SpeakerDivider, SpeakerLoad};

const SR: f64 = 48_000.0;
const BLOCK: usize = 256;

/// `def`'s parameters with `settings` over the defaults (a C++ `applyPreset`).
fn values(def: &DeviceDef, settings: &[(&str, f32)]) -> Vec<f64> {
    def.params
        .iter()
        .map(|s| {
            settings
                .iter()
                .find(|(k, _)| *k == s.key)
                .map_or(s.default, |(_, v)| s.sanitise(f64::from(*v)))
        })
        .collect()
}

/// The level a block renderer passes at `hz`, dB, measured rather than computed (the C++
/// `measuredDb`): a sine of `amp` on both channels for `seconds`, the left's second half.
fn measured_db(render: &mut dyn FnMut(&mut [Vec<f32>]), hz: f64, amp: f32, seconds: f64) -> f64 {
    let total = (seconds * SR) as usize;
    let inc = std::f64::consts::TAU * hz / SR;
    let (mut phase, mut sum, mut counted) = (0.0f64, 0.0f64, 0usize);
    let mut at = 0;
    while at < total {
        let mut l = vec![0.0f32; BLOCK];
        for v in &mut l {
            phase += inc;
            *v = amp * phase.sin() as f32;
        }
        let mut chans = vec![l.clone(), l];
        render(&mut chans);
        if at > total / 2 {
            sum += chans[0].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
            counted += BLOCK;
        }
        at += BLOCK;
    }
    let rms = (sum / counted.max(1) as f64).sqrt();
    20.0 * (rms / (f64::from(amp) / 2f64.sqrt())).max(1e-9).log10()
}

/// A cab with `settings`, prepared at 48 kHz.
struct TestCab {
    cab: Cab,
    p: Vec<f64>,
}

impl TestCab {
    fn new(settings: &[(&str, f32)]) -> Self {
        let mut c = Cab::default();
        c.configure(2);
        c.activate(SR, BLOCK as u32);
        Self {
            cab: c,
            p: values(&cab::DEF, settings),
        }
    }

    fn db(&mut self, hz: f64) -> f64 {
        let p = self.p.clone();
        measured_db(&mut |ch| self.cab.render(ch, &p), hz, 0.05, 0.6)
    }

    fn response(&self, hz: f64) -> f64 {
        f64::from(response_db(&self.p, SR, hz))
    }
}

/// One microphone, the second off.
fn one_mic(extra: &[(&'static str, f32)]) -> Vec<(&'static str, f32)> {
    let mut s = vec![("lvl1", 0.0), ("lvl2", -60.0)];
    s.extend_from_slice(extra);
    s
}

// --- runCabTests ---------------------------------------------------------------------------------

#[test]
fn the_speaker_is_not_a_resistor() {
    // A Celestion Seventy 80 reads 101 ohms at its 94 Hz resonance against 5.6 of DC resistance.
    let l = SpeakerLoad {
        re: 5.6,
        fs: 94.0,
        peak: 101.0 / 5.6,
        ..SpeakerLoad::default()
    };
    let (at_res, at_1, at_10, at_5k) = (l.ohms(94.0), l.ohms(1.0), l.ohms(10.0), l.ohms(5000.0));
    println!(
        "{at_res:.1} ohm at resonance; {at_1:.2} at 1 Hz, {at_10:.2} at 10; {at_5k:.1} at 5 kHz"
    );
    assert!(
        (at_res - 101.0).abs() < 2.0,
        "the impedance peaks at the measured value"
    );
    assert!(
        (at_1 - l.re).abs() < 0.3,
        "...falls back to Re far below it"
    );
    assert!(
        at_5k > l.re * 2.0,
        "...and climbs again as the coil's inductance takes over"
    );
}

#[test]
fn the_divider_keeps_the_resonance_lift_to_what_an_amplifier_does() {
    let l = SpeakerLoad::default();
    let mut d = SpeakerDivider::default();
    d.prepare(SR);
    d.set(l, 0.5);
    let lift = d.response_db(l.fs) - d.response_db(700.0);
    let mut tight = SpeakerDivider::default();
    tight.prepare(SR);
    tight.set(l, 1.0);
    let tight_lift = tight.response_db(l.fs) - tight.response_db(700.0);
    println!(
        "resonance lift {lift:.1} dB with a pentode's damping, {tight_lift:.1} dB tightly damped"
    );
    assert!(
        lift > 3.0 && lift < 10.0,
        "not the 25 dB the bare curve suggests"
    );
    assert!(tight_lift < lift - 2.0, "damping factor flattens it");
}

#[test]
fn the_cabinet_has_the_band_a_cabinet_has() {
    // Measured with the microphone well back: up close the proximity effect fills the bottom in.
    let mut c = TestCab::new(&one_mic(&[
        ("res", 85.0),
        ("top", 5000.0),
        ("pos1", 0.25),
        ("dist1", 80.0),
    ]));
    let (mid, low, high) = (c.db(800.0), c.db(45.0), c.db(10_000.0));
    println!(
        "45 Hz {:.1} dB, 10 kHz {:.1} dB, against 800 Hz",
        low - mid,
        high - mid
    );
    assert!(mid - low > 12.0, "it stops below the driver's resonance");
    assert!(mid - high > 24.0, "...and really stops above the top");
}

#[test]
fn moving_the_microphone_off_the_cap_loses_the_top() {
    let top = |pos: f32| {
        let mut c = TestCab::new(&one_mic(&[("pos1", pos), ("dist1", 3.0)]));
        c.db(3000.0) - c.db(300.0)
    };
    let (cap, edge) = (top(0.0), top(1.0));
    println!("3 kHz over 300 Hz: on the cap {cap:.2} dB, at the edge {edge:.2} dB");
    assert!(cap - edge > 5.0);
}

#[test]
fn close_up_it_is_fat_which_is_the_proximity_effect() {
    let bass = |cm: f32| {
        let mut c = TestCab::new(&one_mic(&[("pos1", 0.3), ("dist1", cm)]));
        c.db(110.0) - c.db(700.0)
    };
    let (close, far) = (bass(1.0), bass(90.0));
    println!("110 Hz over 700 Hz: 1 cm {close:.2} dB, 90 cm {far:.2} dB");
    assert!(close - far > 3.0);
}

#[test]
fn two_microphones_comb_where_the_speed_of_sound_says() {
    // 3 cm and 20 cm: 17 cm of difference, the first cancellation at c / 2d.
    let two = TestCab::new(&[
        ("pos1", 0.3),
        ("dist1", 3.0),
        ("lvl1", 0.0),
        ("pos2", 0.3),
        ("dist2", 20.0),
        ("lvl2", 0.0),
    ]);
    let predicted = f64::from(cab::SPEED_OF_SOUND) / (2.0 * 0.17);
    let (mut deepest, mut worst) = (0.0, f64::INFINITY);
    for i in 0..=60 {
        let hz = 500.0 * 4f64.powf(f64::from(i) / 60.0);
        let db = two.response(hz);
        if db < worst {
            (deepest, worst) = (hz, db);
        }
    }
    println!("notch at {deepest:.0} Hz ({worst:.1} dB) against {predicted:.0} Hz");
    assert!((deepest - predicted).abs() / predicted < 0.15);
    let one = TestCab::new(&one_mic(&[("pos1", 0.3), ("dist1", 3.0)]));
    let shallower = one.response(deepest) - worst;
    println!("with the second microphone off, {shallower:.1} dB shallower");
    assert!(shallower > 6.0);
}

#[test]
fn what_the_editor_draws_is_what_the_audio_measures() {
    // One microphone: with two, a comb's nulls measure the interpolator, not the drawing.
    let mut c = TestCab::new(&one_mic(&[("pos1", 0.4), ("dist1", 5.0)]));
    let (mut worst, mut at) = (0.0f64, 0.0);
    for hz in [120.0, 300.0, 700.0, 1500.0, 3000.0, 6000.0] {
        let (measured, drawn) = (c.db(hz), c.response(hz));
        println!("{hz} Hz: measured {measured:.3} dB, drawn {drawn:.3} dB");
        if (measured - drawn).abs() > worst {
            (worst, at) = ((measured - drawn).abs(), hz);
        }
    }
    println!("worst {worst:.3} dB at {at} Hz");
    assert!(worst < 0.6);
}

#[test]
fn the_drivers_are_different_speakers_not_one_with_a_label() {
    let upper = |spk: f32| {
        let mut c = TestCab::new(&one_mic(&[("spk", spk), ("pos1", 0.3), ("dist1", 5.0)]));
        c.db(2100.0) - c.db(700.0)
    };
    let (greenback, v30) = (upper(0.0), upper(2.0));
    println!("upper mids over 700 Hz - Vintage 25W {greenback:.2} dB, Modern 60W {v30:.2} dB");
    assert!(v30 > greenback + 1.5);
    let re = |spk: f32| speaker_load(&values(&cab::DEF, &[("spk", spk)])).re;
    println!("coil resistance {} and {} ohm", re(0.0), re(2.0));
    assert!((re(0.0) - 6.7).abs() < 0.01 && (re(2.0) - 7.3).abs() < 0.01);
}

#[test]
fn the_microphones_are_different_microphones() {
    let top = |mic: f32| {
        let mut c = TestCab::new(&one_mic(&[("mic1", mic), ("pos1", 0.3), ("dist1", 5.0)]));
        c.db(5500.0) - c.db(700.0)
    };
    let (dynamic, ribbon) = (top(0.0), top(2.0));
    println!("5.5 kHz over 700 Hz - dynamic {dynamic:.2} dB, ribbon {ribbon:.2} dB");
    assert!(
        dynamic > ribbon + 3.0,
        "the dynamic's presence peak is there"
    );

    // A figure-of-eight ribbon has more proximity effect than a cardioid: 2 cm against 40.
    let lift = |mic: f32| {
        let bass = |cm: f32| {
            let mut c = TestCab::new(&one_mic(&[("mic1", mic), ("pos1", 0.3), ("dist1", cm)]));
            c.db(110.0) - c.db(700.0)
        };
        bass(2.0) - bass(40.0)
    };
    let (rib, dyn_) = (lift(2.0), lift(0.0));
    println!(
        "moving in from 40 to 2 cm lifts 110 Hz by {rib:.2} dB (ribbon), {dyn_:.2} dB (dynamic)"
    );
    assert!(rib > dyn_ + 1.5);

    let at_70 = |mic: f32| {
        let mut c = TestCab::new(&one_mic(&[("mic1", mic), ("pos1", 0.3), ("dist1", 40.0)]));
        c.db(70.0)
    };
    let (full, flat) = (at_70(1.0), at_70(3.0));
    println!("70 Hz: Dynamic Full {full:.2} dB, Condenser {flat:.2} dB");
    assert!(
        flat - full > 1.5,
        "the one with its own bass roll-off has less bottom"
    );
}

#[test]
fn choosing_a_driver_does_not_quietly_move_the_corners() {
    let corners = |spk: f32| {
        let p = values(&cab::DEF, &[("spk", spk), ("res", 92.0), ("top", 4200.0)]);
        let d = Design::new(&p, SR, 1000);
        (p[cab::RES], p[cab::TOP], d.driver[..4].to_vec())
    };
    let (a, b) = (corners(0.0), corners(4.0));
    println!(
        "Vintage 25W: res {} top {}; Alnico: res {} top {}",
        a.0, a.1, b.0, b.1
    );
    assert_eq!((a.0, a.1), (b.0, b.1));
    assert_eq!(a.2, b.2, "the driver's corner filters are the same");
}

#[test]
fn the_registry_makes_one_by_id() {
    let d = zonus_devices::DEVICES.iter().find(|d| d.id == "cab");
    println!("{:?}", d.map(|d| d.name));
    assert_eq!(d.map(|d| d.name), Some("Cab"));
}

// --- runAmpSpeakerTests --------------------------------------------------------------------------

fn amp_base(resonance: f32, spk: f32) -> Vec<(&'static str, f32)> {
    vec![
        ("gain", 2.0),
        ("master", 3.0),
        ("bass", 5.0),
        ("mid", 5.0),
        ("treble", 5.0),
        ("presence", 0.0),
        ("resonance", resonance),
        ("spkfreq", spk),
        ("output", 0.0),
    ]
}

fn amp_db(settings: &[(&str, f32)], hz: f64) -> f64 {
    let mut a = Amp::default();
    a.configure(2);
    a.activate(SR, BLOCK as u32);
    let p = values(&amp::DEF, settings);
    measured_db(&mut |ch| a.render(ch, &p), hz, 0.02, 0.6)
}

/// The divider the power stage drives, before the loop fights it (C++ `speakerLoadDb`).
fn speaker_load_db(spk: f64, hz: f64) -> f64 {
    let mut d = SpeakerDivider::default();
    d.prepare(SR);
    d.set(
        SpeakerLoad {
            fs: spk,
            ..SpeakerLoad::default()
        },
        0.5,
    );
    f64::from(d.response_db(hz))
}

#[test]
fn the_amps_resonance_lifts_the_speakers_resonance_and_only_that() {
    let lift = |hz: f64| amp_db(&amp_base(10.0, 85.0), hz) - amp_db(&amp_base(0.0, 85.0), hz);
    let (at_res, at_mid) = (lift(85.0), lift(800.0));
    println!("resonance 0 -> 10 changes 85 Hz by {at_res:.2} dB and 800 Hz by {at_mid:.2} dB");
    assert!(at_res > 1.5);
    assert!(at_mid.abs() < at_res * 0.4);
}

#[test]
fn the_amps_resonance_reach_follows_the_speaker() {
    let lift =
        |spk: f32, hz: f64| amp_db(&amp_base(10.0, spk), hz) - amp_db(&amp_base(0.0, spk), hz);
    let (small, big) = (lift(60.0, 140.0), lift(140.0, 140.0));
    println!("lift at 140 Hz - speaker set to 60: {small:.2} dB, set to 140: {big:.2} dB");
    assert!(big > small + 1.5);
    let (s60, b60, s140, b140) = (
        speaker_load_db(60.0, 60.0),
        speaker_load_db(140.0, 60.0),
        speaker_load_db(60.0, 140.0),
        speaker_load_db(140.0, 140.0),
    );
    println!("load at 60 Hz: small {s60:.2}, big {b60:.2}; at 140 Hz: {s140:.2} / {b140:.2}");
    assert!(s60 > b60 + 1.5 && b140 > s140 + 1.5);
}

#[test]
fn the_amps_load_is_inside_the_loop() {
    let (at_res, at_mid) = (speaker_load_db(85.0, 85.0), speaker_load_db(85.0, 800.0));
    println!(
        "the divider lifts the resonance by {:.1} dB",
        at_res - at_mid
    );
    assert!(at_res - at_mid > 3.0);
}
