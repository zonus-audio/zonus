//! Monophonic pitch detection for the tuner, the octaver's read-out, the harmoniser and the whammy
//! (C++ `dsp::PitchTracker`): the McLeod Pitch Method (the normalised square difference function
//! with key-maximum peak picking, which takes the fundamental's period rather than a louder
//! harmonic's), its autocorrelation through an FFT; optionally refined from the fundamental's phase
//! advance from one analysis to the next, believed only where MPM agrees with it.
//!
//! Class B: the FFT is `realfft`, the inverse
//! normalised by the size.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

/// The analysis window: a couple of periods of the lowest note (25 Hz at 48 kHz is 1920 samples).
const WINDOW: usize = 4096;
/// Detections come every hop (about 47 a second at 48 kHz).
const HOP: usize = 1024;
/// At least twice the window, so the autocorrelation is linear rather than circular.
const FFT_SIZE: usize = 8192;
const MIN_HZ: f64 = 25.0;
const MAX_HZ: f64 = 1500.0;
/// The clarity a reading must reach, and how long a good one survives once it drops below.
const CLARITY_GATE: f32 = 0.6;
const HOLD_SECONDS: f64 = 0.25;
/// The phase refinement: how long its readings are averaged, when two analyses are the same note,
/// and how far it may move MPM's reading.
const PHASE_AVERAGE_SECONDS: f64 = 0.2;
const SAME_NOTE_CENTS: f64 = 30.0;
const MAX_PHASE_FRAMES: usize = 64;
const MIN_PHASE_FRAMES: usize = 3;
const MAX_REFINE_CENTS: f64 = 15.0;
const MAX_PHASE_SPREAD_CENTS: f64 = 20.0;

pub struct PitchTracker {
    sr: f64,
    forward: Option<Arc<dyn RealToComplex<f32>>>,
    inverse: Option<Arc<dyn ComplexToReal<f32>>>,
    ring: Vec<f32>,
    ring_write: usize,
    since_hop: usize,
    window: Vec<f32>,
    prefix: Vec<f32>,
    padded: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    nsdf: Vec<f32>,
    hold: i32,
    refine: bool,
    hann: Vec<f32>,
    last_phase: f64,
    last_coarse_hz: f64,
    have_last_phase: bool,
    phase_hz: [f64; MAX_PHASE_FRAMES],
    phase_frames: usize,
    phase_count: usize,
    phase_write: usize,
    frequency: f32,
    clarity: f32,
}

impl Default for PitchTracker {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            forward: None,
            inverse: None,
            ring: Vec::new(),
            ring_write: 0,
            since_hop: 0,
            window: Vec::new(),
            prefix: Vec::new(),
            padded: Vec::new(),
            spectrum: Vec::new(),
            scratch: Vec::new(),
            nsdf: Vec::new(),
            hold: 0,
            refine: false,
            hann: Vec::new(),
            last_phase: 0.0,
            last_coarse_hz: 0.0,
            have_last_phase: false,
            phase_hz: [0.0; MAX_PHASE_FRAMES],
            phase_frames: 9,
            phase_count: 0,
            phase_write: 0,
            frequency: 0.0,
            clarity: 0.0,
        }
    }
}

impl PitchTracker {
    /// Sizes the window and the FFT for `sample_rate`. Allocates: not on the audio thread.
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        let mut planner = RealFftPlanner::<f32>::new();
        let forward = planner.plan_fft_forward(FFT_SIZE);
        let inverse = planner.plan_fft_inverse(FFT_SIZE);
        let scratch = forward.get_scratch_len().max(inverse.get_scratch_len());
        self.spectrum = forward.make_output_vec();
        self.scratch = vec![Complex::default(); scratch];
        self.forward = Some(forward);
        self.inverse = Some(inverse);
        self.ring = vec![0.0; WINDOW];
        self.window = vec![0.0; WINDOW];
        self.prefix = vec![0.0; WINDOW + 1];
        self.padded = vec![0.0; FFT_SIZE];
        self.nsdf = vec![0.0; WINDOW];
        self.hann = (0..WINDOW)
            .map(|i| {
                0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (WINDOW - 1) as f64).cos() as f32
            })
            .collect();
        self.phase_frames = ((PHASE_AVERAGE_SECONDS * self.sr / HOP as f64).round() as usize)
            .clamp(1, MAX_PHASE_FRAMES);
        self.have_last_phase = false;
        self.phase_count = 0;
        self.phase_write = 0;
        self.ring_write = 0;
        self.since_hop = 0;
        self.hold = 0;
        self.frequency = 0.0;
        self.clarity = 0.0;
    }

    pub fn reset(&mut self) {
        self.ring.iter_mut().for_each(|v| *v = 0.0);
        self.ring_write = 0;
        self.since_hop = 0;
        self.hold = 0;
        self.have_last_phase = false;
        self.phase_count = 0;
        self.phase_write = 0;
        self.frequency = 0.0;
        self.clarity = 0.0;
    }

    /// Refine each reading from the fundamental's phase; off by default, and only the tuner asks.
    pub fn set_phase_refinement(&mut self, refine: bool) {
        self.refine = refine;
    }

    /// The fundamental, Hz, or 0 when nothing is confidently pitched.
    pub fn frequency(&self) -> f32 {
        self.frequency
    }

    /// How clearly the signal is pitched, 0..1 (the NSDF at the chosen peak).
    pub fn clarity(&self) -> f32 {
        self.clarity
    }

    /// One block of mono samples; a detection each time a hop's worth has arrived.
    pub fn process(&mut self, mono: &[f32]) {
        if self.ring.is_empty() {
            return;
        }
        for &x in mono {
            self.ring[self.ring_write] = x;
            self.ring_write = (self.ring_write + 1) % WINDOW;
            self.since_hop += 1;
            if self.since_hop >= HOP {
                self.since_hop = 0;
                self.detect();
            }
        }
    }

    fn lose(&mut self) {
        self.have_last_phase = false;
        self.phase_count = 0;
        self.phase_write = 0;
        self.hold -= 1;
        if self.hold <= 0 {
            self.frequency = 0.0;
            self.clarity = 0.0;
            self.hold = 0;
        }
    }

    fn refine_from_phase(&mut self, coarse_hz: f64) -> f64 {
        use std::f64::consts::{PI, TAU};
        let w0 = TAU * coarse_hz / self.sr;
        let centre = 0.5 * (WINDOW - 1) as f64;
        let step = (w0.cos(), (-w0).sin());
        let mut z = ((w0 * centre).cos(), (w0 * centre).sin());
        let (mut ar, mut ai) = (0.0f64, 0.0f64);
        for i in 0..WINDOW {
            let v = f64::from(self.window[i] * self.hann[i]);
            ar += v * z.0;
            ai += v * z.1;
            z = (z.0 * step.0 - z.1 * step.1, z.0 * step.1 + z.1 * step.0);
        }
        let phase = ai.atan2(ar);
        let same_note = self.have_last_phase
            && (1200.0 * (coarse_hz / self.last_coarse_hz).log2()).abs() < SAME_NOTE_CENTS;
        if same_note {
            let mut dev = phase - self.last_phase - w0 * HOP as f64;
            dev -= TAU * ((dev + PI) / TAU).floor();
            self.phase_hz[self.phase_write] = (w0 + dev / HOP as f64) * self.sr / TAU;
            self.phase_write = (self.phase_write + 1) % self.phase_frames;
            self.phase_count = (self.phase_count + 1).min(self.phase_frames);
        } else {
            self.phase_count = 0;
            self.phase_write = 0;
        }
        self.last_phase = phase;
        self.last_coarse_hz = coarse_hz;
        self.have_last_phase = true;
        if self.phase_count < MIN_PHASE_FRAMES {
            return coarse_hz;
        }
        let readings = &self.phase_hz[..self.phase_count];
        let mean = readings.iter().sum::<f64>() / readings.len() as f64;
        let sq: f64 = readings
            .iter()
            .map(|h| (1200.0 * (h / mean).log2()).powi(2))
            .sum();
        let spread = (sq / (readings.len() - 1) as f64).sqrt();
        let off = 1200.0 * (mean / coarse_hz).log2();
        if off.abs() > MAX_REFINE_CENTS || spread > MAX_PHASE_SPREAD_CENTS {
            coarse_hz
        } else {
            mean
        }
    }

    fn detect(&mut self) {
        for i in 0..WINDOW {
            self.window[i] = self.ring[(self.ring_write + i) % WINDOW];
        }
        let sum_sq: f64 = self
            .window
            .iter()
            .map(|v| f64::from(*v) * f64::from(*v))
            .sum();
        if (sum_sq / WINDOW as f64).sqrt() < 1.0e-4 {
            self.lose();
            return;
        }
        let (Some(forward), Some(inverse)) = (self.forward.clone(), self.inverse.clone()) else {
            return;
        };
        self.padded[..WINDOW].copy_from_slice(&self.window);
        self.padded[WINDOW..].iter_mut().for_each(|v| *v = 0.0);
        if forward
            .process_with_scratch(&mut self.padded, &mut self.spectrum, &mut self.scratch)
            .is_err()
        {
            return;
        }
        // The power spectrum, then back: the autocorrelation (the inverse normalised by the size).
        for c in &mut self.spectrum {
            *c = Complex::new(c.re * c.re + c.im * c.im, 0.0);
        }
        if inverse
            .process_with_scratch(&mut self.spectrum, &mut self.padded, &mut self.scratch)
            .is_err()
        {
            return;
        }
        let norm = 1.0 / FFT_SIZE as f32;
        self.prefix[0] = 0.0;
        for i in 0..WINDOW {
            self.prefix[i + 1] = self.prefix[i] + self.window[i] * self.window[i];
        }
        let total = self.prefix[WINDOW];
        let tau_min = ((self.sr / MAX_HZ).floor() as usize).max(1);
        let tau_max = (WINDOW - 1).min((self.sr / MIN_HZ).ceil() as usize);
        for tau in 0..WINDOW {
            let r = self.padded[tau] * norm;
            let m = self.prefix[WINDOW - tau] + (total - self.prefix[tau]);
            self.nsdf[tau] = if m > 1.0e-9 { 2.0 * r / m } else { 0.0 };
        }
        // Step over the initial lobe.
        let mut start = 1;
        while start < WINDOW && self.nsdf[start] > 0.0 {
            start += 1;
        }
        let start = start.max(tau_min);
        let best = (start..=tau_max)
            .map(|t| self.nsdf[t])
            .fold(0.0f32, f32::max);
        if best <= 0.0 {
            self.lose();
            return;
        }
        // k = 0.9: high, so a harmonic does not fool it.
        let threshold = 0.9 * best;
        let (mut chosen, mut chosen_val) = (None, 0.0f32);
        let (mut in_peak, mut peak_tau, mut peak_val) = (false, 0usize, -1.0f32);
        for tau in start..=tau_max {
            let v = self.nsdf[tau];
            if v > 0.0 && !in_peak {
                in_peak = true;
                peak_tau = tau;
                peak_val = v;
            } else if v > 0.0 && in_peak {
                if v > peak_val {
                    peak_val = v;
                    peak_tau = tau;
                }
            } else if v <= 0.0 && in_peak {
                in_peak = false;
                if peak_val >= threshold {
                    chosen = Some(peak_tau);
                    chosen_val = peak_val;
                    break;
                }
            }
        }
        if chosen.is_none() && in_peak && peak_val >= threshold {
            chosen = Some(peak_tau);
            chosen_val = peak_val;
        }
        let Some(ct) = chosen.filter(|t| *t > 0) else {
            self.lose();
            return;
        };
        let mut tau = ct as f64;
        if ct < WINDOW - 1 {
            let (a, b, c) = (self.nsdf[ct - 1], self.nsdf[ct], self.nsdf[ct + 1]);
            let denom = a - 2.0 * b + c;
            if denom.abs() > 1.0e-9 {
                tau = ct as f64 + 0.5 * f64::from(a - c) / f64::from(denom);
            }
        }
        let hz = self.sr / tau;
        if !(MIN_HZ..=MAX_HZ).contains(&hz) || chosen_val < CLARITY_GATE {
            self.lose();
            return;
        }
        self.frequency = if self.refine {
            self.refine_from_phase(hz)
        } else {
            hz
        } as f32;
        self.clarity = chosen_val;
        self.hold = ((HOLD_SECONDS * self.sr / HOP as f64).round() as i32).max(1);
    }
}

/// Scientific pitch for a frequency ("A2", "C#4"; middle C is C4), and how far off it is, cents
/// (C++ `pitchname::noteName`); "-" for no frequency.
pub fn note_name(hz: f32, ref_a: f32) -> (String, i32) {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    if hz <= 0.0 {
        return ("-".into(), 0);
    }
    let midi = 69.0 + 12.0 * (hz / ref_a).log2();
    let nearest = midi.round() as i32;
    let cents = ((midi - nearest as f32) * 100.0).round() as i32;
    let n = nearest.clamp(0, 127);
    (format!("{}{}", NAMES[(n % 12) as usize], n / 12 - 1), cents)
}
