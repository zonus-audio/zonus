//! The Measure Latency dialog (the C++ `LatencyMeasureComponent`): ready only with both directions,
//! one run at a time, what a result says and offers, the timeout, and the offset applied to the
//! output device with the input device's zeroed.

use zonus_app_core::audio_settings::AudioSettings;
use zonus_app_core::latency_measure::*;
use zonus_engine::latency_calibrator::CalibrationResult;

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// An interface at 48 kHz reporting 240 samples out, and a USB mic as an input satellite.
fn dialog() -> LatencyMeasure {
    LatencyMeasure::new(
        "Interface",
        48000.0,
        &names(&["Out 1", "Out 2"]),
        vec![
            InputChoice {
                label: "1: In 1".into(),
                device: "Interface".into(),
                baseline: 96,
            },
            InputChoice {
                label: "3: USB Mic".into(),
                device: "USB Mic".into(),
                baseline: 700,
            },
        ],
        240,
    )
}

#[test]
fn ready_only_with_an_output_and_an_input() {
    let d = dialog();
    assert_eq!(d.outputs, ["1: Out 1", "2: Out 2"]);
    assert_eq!(d.status, "Ready.");
    assert!(d.can_measure() && !d.can_apply());
    let none = LatencyMeasure::new("Speakers", 48000.0, &names(&["L", "R"]), vec![], 0);
    println!("{}", none.status);
    assert!(!none.can_measure());
    assert!(none.status.starts_with("The main device must expose"));
}

#[test]
fn a_run_reports_the_round_trip_the_reported_path_and_the_offset() {
    let mut d = dialog();
    d.out = 1;
    assert_eq!(
        d.measure(),
        Some(MeasureRequest::Start { out: 1, input: 0 })
    );
    assert!(!d.can_measure(), "one run at a time");
    assert_eq!(d.measure(), None);
    d.result(&CalibrationResult {
        latency_samples: 1500,
        confidence: 0.874,
    });
    println!("{}", d.status);
    assert_eq!(
        d.status,
        "Round-trip: 1500 smp (31.25 ms), confidence 87%.\n\
         Reported out + input path: 336 smp (7.00 ms).\n\
         Offset to apply: 1164 smp (24.25 ms)."
    );
    assert!(d.can_apply() && d.can_measure());
}

#[test]
fn no_clear_loopback_offers_nothing_to_apply() {
    let mut d = dialog();
    d.measure();
    d.result(&CalibrationResult {
        latency_samples: -1,
        confidence: 0.12,
    });
    println!("{}", d.status);
    assert!(
        d.status
            .starts_with("No clear loopback detected (confidence 12%).")
    );
    assert!(!d.can_apply() && d.can_measure());
}

#[test]
fn a_run_that_never_finishes_times_out_and_is_cancelled() {
    let mut d = dialog();
    d.measure();
    for _ in 0..LatencyMeasure::TIMEOUT_POLLS {
        assert_eq!(d.nothing_yet(), None);
    }
    assert_eq!(d.nothing_yet(), Some(MeasureRequest::Cancel));
    assert_eq!(d.status, "Timed out - is the audio device running?");
    assert!(d.can_measure());
    // A late answer after the timeout changes nothing.
    d.result(&CalibrationResult {
        latency_samples: 10,
        confidence: 1.0,
    });
    assert!(!d.can_apply());
}

#[test]
fn applying_puts_the_residual_on_the_output_device_and_zeroes_the_inputs() {
    let mut s = AudioSettings::default();
    s.set_input_latency_offset_for("USB Mic", 55);
    let mut d = dialog();
    d.input = 1;
    d.measure();
    d.input = 0; // the input chosen when the result comes is the one it is taken against, as in C++
    d.result(&CalibrationResult {
        latency_samples: 2000,
        confidence: 0.9,
    });
    let mut d2 = dialog();
    d2.input = 1;
    d2.measure();
    d2.result(&CalibrationResult {
        latency_samples: 2000,
        confidence: 0.9,
    });
    assert!(d2.apply(&mut s));
    println!(
        "{} -> out {} in {}",
        d2.status,
        s.output_latency_offset_for("Interface"),
        s.input_latency_offset_for("USB Mic")
    );
    assert_eq!(s.output_latency_offset_for("Interface"), 2000 - 240 - 700);
    assert_eq!(s.input_latency_offset_for("USB Mic"), 0);
    assert!(!d2.can_apply(), "applied once");
    assert!(!d2.apply(&mut s));
    // The first dialog's result came with input 0 chosen: the interface's own input path.
    assert!(d.apply(&mut s));
    assert_eq!(s.output_latency_offset_for("Interface"), 2000 - 240 - 96);
}
