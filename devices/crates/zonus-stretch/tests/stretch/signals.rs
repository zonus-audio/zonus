//! The C++ test's signals and measurements (`Tests_SpectralShifter.cpp`'s anonymous namespace):
//! every number is read off the output buffer rather than asked of the engine. Pitch by rising zero
//! crossings on a sine and by the McLeod tracker on a rich tone; delay by correlating against a chirp.

use std::f64::consts::PI;

use zonus_stretch::{Quality, SpectralShifter};

use crate::pitch_tracker::PitchTracker;

pub const SR: f64 = 48_000.0;
pub const BLOCK: usize = 256;

pub fn quality_name(q: Quality) -> &'static str {
    match q {
        Quality::Low => "low",
        Quality::Medium => "medium",
        Quality::Standard => "standard",
    }
}

/// A mono sine, `seconds` long.
pub fn sine(sr: f64, hz: f64, seconds: f64, amplitude: f64) -> Vec<f32> {
    (0..(seconds * sr) as usize)
        .map(|i| (amplitude * (2.0 * PI * hz * i as f64 / sr).sin()) as f32)
        .collect()
}

/// A band-limited sawtooth: every harmonic up to 0.45 of the rate, at 1/k, built additively so no
/// folded partial can pass for the shifter's error.
pub fn saw(sr: f64, hz: f64, seconds: f64, amplitude: f64) -> Vec<f32> {
    let harmonics = (0.45 * sr / hz) as i32;
    (0..(seconds * sr) as usize)
        .map(|i| {
            let mut s = 0.0;
            for k in 1..=harmonics {
                s += (2.0 * PI * hz * k as f64 * i as f64 / sr).sin() / k as f64;
            }
            (amplitude * s * 2.0 / PI) as f32
        })
        .collect()
}

/// A linear chirp: it correlates with a delayed copy of itself at exactly one lag, which a sine does
/// not.
pub fn chirp(sr: f64, from_hz: f64, to_hz: f64, seconds: f64, amplitude: f64) -> Vec<f32> {
    let n = (seconds * sr) as usize;
    let mut phase = 0.0;
    (0..n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let hz = from_hz + (to_hz - from_hz) * t;
            phase += 2.0 * PI * hz / sr;
            (amplitude * phase.sin()) as f32
        })
        .collect()
}

/// A prepared mono shifter at `semitones`.
pub fn make(sr: f64, semitones: f32, quality: Quality) -> SpectralShifter {
    let mut s = SpectralShifter::new();
    s.prepare(sr, 1, quality, BLOCK);
    s.set_semitones(semitones);
    s
}

/// Through the shifter block by block.
pub fn run(s: &mut SpectralShifter, input: &[f32]) -> Vec<f32> {
    let mut out = input.to_vec();
    for chunk in out.chunks_mut(BLOCK) {
        s.process_mono(chunk);
    }
    out
}

/// Where the C++ test measures from: twice the latency and a quarter second in.
pub fn settled(s: &SpectralShifter, sr: f64) -> usize {
    s.latency_samples() * 2 + (sr / 4.0) as usize
}

/// Frequency from rising zero crossings across `[from, to)`, each armed by a dip below a quarter of
/// the peak.
pub fn measure_hz(v: &[f32], sr: f64, from: usize, to: usize) -> f64 {
    let to = to.min(v.len());
    if from + 2 >= to {
        return 0.0;
    }
    let peak = v[from..to].iter().fold(0.0f32, |p, x| p.max(x.abs()));
    if peak <= 1.0e-6 {
        return 0.0;
    }
    let h = 0.25 * peak;
    let (mut crossings, mut first, mut last, mut armed) = (0, 0, 0, false);
    for i in from + 1..to {
        if v[i] < -h {
            armed = true;
        } else if armed && v[i - 1] <= 0.0 && v[i] > 0.0 {
            armed = false;
            if crossings == 0 {
                first = i;
            }
            crossings += 1;
            last = i;
        }
    }
    if crossings < 2 || last == first {
        return 0.0;
    }
    (crossings - 1) as f64 * sr / (last - first) as f64
}

/// The fundamental of a rich tone through the McLeod tracker: the median of the hops whose clarity
/// passes 0.9, or 0 when none does.
pub fn measure_fundamental(v: &[f32], sr: f64, from: usize, to: usize) -> f64 {
    let to = to.min(v.len());
    if from >= to {
        return 0.0;
    }
    let mut tracker = PitchTracker::default();
    tracker.prepare(sr);
    let mut good = Vec::new();
    let mut at = from;
    while at + 1024 <= to {
        tracker.process(&v[at..at + 1024]);
        if tracker.clarity() > 0.9 {
            good.push(tracker.frequency() as f64);
        }
        at += 1024;
    }
    if good.is_empty() {
        return 0.0;
    }
    good.sort_by(f64::total_cmp);
    good[good.len() / 2]
}

pub fn rms(v: &[f32], from: usize, to: usize) -> f64 {
    let to = to.min(v.len());
    if to <= from {
        return 0.0;
    }
    let sum: f64 = v[from..to].iter().map(|&x| x as f64 * x as f64).sum();
    (sum / (to - from) as f64).sqrt()
}

/// The lag at which `out` best matches `input`.
pub fn best_lag(input: &[f32], out: &[f32], max_lag: usize) -> usize {
    let window = 8192;
    let base = max_lag + window;
    let mut best_at = 0;
    let mut best_corr = f64::NEG_INFINITY;
    for lag in 0..=max_lag {
        let dot: f64 = (0..window)
            .map(|i| input[base + i - lag] as f64 * out[base + i] as f64)
            .sum();
        if dot > best_corr {
            best_corr = dot;
            best_at = lag;
        }
    }
    best_at
}

pub fn cents(got: f64, want: f64) -> f64 {
    1200.0 * (got / want).log2()
}

/// "12.3c", or "--" where the measurement has no reading.
pub fn cents_text(got: f64, want: f64) -> String {
    if got > 0.0 {
        format!("{:.1}c", cents(got, want))
    } else {
        "--".to_string()
    }
}
