//! The analyser held to what the C++ `SpectrumAnalyser` promises: a full-scale sine at 0 dBFS in its
//! own bin, the floor elsewhere, an instant rise and a slow fall, a band's energy summed.

use zonus_device_ui::spectrum::{
    Analyser, DEFAULT_FALL_DB_PER_UPDATE, FFT_SIZE, FLOOR_DB, LogAxis,
};

const RATE: f64 = 48_000.0;

fn sine(hz: f64, amp: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| amp * (std::f64::consts::TAU * hz * i as f64 / RATE).sin() as f32)
        .collect()
}

#[test]
fn a_full_scale_sine_reads_zero_dbfs_at_its_frequency_and_the_floor_far_from_it() {
    // A frequency on a bin's centre (bin 43), so the reading is the window's peak.
    let hz = 43.0 * RATE / FFT_SIZE as f64;
    let mut a = Analyser::new();
    a.update(&sine(hz, 1.0, 4096));
    let at = a.level_db_at(hz as f32, RATE);
    let far = a.level_db_at(12_000.0, RATE);
    let half = {
        let mut b = Analyser::new();
        b.update(&sine(hz, 0.5, 4096));
        b.level_db_at(hz as f32, RATE)
    };
    println!("{hz:.1} Hz: {at:.3} dBFS at it, {far:.1} at 12 kHz; half scale {half:.3}");
    assert!(at.abs() < 0.05, "0 dBFS: {at}");
    assert!((half - -6.0206).abs() < 0.05, "-6 dB: {half}");
    assert!(far < -90.0, "far away: {far}");
    assert_eq!(a.level_db_at(0.0, RATE), FLOOR_DB);
    assert_eq!(a.level_db_at(23_990.0, RATE), FLOOR_DB, "the last bin up");
}

#[test]
fn a_level_rises_at_once_and_falls_by_the_set_rate() {
    let hz = 1000.0;
    let mut a = Analyser::new();
    a.update(&sine(hz, 1.0, 4096));
    let loud = a.level_db_at(hz as f32, RATE);
    a.update(&vec![0.0; 4096]);
    let after_one = a.level_db_at(hz as f32, RATE);
    a.set_fall_per_update(6.0);
    a.update(&vec![0.0; 4096]);
    let after_two = a.level_db_at(hz as f32, RATE);
    println!("loud {loud:.2}, then {after_one:.2}, then {after_two:.2}");
    assert!((loud - after_one - DEFAULT_FALL_DB_PER_UPDATE).abs() < 1e-3);
    assert!((after_one - after_two - 6.0).abs() < 1e-3);
    a.reset();
    assert_eq!(a.level_db_at(hz as f32, RATE), FLOOR_DB);
}

#[test]
fn a_band_sums_the_power_of_its_bins() {
    let mut a = Analyser::new();
    a.update(&sine(1000.0, 0.5, 4096));
    let band = a.band_level_db(500.0, 2000.0, RATE);
    let empty = a.band_level_db(8000.0, 12_000.0, RATE);
    println!("0.5 at 1 kHz: band 500-2000 Hz {band:.2} dBFS, 8-12 kHz {empty:.1}");
    // Hann spreads the sine over neighbouring bins; their power together is above the peak's.
    assert!(band > -6.1 && band < -3.0, "{band}");
    assert!(empty < -80.0);
    assert_eq!(a.band_level_db(2000.0, 500.0, RATE), FLOOR_DB);
}

#[test]
fn fewer_frames_than_the_fft_are_preceded_by_silence() {
    let mut a = Analyser::new();
    a.update(&sine(1000.0, 1.0, 256));
    let l = a.level_db_at(1000.0, RATE);
    println!("256 frames of a full-scale sine: {l:.1} dBFS");
    assert!(l < -3.0 && l > -40.0);
}

#[test]
fn the_log_axis_maps_both_ways() {
    let axis = LogAxis::new(30.0, 18_000.0);
    assert_eq!(axis.proportion(30.0), 0.0);
    assert!((axis.proportion(18_000.0) - 1.0).abs() < 1e-6);
    assert_eq!(axis.proportion(5.0), 0.0, "clamped");
    let mid = axis.hz_at(0.5);
    assert!((mid - (30.0f32 * 18_000.0).sqrt()).abs() < 0.1, "{mid}");
    assert!((axis.proportion(mid) - 0.5).abs() < 1e-5);
}
