//! A stereo delay with feedback, ping-pong, a right-channel offset and a high- and low-cut in the
//! feedback path. Ported from `devices/src/device/DelayDevice.cpp` (tempo sync is the host's and is
//! not here: the time is given in milliseconds).
//!
//! The line is linearly interpolated and the time glides to a new value over `TIME_GLIDE_SECONDS`
//! (a linear ramp), so a moved time is a pitch glide rather than a click.

use std::f64::consts::PI;

const TIME_GLIDE_SECONDS: f64 = 0.06;
pub const MAX_DELAY_SECONDS: f64 = 4.0;
const LOW_CUT_OFF_HZ: f32 = 20.5;
const HIGH_CUT_OFF_HZ: f32 = 19500.0;

/// A linear ramp to a target over a fixed number of steps.
#[derive(Clone, Default)]
struct Ramp {
    current: f32,
    target: f32,
    step: f32,
    countdown: i32,
    steps: i32,
}

impl Ramp {
    fn reset(&mut self, sample_rate: f64, seconds: f64) {
        self.steps = (seconds * sample_rate).floor() as i32;
        self.set_current_and_target(self.target);
    }

    fn set_current_and_target(&mut self, v: f32) {
        self.target = v;
        self.current = v;
        self.countdown = 0;
    }

    fn set_target(&mut self, v: f32) {
        if v == self.target {
            return;
        }
        if self.steps <= 0 {
            self.set_current_and_target(v);
            return;
        }
        self.target = v;
        self.countdown = self.steps;
        self.step = (self.target - self.current) / self.countdown as f32;
    }

    fn next(&mut self) -> f32 {
        if self.countdown <= 0 {
            return self.target;
        }
        self.countdown -= 1;
        if self.countdown > 0 {
            self.current += self.step;
        } else {
            self.current = self.target;
        }
        self.current
    }
}

/// A second-order section, transposed direct form II.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    s1: f32,
    s2: f32,
}

impl Biquad {
    fn high_pass(sr: f64, freq: f32) -> [f32; 5] {
        let n = (PI * f64::from(freq) / sr).tan();
        let n2 = n * n;
        let inv_q = std::f64::consts::SQRT_2; // Q = 1/sqrt(2)
        let c1 = 1.0 / (1.0 + inv_q * n + n2);
        [
            (c1) as f32,
            (c1 * -2.0) as f32,
            (c1) as f32,
            (c1 * 2.0 * (n2 - 1.0)) as f32,
            (c1 * (1.0 - inv_q * n + n2)) as f32,
        ]
    }

    fn low_pass(sr: f64, freq: f32) -> [f32; 5] {
        let n = 1.0 / (PI * f64::from(freq) / sr).tan();
        let n2 = n * n;
        let inv_q = std::f64::consts::SQRT_2;
        let c1 = 1.0 / (1.0 + inv_q * n + n2);
        [
            (c1) as f32,
            (c1 * 2.0) as f32,
            (c1) as f32,
            (c1 * 2.0 * (1.0 - n2)) as f32,
            (c1 * (1.0 - inv_q * n + n2)) as f32,
        ]
    }

    fn set(&mut self, c: [f32; 5]) {
        [self.b0, self.b1, self.b2, self.a1, self.a2] = c;
    }

    fn reset(&mut self) {
        self.s1 = 0.0;
        self.s2 = 0.0;
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.s1;
        self.s1 = self.b1 * x - self.a1 * y + self.s2;
        self.s2 = self.b2 * x - self.a2 * y;
        y
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// The delay time of the left channel, ms.
    pub time_ms: f32,
    pub feedback: f32,
    pub mix: f32,
    /// What multiplies the dry: normally `1 - mix`, 0 when the dry is muted.
    pub dry_coeff: f32,
    pub ping_pong: bool,
    /// Percent of the time, applied to the right channel only (-50..50).
    pub offset_percent: f32,
    pub low_cut_hz: f32,
    pub high_cut_hz: f32,
    /// 0..1: a tape machine's wow and flutter on the read and its saturation on the repeats; 0 is
    /// the clean delay exactly. Not in the C++ device: Zonus has no tape delay to port, so this is
    /// written here.
    pub tape: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            time_ms: 300.0,
            feedback: 0.35,
            mix: 0.3,
            dry_coeff: 0.7,
            ping_pong: false,
            offset_percent: 0.0,
            low_cut_hz: 20.0,
            high_cut_hz: 20000.0,
            tape: 0.0,
        }
    }
}

/// The wow (a slow drift) and the flutter (a faster wobble) at full tape, as fractions of the time.
const WOW_HZ: f64 = 0.55;
const WOW_DEPTH: f32 = 0.004;
const FLUTTER_HZ: f64 = 6.3;
const FLUTTER_DEPTH: f32 = 0.0009;

#[derive(Clone)]
pub struct StereoDelay {
    sr: f64,
    lines: [Vec<f32>; 2],
    write: [usize; 2],
    delay: [Ramp; 2],
    low_cut: [Biquad; 2],
    high_cut: [Biquad; 2],
    was_filtering: bool,
    snap_time: bool,
    tape_phase: [f64; 2],
}

impl Default for StereoDelay {
    fn default() -> Self {
        Self {
            sr: 48000.0,
            lines: [Vec::new(), Vec::new()],
            write: [0; 2],
            delay: Default::default(),
            low_cut: Default::default(),
            high_cut: Default::default(),
            was_filtering: false,
            snap_time: true,
            tape_phase: [0.0; 2],
        }
    }
}

impl StereoDelay {
    /// Sizes the lines for the longest time; the only call that allocates.
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = sample_rate;
        let size = (sample_rate * MAX_DELAY_SECONDS) as usize + 2 + 1;
        for l in &mut self.lines {
            *l = vec![0.0; size];
        }
        self.write = [0; 2];
        for d in &mut self.delay {
            d.reset(sample_rate, TIME_GLIDE_SECONDS);
        }
        for f in self.low_cut.iter_mut().chain(&mut self.high_cut) {
            f.reset();
        }
        self.was_filtering = false;
        // The time as given on the first block, not a glide from a default: preparing is not moving
        // the control.
        self.snap_time = true;
    }

    /// Sets the time and the filters for the next samples; call once per block (or piece).
    pub fn update(&mut self, s: &Settings) {
        let max_samples = (self.sr * MAX_DELAY_SECONDS) as f32;
        let to_samples = self.sr as f32 * 0.001;
        let off = s.offset_percent.clamp(-50.0, 50.0) * 0.01;
        let target_l = (s.time_ms * to_samples).clamp(1.0, max_samples);
        let target_r = (s.time_ms * (1.0 + off) * to_samples).clamp(1.0, max_samples);
        if self.snap_time {
            self.delay[0].set_current_and_target(target_l);
            self.delay[1].set_current_and_target(target_r);
            self.snap_time = false;
        } else {
            self.delay[0].set_target(target_l);
            self.delay[1].set_target(target_r);
        }
        let filtering = s.low_cut_hz > LOW_CUT_OFF_HZ || s.high_cut_hz < HIGH_CUT_OFF_HZ;
        if filtering {
            if !self.was_filtering {
                for f in self.low_cut.iter_mut().chain(&mut self.high_cut) {
                    f.reset();
                }
            }
            let top = (self.sr * 0.45) as f32;
            let hp = Biquad::high_pass(self.sr, s.low_cut_hz.clamp(20.0, top));
            let lp = Biquad::low_pass(self.sr, s.high_cut_hz.clamp(20.0, top));
            for ch in 0..2 {
                self.low_cut[ch].set(hp); // "low cut" = a high-pass
                self.high_cut[ch].set(lp);
            }
        }
        self.was_filtering = filtering;
    }

    /// The delayed sample of `ch`, `delay` samples back, linearly interpolated; the line's write
    /// head has not yet taken this sample (pop, then push).
    fn pop(&self, ch: usize, delay: f32) -> f32 {
        let line = &self.lines[ch];
        let size = line.len();
        let whole = delay.floor();
        let frac = delay - whole;
        let back = whole as usize;
        // The newest sample in the line is one behind the write head.
        let at = |k: usize| line[(self.write[ch] + size - 1 - (k - 1).min(size - 1)) % size];
        let newer = at(back.max(1));
        let older = at(back + 1);
        newer + frac * (older - newer)
    }

    fn push(&mut self, ch: usize, x: f32) {
        let size = self.lines[ch].len();
        self.lines[ch][self.write[ch]] = x;
        self.write[ch] = (self.write[ch] + 1) % size;
    }

    /// One stereo sample, in place.
    pub fn process_frame(&mut self, io: &mut [f32; 2], s: &Settings) {
        let filtering = self.was_filtering;
        let tape = s.tape.clamp(0.0, 1.0);
        let wobble = if tape > 0.0 {
            let w = (self.tape_phase[0] * std::f64::consts::TAU).sin() as f32 * WOW_DEPTH
                + (self.tape_phase[1] * std::f64::consts::TAU).sin() as f32 * FLUTTER_DEPTH;
            for (p, hz) in self.tape_phase.iter_mut().zip([WOW_HZ, FLUTTER_HZ]) {
                *p = (*p + hz / self.sr).fract();
            }
            1.0 + tape * w
        } else {
            1.0
        };
        let echo_l = {
            let d = self.delay[0].next() * wobble;
            let e = self.pop(0, d);
            if filtering {
                self.high_cut[0].process(self.low_cut[0].process(e))
            } else {
                e
            }
        };
        let echo_r = {
            let d = self.delay[1].next() * wobble;
            let e = self.pop(1, d);
            if filtering {
                self.high_cut[1].process(self.low_cut[1].process(e))
            } else {
                e
            }
        };
        let (in_l, in_r) = (io[0], io[1]);
        // The tape's repeats saturate on the way back in, so the feedback rounds off instead of
        // clipping; without tape the repeat is the echo exactly.
        let (fb_l, fb_r) = if tape > 0.0 {
            let k = 1.0 + 3.0 * tape;
            ((echo_l * k).tanh() / k, (echo_r * k).tanh() / k)
        } else {
            (echo_l, echo_r)
        };
        // Ping-pong is the whole difference: each side's echo feeds the other side's line.
        self.push(
            0,
            in_l + (if s.ping_pong { fb_r } else { fb_l }) * s.feedback,
        );
        self.push(
            1,
            in_r + (if s.ping_pong { fb_l } else { fb_r }) * s.feedback,
        );
        io[0] = in_l * s.dry_coeff + echo_l * s.mix;
        io[1] = in_r * s.dry_coeff + echo_r * s.mix;
    }
}
