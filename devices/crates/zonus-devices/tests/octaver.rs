//! Wave 2e: the octaver's C++ tests (`Tests_Octaver.cpp`) played through the Rust bundle, and the
//! pitch tracker it shows (`pitch_tracker.rs`, shared with the tuner, the harmoniser and the whammy).
//! The device is bit-identical to the frozen C++ in every null case (`port.rs`); these hold what
//! it is for. The C++ reads `isDividing` and `detectedHz` off the device; a test instance has no
//! metering, so the first is read from the octave in the output and the second from the tracker.

use zonus_device_testkit::{Input, Instance};
use zonus_devices::bandpass::BandpassSvf;
use zonus_devices::pitch_tracker::{PitchTracker, note_name};

use crate::null::{RATE, apply, open, rust_bundle};

type Patch = Vec<(&'static str, f64)>;

const BLOCK: usize = 256;

fn make(patch: &Patch) -> Instance {
    let mut d = open(&rust_bundle(), "octaver");
    apply(&mut d, patch);
    d
}

fn sub_only(track: f64) -> Patch {
    vec![
        ("direct", -60.0),
        ("oct1", 0.0),
        ("oct2", -60.0),
        ("track", track),
        ("tone", 4000.0),
        ("gate", -48.0),
        ("output", 0.0),
    ]
}

fn sine(hz: f64, amp: f32) -> impl FnMut() -> f32 {
    let inc = std::f64::consts::TAU * hz / RATE;
    let mut phase = 0.0f64;
    move || {
        phase += inc;
        amp * phase.sin() as f32
    }
}

/// `seconds` of `sample` on both channels, a block at a time; the left channel's second half
/// (after the envelope and the flip-flops have settled), as the C++ test's `run`.
fn run(d: &mut Instance, mut sample: impl FnMut() -> f32, seconds: f64) -> Vec<f32> {
    let total = (seconds * RATE) as usize;
    let mut out = Vec::new();
    let mut at = 0;
    while at < total {
        let x: Vec<f32> = (0..BLOCK).map(|_| sample()).collect();
        let o = d
            .run(&Input {
                main: &[x.clone(), x],
                sidechains: &[],
                params: &[],
                notes: &[],
                midi: &[],
            })
            .main;
        if at > total / 2 {
            out.extend_from_slice(&o[0]);
        }
        at += BLOCK;
    }
    out
}

/// The energy around `hz`, through the bandpass the C++ suite measures with (Q 12).
fn energy_at(signal: &[f32], hz: f64) -> f32 {
    let mut probe = BandpassSvf::default();
    probe.set(hz, 12.0, RATE);
    let (mut sum, mut counted) = (0.0f64, 0usize);
    for (i, x) in signal.iter().enumerate() {
        let v = probe.process(*x);
        if i > signal.len() / 4 {
            sum += f64::from(v) * f64::from(v);
            counted += 1;
        }
    }
    (sum / counted.max(1) as f64).sqrt() as f32
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

#[test]
fn a_note_gives_its_octave_and_the_second_flip_flop_the_next() {
    let out = run(&mut make(&sub_only(320.0)), sine(220.0, 0.4), 1.0);
    let (half, input) = (energy_at(&out, 110.0), energy_at(&out, 220.0));
    println!("220 Hz in: {half:.4} at 110 Hz, {input:.4} at 220 Hz");
    assert!(half > 0.02, "real energy an octave down");
    assert!(half > input * 3.0, "the octave dominates");
    let mut two = sub_only(320.0);
    two[1].1 = -60.0;
    two[2].1 = 0.0;
    let out = run(&mut make(&two), sine(220.0, 0.4), 1.0);
    let (quarter, half) = (energy_at(&out, 55.0), energy_at(&out, 110.0));
    println!("OCT 2 alone: {quarter:.4} at 55 Hz, {half:.4} at 110 Hz");
    assert!(quarter > 0.02 && quarter > half * 2.0);
}

#[test]
fn the_divider_follows_the_note() {
    let low = energy_at(
        &run(&mut make(&sub_only(320.0)), sine(160.0, 0.4), 1.0),
        80.0,
    );
    let out = run(&mut make(&sub_only(320.0)), sine(300.0, 0.4), 1.0);
    let (at150, at80) = (energy_at(&out, 150.0), energy_at(&out, 80.0));
    println!("160 Hz gives {low:.4} at 80 Hz; 300 Hz gives {at150:.4} at 150, {at80:.4} at 80");
    assert!(low > 0.02 && at150 > 0.02 && at80 < at150 * 0.4);
}

#[test]
fn silence_and_a_note_under_the_gate_stay_silent() {
    let quiet = peak(&run(&mut make(&sub_only(320.0)), || 0.0, 0.5));
    // About -62 dB, under the -48 dB gate.
    let under = peak(&run(&mut make(&sub_only(320.0)), sine(220.0, 0.0008), 0.5));
    println!("silence in: peak {quiet:e}; a note under the gate: peak {under:e}");
    assert!(quiet < 1.0e-5 && under < 1.0e-4);
}

#[test]
fn the_octave_follows_the_dynamics_and_tracking_reaches_higher_notes() {
    let loud = energy_at(
        &run(&mut make(&sub_only(320.0)), sine(220.0, 0.5), 1.0),
        110.0,
    );
    let soft = energy_at(
        &run(&mut make(&sub_only(320.0)), sine(220.0, 0.05), 1.0),
        110.0,
    );
    let closed = energy_at(
        &run(&mut make(&sub_only(100.0)), sine(600.0, 0.4), 1.0),
        300.0,
    );
    let opened = energy_at(
        &run(&mut make(&sub_only(1200.0)), sine(600.0, 0.4), 1.0),
        300.0,
    );
    println!(
        "loud {loud:.4} against soft {soft:.4}; TRACKING open {opened:.4} against closed {closed:.4}"
    );
    assert!(loud > soft * 4.0 && opened > closed * 3.0);
}

#[test]
fn with_both_octaves_off_the_dry_path_is_untouched() {
    let mut d = make(&vec![
        ("direct", 0.0),
        ("oct1", -60.0),
        ("oct2", -60.0),
        ("track", 320.0),
        ("tone", 1800.0),
        ("gate", -48.0),
        ("output", 0.0),
    ]);
    let x = zonus_device_testkit::null::noise(9, (0.3 * RATE) as usize);
    let mut worst = 0.0f32;
    for chunk in x.chunks(BLOCK) {
        let sent: Vec<f32> = chunk.iter().map(|v| v * 0.3).collect();
        let o = d
            .run(&Input {
                main: &[sent.clone(), sent.clone()],
                sidechains: &[],
                params: &[],
                notes: &[],
                midi: &[],
            })
            .main;
        for (a, b) in o[0].iter().zip(&sent) {
            worst = worst.max((a - b).abs());
        }
    }
    println!("dry path: worst difference {worst:e}");
    assert!(worst < 1.0e-5);
}

#[test]
fn the_tracker_names_the_played_note() {
    // The C++ reads it off the device after a second of 220 Hz; the device feeds its tracker the
    // mono sum, which for this test is the sine itself.
    let mut t = PitchTracker::default();
    t.prepare(RATE);
    let mut s = sine(220.0, 0.4);
    let x: Vec<f32> = (0..RATE as usize).map(|_| s()).collect();
    for chunk in x.chunks(BLOCK) {
        t.process(chunk);
    }
    let (name, cents) = note_name(t.frequency(), 440.0);
    println!(
        "tracked {:.2} Hz (clarity {:.3}): {name} {cents:+} ct",
        t.frequency(),
        t.clarity()
    );
    assert!((t.frequency() - 220.0).abs() < 5.0 && name == "A3");
    // ...and the output says it is dividing: the octave is there.
    let out = run(&mut make(&sub_only(320.0)), sine(220.0, 0.4), 1.0);
    assert!(energy_at(&out, 110.0) > 0.02);
}

#[test]
fn the_registry_makes_one_by_id() {
    let d = open(&rust_bundle(), "octaver");
    println!("{} parameters", d.params().len());
    assert_eq!(zonus_devices::octaver::DEF.name, "Octaver");
    assert_eq!(d.params().len(), 7);
}
