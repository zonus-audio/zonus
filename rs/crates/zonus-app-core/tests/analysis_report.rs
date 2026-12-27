use std::f64::consts::{FRAC_PI_4, TAU};
use std::sync::Arc;

use realfft::{RealFftPlanner, num_complex::Complex64};
use zonus_agent_protocol::AnalysisReport;
use zonus_app_core::analysis_report::{Analysis, AnalysisRender};
use zonus_engine::audio_clip::AudioClip;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::engine::Engine;
use zonus_engine::offline_renderer::{Options, RenderSource};
use zonus_engine::track::Track;
use zonus_engine::transport::Transport;

const RATE: usize = 48_000;

fn measure(channels: Vec<Vec<f32>>) -> AnalysisReport {
    let audio = AudioBuffer::from_channels(channels);
    let mut analysis = Analysis::new(RATE as f64, audio.num_channels()).unwrap();
    // Deliberately split metric windows, FFT hops and true-peak interpolation across calls.
    for start in (0..audio.num_samples()).step_by(173) {
        analysis
            .push(&audio, start..(start + 173).min(audio.num_samples()))
            .unwrap();
    }
    analysis.finish().unwrap()
}

fn sine(hz: f64, frames: usize, amplitude: f64) -> Vec<f32> {
    (0..frames)
        .map(|i| (amplitude * (TAU * hz * i as f64 / RATE as f64).sin()) as f32)
        .collect()
}

fn near(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} differs from {expected} by more than {tolerance}"
    );
}

#[test]
fn a_minus_twenty_dbfs_sine_has_the_expected_loudness_crest_and_band() {
    let tone = sine(1000.0, RATE * 4, 0.1);
    let report = measure(vec![tone.clone(), tone]);
    assert_eq!(report.frames, (RATE * 4) as u64);
    near(report.sample_peak_dbfs.unwrap(), -20.0, 0.001);
    near(report.true_peak_dbtp.unwrap(), -20.0, 0.05);
    near(
        report.crest_factor_db.unwrap(),
        10.0 * 2.0_f64.log10(),
        0.001,
    );
    near(report.stereo_correlation.unwrap(), 1.0, 1e-10);
    near(report.integrated_lufs.unwrap(), -20.0, 0.12);
    near(report.momentary_max_lufs.unwrap(), -20.0, 0.12);
    near(report.short_term_max_lufs.unwrap(), -20.0, 0.12);
    near(report.loudness_range_lu.unwrap(), 0.0, 0.1);
    let band = report
        .octave_bands
        .iter()
        .max_by(|a, b| a.mean_square.total_cmp(&b.mean_square))
        .unwrap();
    assert_eq!(band.center_hz, 1000.0);
    near(band.mean_square, 0.005, 0.00005);
}

#[test]
fn an_offset_quarter_rate_tone_has_a_peak_between_samples() {
    let amplitude = 0.8;
    let frames = 4096;
    let tone: Vec<_> = (0..frames)
        .map(|i| {
            let fade = i.min(frames - 1 - i).min(256) as f64 / 256.0;
            (fade * amplitude * (FRAC_PI_4 + TAU * i as f64 / 4.0).sin()) as f32
        })
        .collect();
    let inverted = tone.iter().map(|sample| -sample).collect();
    let report = measure(vec![tone, inverted]);
    near(
        report.sample_peak_dbfs.unwrap(),
        20.0 * (amplitude / 2.0_f64.sqrt()).log10(),
        0.001,
    );
    near(
        report.true_peak_dbtp.unwrap(),
        20.0 * amplitude.log10(),
        0.1,
    );
    near(report.stereo_correlation.unwrap(), -1.0, 1e-10);
    assert_eq!(report.integrated_lufs, None);
    assert_eq!(report.momentary_max_lufs, None);
    assert_eq!(report.short_term_max_lufs, None);
}

#[test]
fn pink_noise_has_comparable_power_in_successive_octaves() {
    // Randomise phase with a deterministic generator and give each bin power proportional to 1/f.
    let size = 1 << 16;
    let fft = RealFftPlanner::<f64>::new().plan_fft_inverse(size);
    let mut seed: u32 = 12345;
    let mut bins = fft.make_input_vec();
    for (index, bin) in bins.iter_mut().enumerate().take(size / 2).skip(1) {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let phase = TAU * f64::from(seed) / (f64::from(u32::MAX) + 1.0);
        *bin = Complex64::from_polar(1.0 / (index as f64).sqrt(), phase);
    }
    let mut audio = fft.make_output_vec();
    fft.process(&mut bins, &mut audio).unwrap();
    let rms = (audio.iter().map(|x| x * x).sum::<f64>() / size as f64).sqrt();
    let report = measure(vec![
        audio.into_iter().map(|x| (0.1 * x / rms) as f32).collect(),
    ]);
    let reference = report
        .octave_bands
        .iter()
        .find(|b| b.center_hz == 1000.0)
        .unwrap()
        .mean_square;
    for band in report
        .octave_bands
        .iter()
        .filter(|b| (125.0..=8000.0).contains(&b.center_hz))
    {
        near(10.0 * (band.mean_square / reference).log10(), 0.0, 0.7);
    }
    assert!(report.integrated_lufs.is_some());
    assert_eq!(report.stereo_correlation, None);
    assert_eq!(report.short_term_max_lufs, None);
}

#[test]
fn loudness_range_spans_two_sustained_levels_and_silence_has_no_level() {
    let mut two_levels = sine(1000.0, RATE * 4, 0.05);
    two_levels.extend(sine(1000.0, RATE * 4, 0.2));
    let report = measure(vec![two_levels]);
    near(
        report.loudness_range_lu.unwrap(),
        20.0 * 4.0_f64.log10(),
        0.15,
    );

    let silent = measure(vec![vec![0.0; 257]; 2]);
    assert_eq!(silent.integrated_lufs, None);
    assert_eq!(silent.true_peak_dbtp, None);
    assert_eq!(silent.sample_peak_dbfs, None);
    assert_eq!(silent.crest_factor_db, None);
    assert_eq!(silent.stereo_correlation, None);
    assert!(
        silent
            .octave_bands
            .iter()
            .all(|band| band.mean_square == 0.0)
    );
}

#[test]
fn offline_analysis_excludes_preroll_and_reads_the_selected_tracks_post_fader_tap() {
    let mut engine = Engine::new(Arc::new(Transport::new()));
    engine.prepare(RATE as f64, 512);
    let mut master = Track::new(0, "Master");
    master.set_master(true);
    master.params().set_gain(0.25);
    let mut track = Track::new(1, "Tone");
    track.params().set_gain(0.5);
    let mut samples = sine(1000.0, RATE, 0.1);
    for sample in &mut samples[..500] {
        *sample = 1.0;
    }
    track.add_clip(AudioClip::from_channels(
        "Tone",
        vec![samples.clone(), samples],
        0,
    ));
    engine.set_tracks(vec![master, track]);
    engine.transport().set_position(1234);

    let options = Options {
        from: 619,
        to: RATE as i64 - 17,
        ..Options::default()
    };
    for (source, amplitude) in [
        (RenderSource::Track(1), 0.05_f64),
        (RenderSource::Master, 0.0125_f64),
    ] {
        let mut job = AnalysisRender::begin(&mut engine, &options, source).unwrap();
        while !job.is_done() {
            job.step(&mut engine).unwrap();
        }
        let report = job.finish(&mut engine).unwrap();
        assert_eq!(report.frames, (options.to - options.from) as u64);
        near(
            report.sample_peak_dbfs.unwrap(),
            20.0 * amplitude.log10(),
            0.001,
        );
        assert_eq!(engine.transport().position(), 1234);
    }
}

#[test]
fn multichannel_peaks_include_every_channel_and_non_finite_blocks_are_rejected() {
    let mut analysis = Analysis::new(RATE as f64, 3).unwrap();
    let invalid = AudioBuffer::from_channels(vec![vec![1.0], vec![f32::NAN], vec![0.0]]);
    assert!(analysis.push(&invalid, 0..1).is_err());
    let tone = sine(1000.0, RATE / 2, 0.25);
    let audio = AudioBuffer::from_channels(
        vec![vec![0.0; tone.len()]; 2]
            .into_iter()
            .chain([tone])
            .collect(),
    );
    analysis.push(&audio, 0..audio.num_samples()).unwrap();
    let report = analysis.finish().unwrap();
    assert_eq!(report.frames, (RATE / 2) as u64);
    assert_eq!(report.channels, 3);
    assert_eq!(report.integrated_lufs, None);
    assert_eq!(report.momentary_max_lufs, None);
    assert_eq!(report.stereo_correlation, None);
    near(
        report.sample_peak_dbfs.unwrap(),
        20.0 * 0.25_f64.log10(),
        0.001,
    );
}
