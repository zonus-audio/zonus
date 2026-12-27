//! Every open string at once: the tuner's poly mode (C++ `dsp::PolyTuner`, whose header carries the
//! reasoning). Each string is looked for only in a narrow band around the frequency the tuning says
//! it should have; its frequency comes from the phase advance of its peak bin between two analyses
//! an eighth of a window apart, averaged over `AVERAGE_SECONDS`; a string counts as heard only when
//! its peak is larger than what the heard strings below it predict there (a lower string's
//! harmonic lands on a higher string's note), with hysteresis, a prominence over the lower quartile
//! of its surroundings, a gate, a floor against the loudest string, and a few analyses in a row.
//!
//! Real-time safe once `prepare` has run: `set_strings` and `process` write only into what it
//! sized. The FFT is `realfft` (class B: what the editor shows).

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

use super::tunings::MAX_STRINGS;

pub const BAND_CENTS: f32 = 60.0;
pub const SHARED_CENTS: f32 = 25.0;
pub const MAX_HARMONIC: usize = 12;
pub const ENVELOPE_EXPONENT: f32 = 1.0;
pub const ENTER_MARGIN: f32 = 1.25;
pub const STAY_MARGIN: f32 = 1.1;
pub const GATE_DB: f32 = -60.0;
pub const RELATIVE_FLOOR_DB: f32 = -40.0;
pub const PROMINENCE: f32 = 6.0;
pub const PROMINENCE_BINS: usize = 12;
pub const CONFIRM_FRAMES: i32 = 3;
pub const AVERAGE_SECONDS: f64 = 0.75;
pub const SHARED_AVERAGE_SECONDS: f64 = 1.5;
pub const HOLD_SECONDS: f64 = 0.3;
pub const BINS_PER_SPACING: f32 = 5.0;
pub const ONSET_JUMP: f32 = 1.5;
pub const RETUNE_CENTS: f32 = 5.0;
pub const RETUNE_SPREAD: f32 = 3.0;
pub const MIN_WINDOW_SECONDS: f64 = 0.3;
pub const MAX_WINDOW_SECONDS: f64 = 0.6;

const MAX_SIZES: usize = 3;
const MAX_AVERAGE: usize = 64;

/// One string's reading.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    pub heard: bool,
    /// The averaged frequency; 0 when not heard.
    pub hz: f32,
    /// Against `target_hz`; 0 when not heard.
    pub cents: f32,
    /// The partial's amplitude, linear.
    pub level: f32,
    pub target_hz: f32,
    /// A lower string's harmonic lies on this string's target.
    pub shared: bool,
}

fn cents_between(hz: f32, target: f32) -> f32 {
    1200.0 * (hz / target).log2()
}

fn wrap_pi(a: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    a - TAU * ((a + PI) / TAU).floor()
}

/// Decibels as a gain, silence at -100 dB and below.
fn db_to_gain(db: f32) -> f32 {
    if db > -100.0 {
        10.0f32.powf(db * 0.05)
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Debug)]
struct StringState {
    target: f32,
    bin_lo: usize,
    bin_hi: usize,
    shared: bool,
    /// Lower string t's partial m landing here, 0 for none.
    harmonic_of: [usize; MAX_STRINGS],
    /// ...and the clean partial p of t it is predicted from.
    measured_at: [usize; MAX_STRINGS],
    /// This string's partials no other string shares.
    clean: [bool; MAX_HARMONIC + 1],
    amp: f32,
    present_now: bool,
    history: [f32; MAX_AVERAGE],
    history_count: usize,
    history_write: usize,
    last_amp: f32,
    was_present: bool,
    since_onset: usize,
    confirm: i32,
    hold_left: i32,
    heard: bool,
}

impl Default for StringState {
    fn default() -> Self {
        Self {
            target: 0.0,
            bin_lo: 0,
            bin_hi: 0,
            shared: false,
            harmonic_of: [0; MAX_STRINGS],
            measured_at: [0; MAX_STRINGS],
            clean: [false; MAX_HARMONIC + 1],
            amp: 0.0,
            present_now: false,
            history: [0.0; MAX_AVERAGE],
            history_count: 0,
            history_write: 0,
            last_amp: 0.0,
            was_present: false,
            since_onset: 0,
            confirm: 0,
            hold_left: 0,
            heard: false,
        }
    }
}

impl StringState {
    /// The mean of the per-hop readings: the total phase advance over the window.
    fn average(&self) -> f32 {
        if self.history_count == 0 {
            return 0.0;
        }
        let sum: f64 = self.history[..self.history_count]
            .iter()
            .map(|&h| f64::from(h))
            .sum();
        (sum / self.history_count as f64) as f32
    }

    /// The readings' standard deviation, cents.
    fn spread_cents(&self, average: f32) -> f32 {
        if self.history_count < 2 || average <= 0.0 {
            return 0.0;
        }
        let sq: f64 = self.history[..self.history_count]
            .iter()
            .map(|&h| f64::from(cents_between(h, average)).powi(2))
            .sum();
        (sq / (self.history_count - 1) as f64).sqrt() as f32
    }
}

pub struct PolyTuner {
    sr: f64,
    ffts: Vec<Arc<dyn RealToComplex<f32>>>,
    windows: Vec<Vec<f32>>,
    min_order: u32,
    num_sizes: usize,
    active: usize,
    fft_size: usize,
    hop: usize,
    average_frames: usize,
    shared_average_frames: usize,
    hold_frames: i32,
    ring: Vec<f32>,
    input: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    previous: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    ring_write: usize,
    since_hop: usize,
    have_previous: bool,
    targets: [f32; MAX_STRINGS],
    count: usize,
    strings: [StringState; MAX_STRINGS],
    heard_count: usize,
    readings: [Reading; MAX_STRINGS],
}

impl Default for PolyTuner {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            ffts: Vec::new(),
            windows: Vec::new(),
            min_order: 14,
            num_sizes: 1,
            active: 0,
            fft_size: 16384,
            hop: 2048,
            average_frames: 16,
            shared_average_frames: 32,
            hold_frames: 7,
            ring: Vec::new(),
            input: Vec::new(),
            spectrum: Vec::new(),
            previous: Vec::new(),
            scratch: Vec::new(),
            ring_write: 0,
            since_hop: 0,
            have_previous: false,
            targets: [0.0; MAX_STRINGS],
            count: 0,
            strings: [StringState::default(); MAX_STRINGS],
            heard_count: 0,
            readings: [Reading::default(); MAX_STRINGS],
        }
    }
}

impl PolyTuner {
    /// Builds every window size from `MIN_WINDOW_SECONDS` to `MAX_WINDOW_SECONDS` (powers of two)
    /// and sizes every buffer. Not on the audio thread.
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        let order_for = |seconds: f64, sr: f64| {
            let mut order = 10u32;
            while (1usize << order) < (seconds * sr).ceil() as usize && order < 17 {
                order += 1;
            }
            order
        };
        self.min_order = order_for(MIN_WINDOW_SECONDS, self.sr);
        self.num_sizes = ((order_for(MAX_WINDOW_SECONDS, self.sr) - self.min_order + 1) as usize)
            .clamp(1, MAX_SIZES);
        let mut planner = RealFftPlanner::<f32>::new();
        self.ffts.clear();
        self.windows.clear();
        let mut scratch = 0;
        for i in 0..self.num_sizes {
            let n = 1usize << (self.min_order as usize + i);
            let fft = planner.plan_fft_forward(n);
            scratch = scratch.max(fft.get_scratch_len());
            self.ffts.push(fft);
            self.windows.push(
                (0..n)
                    .map(|k| 0.5 - 0.5 * (std::f64::consts::TAU * k as f64 / n as f64).cos() as f32)
                    .collect(),
            );
        }
        let largest = 1usize << (self.min_order as usize + self.num_sizes - 1);
        self.ring = vec![0.0; largest];
        self.input = vec![0.0; largest];
        self.spectrum = vec![Complex::default(); largest / 2 + 1];
        self.previous = vec![Complex::default(); largest / 2 + 1];
        self.scratch = vec![Complex::default(); scratch];
        self.rebuild_strings();
        self.reset();
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.ring_write = 0;
        self.since_hop = 0;
        self.have_previous = false;
        for (st, r) in self.strings.iter_mut().zip(&mut self.readings) {
            st.amp = 0.0;
            st.present_now = false;
            st.history_count = 0;
            st.history_write = 0;
            st.confirm = 0;
            st.hold_left = 0;
            st.heard = false;
            st.last_amp = 0.0;
            st.was_present = false;
            st.since_onset = 0;
            r.heard = false;
            r.hz = 0.0;
            r.level = 0.0;
        }
        self.heard_count = 0;
    }

    /// The fundamentals to listen for, lowest string first, Hz: a comparison when nothing changed,
    /// every reading reset when something did.
    pub fn set_strings(&mut self, hz: &[f32]) {
        let n = hz.len().min(MAX_STRINGS);
        if n == self.count && hz[..n] == self.targets[..n] {
            return;
        }
        self.count = n;
        for (s, t) in self.targets.iter_mut().enumerate() {
            *t = if s < n { hz[s] } else { 0.0 };
        }
        self.rebuild_strings();
        self.reset();
    }

    pub fn num_strings(&self) -> usize {
        self.count
    }

    /// How many strings are heard now.
    pub fn num_heard(&self) -> usize {
        self.heard_count
    }

    pub fn window_size(&self) -> usize {
        self.fft_size
    }

    pub fn hop_size(&self) -> usize {
        self.hop
    }

    /// String `s`'s reading, its cents against its target when heard.
    pub fn reading(&self, s: usize) -> Reading {
        let Some(mut r) = self.readings.get(s).copied() else {
            return Reading::default();
        };
        if r.heard && r.hz > 0.0 && r.target_hz > 0.0 {
            r.cents = cents_between(r.hz, r.target_hz);
        } else {
            r.heard = false;
        }
        r
    }

    fn rebuild_strings(&mut self) {
        let count = self.count;
        let mut closest = if count > 0 { self.targets[0] } else { 1000.0 };
        for s in 1..count {
            closest = closest.min(self.targets[s] - self.targets[s - 1]);
        }
        let wanted = if closest > 0.0 {
            f64::from(BINS_PER_SPACING) * self.sr / f64::from(closest)
        } else {
            0.0
        };
        self.active = 0;
        while self.active + 1 < self.num_sizes
            && ((1usize << (self.min_order as usize + self.active)) as f64) < wanted
        {
            self.active += 1;
        }
        self.fft_size = 1 << (self.min_order as usize + self.active);
        self.hop = self.fft_size / 8;
        let frames = |seconds: f64| {
            ((seconds * self.sr / self.hop as f64).round() as usize).clamp(1, MAX_AVERAGE)
        };
        self.average_frames = frames(AVERAGE_SECONDS);
        self.shared_average_frames = frames(SHARED_AVERAGE_SECONDS);
        self.hold_frames = ((HOLD_SECONDS * self.sr / self.hop as f64).round() as i32).max(1);

        let bin_hz = (self.sr / self.fft_size as f64) as f32;
        let span = 2.0f32.powf(BAND_CENTS / 1200.0);
        let top = (self.fft_size / 2 - 2) as i64;
        let sr = self.sr as f32;
        for s in 0..MAX_STRINGS {
            let mut st = StringState {
                target: if s < count { self.targets[s] } else { 0.0 },
                ..StringState::default()
            };
            if st.target > 0.0 {
                st.bin_lo = ((st.target / span / bin_hz).floor() as i64).clamp(1, top) as usize;
                st.bin_hi = ((st.target * span / bin_hz).ceil() as i64).clamp(st.bin_lo as i64, top)
                    as usize;
                for p in 1..=MAX_HARMONIC {
                    let hz = p as f32 * st.target;
                    let mut clean = hz < 0.45 * sr;
                    for u in 0..count {
                        if !clean || u == s {
                            continue;
                        }
                        for q in 1..=MAX_HARMONIC {
                            if (cents_between(hz, q as f32 * self.targets[u])).abs()
                                < 1.5 * BAND_CENTS
                            {
                                clean = false;
                                break;
                            }
                        }
                    }
                    st.clean[p] = clean;
                }
            }
            self.strings[s] = st;
        }
        for s in 0..count {
            if self.strings[s].target <= 0.0 {
                continue;
            }
            for t in 0..s {
                let lower = self.targets[t];
                if lower <= 0.0 {
                    continue;
                }
                for m in 2..=MAX_HARMONIC {
                    let c = cents_between(m as f32 * lower, self.strings[s].target).abs();
                    if c >= BAND_CENTS {
                        continue;
                    }
                    let clean = self.strings[t].clean;
                    let mut from = 1;
                    for d in 1..MAX_HARMONIC {
                        if m > d && clean[m - d] {
                            from = m - d;
                            break;
                        }
                        if m + d <= MAX_HARMONIC && clean[m + d] {
                            from = m + d;
                            break;
                        }
                    }
                    let st = &mut self.strings[s];
                    st.harmonic_of[t] = m;
                    st.shared = st.shared || c < SHARED_CENTS;
                    st.measured_at[t] = from;
                    break;
                }
            }
        }
        for (st, r) in self.strings.iter().zip(&mut self.readings) {
            r.target_hz = st.target;
            r.shared = st.shared;
        }
    }

    /// The largest bin within the band around `hz`, as a partial amplitude.
    fn peak_amplitude(&self, hz: f32) -> f32 {
        let bin_hz = (self.sr / self.fft_size as f64) as f32;
        let span = 2.0f32.powf(BAND_CENTS / 1200.0);
        let top = (self.fft_size / 2 - 2) as i64;
        let lo = ((hz / span / bin_hz).floor() as i64).clamp(1, top) as usize;
        let hi = ((hz * span / bin_hz).ceil() as i64).clamp(lo as i64, top) as usize;
        let best = (lo..=hi).fold(0.0f32, |b, k| b.max(self.spectrum[k].norm_sqr()));
        best.sqrt() * 4.0 / self.fft_size as f32
    }

    /// One block of mono samples.
    pub fn process(&mut self, mono: &[f32]) {
        if self.ffts.is_empty() || self.count == 0 {
            return;
        }
        let ring_size = self.ring.len();
        for &x in mono {
            self.ring[self.ring_write] = x;
            self.ring_write = (self.ring_write + 1) % ring_size;
            self.since_hop += 1;
            if self.since_hop >= self.hop {
                self.since_hop = 0;
                self.analyse();
            }
        }
    }

    fn analyse(&mut self) {
        let n = self.fft_size;
        let ring_size = self.ring.len();
        let start = self.ring_write + ring_size - n;
        let window = &self.windows[self.active];
        for i in 0..n {
            self.input[i] = self.ring[(start + i) % ring_size] * window[i];
        }
        let _ = self.ffts[self.active].process_with_scratch(
            &mut self.input[..n],
            &mut self.spectrum[..n / 2 + 1],
            &mut self.scratch,
        );
        let mag = |sp: &[Complex<f32>], k: usize| sp[k].norm();
        let to_amp = 4.0 / n as f32;
        let gate = db_to_gain(GATE_DB);
        let last_bin = n / 2;
        let mut fine = [0.0f32; MAX_STRINGS];
        let mut fine_valid = [false; MAX_STRINGS];

        // Pass 1: each string's peak, lowest first, judged against the strings below.
        for s in 0..self.count {
            if self.strings[s].target <= 0.0 {
                self.strings[s].present_now = false;
                self.strings[s].amp = 0.0;
                continue;
            }
            let (lo, hi) = (self.strings[s].bin_lo, self.strings[s].bin_hi);
            let sp = &self.spectrum;
            let mut k = lo;
            let mut best = mag(sp, k);
            for b in lo + 1..=hi {
                let m = mag(sp, b);
                if m > best {
                    best = m;
                    k = b;
                }
            }
            let amp = best * to_amp;
            let local_max = best >= mag(sp, k - 1) && best >= mag(sp, k + 1);
            let mut around = [0.0f32; 2 * PROMINENCE_BINS + 1];
            let mut cnt = 0;
            for b in
                k.saturating_sub(PROMINENCE_BINS).max(1)..=(k + PROMINENCE_BINS).min(last_bin - 1)
            {
                around[cnt] = mag(sp, b);
                cnt += 1;
            }
            let q = cnt / 4;
            around[..cnt].select_nth_unstable_by(q, |a, b| a.total_cmp(b));
            let prominent = best >= PROMINENCE * around[q];
            let mut predicted = 0.0f32;
            for t in 0..s {
                let m = self.strings[s].harmonic_of[t];
                if m == 0 {
                    continue;
                }
                let p = self.strings[s].measured_at[t];
                let ap = if p == 1 {
                    self.strings[t].amp
                } else {
                    self.peak_amplitude(p as f32 * self.strings[t].target)
                };
                predicted += ap * (p as f32 / m as f32).powf(ENVELOPE_EXPONENT);
            }
            let st = &mut self.strings[s];
            st.amp = amp;
            let margin = if st.heard { STAY_MARGIN } else { ENTER_MARGIN };
            st.present_now = local_max && prominent && amp >= gate && amp > margin * predicted;
            if self.have_previous {
                use std::f64::consts::TAU;
                let now = f64::from(self.spectrum[k].im).atan2(f64::from(self.spectrum[k].re));
                let then = f64::from(self.previous[k].im).atan2(f64::from(self.previous[k].re));
                let dev = wrap_pi(now - then - TAU * k as f64 * self.hop as f64 / n as f64);
                let bins = dev * n as f64 / (TAU * self.hop as f64);
                fine[s] = ((k as f64 + bins) * self.sr / n as f64) as f32;
                fine_valid[s] = bins.abs() <= 1.0;
            }
        }

        // Pass 2: the floor against the loudest string, then each string's own history.
        let loudest = self.strings[..self.count]
            .iter()
            .filter(|st| st.present_now)
            .fold(0.0f32, |m, st| m.max(st.amp));
        let floor = loudest * db_to_gain(RELATIVE_FLOOR_DB);
        let mut heard_now = 0;
        let window_hops = n / self.hop;
        for s in 0..self.count {
            let (avg_frames, shared_frames, hold_frames) = (
                self.average_frames,
                self.shared_average_frames,
                self.hold_frames,
            );
            let st = &mut self.strings[s];
            let present = st.present_now && st.amp >= floor && fine_valid[s];
            if present {
                if !st.was_present || st.amp > ONSET_JUMP * st.last_amp {
                    st.since_onset = 0;
                } else {
                    st.since_onset += 1;
                    if st.since_onset == window_hops {
                        st.history_count = 0;
                        st.history_write = 0;
                    }
                }
                if !st.shared && st.history_count > 0 {
                    let mean = st.average();
                    let limit = RETUNE_CENTS.max(RETUNE_SPREAD * st.spread_cents(mean));
                    if cents_between(fine[s], mean).abs() > limit {
                        st.history_count = 0;
                        st.history_write = 0;
                        st.since_onset = 0;
                    }
                }
                let frames = if st.shared { shared_frames } else { avg_frames };
                st.history[st.history_write] = fine[s];
                st.history_write = (st.history_write + 1) % frames;
                st.history_count = frames.min(st.history_count + 1);
                st.confirm += 1;
                if st.confirm >= CONFIRM_FRAMES {
                    st.heard = true;
                    st.hold_left = hold_frames;
                }
            } else {
                st.confirm = 0;
                st.since_onset = 0;
                if st.heard {
                    st.hold_left -= 1;
                    if st.hold_left <= 0 {
                        st.heard = false;
                        st.history_count = 0;
                        st.history_write = 0;
                    }
                }
            }
            let r = &mut self.readings[s];
            if st.heard && st.history_count > 0 {
                r.hz = st.average();
                r.level = st.amp;
                r.heard = true;
            } else if !st.heard {
                r.heard = false;
                r.hz = 0.0;
                r.level = 0.0;
            }
            st.was_present = present;
            st.last_amp = st.amp;
            heard_now += usize::from(st.heard);
        }
        self.heard_count = heard_now;
        let len = n / 2 + 1;
        self.previous[..len].copy_from_slice(&self.spectrum[..len]);
        self.have_previous = true;
    }
}
