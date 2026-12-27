//! Oversampling by two, four or eight on polyphase IIR half-bands (`polyphase_iir`), cascaded one
//! stage per doubling, with a whole number of samples of latency: the cascade's own delay at DC is
//! fractional, so a first-order Thiran allpass (J.-P. Thiran, "Recursive digital filters with
//! maximally flat group delay", IEEE Trans. Circuit Theory 18(6), 1971) at the base rate, after
//! the way down, makes up the rest. Its coefficient for a delay of `d` samples is
//! `a = (1 - d) / (1 + d)`, the same section as the half-bands' branches use.
//!
//! The latency is the cascade's delay at DC (the interpolators' and the decimators', in base-rate
//! samples) rounded up to a whole sample, plus one sample when there is more than one stage; `d`
//! is that less the stages' exact delay. That is the rule the C++ device's latencies (4, 6 and 6
//! at 2x, 4x and 8x) fit; "the first stage's delay rounded up plus the rest's rounded up" fits
//! them too and cannot be told apart from it by these designs, and "each stage rounded up,
//! summed" (7 at 8x) does not.
//!
//! [`MAX_QUALITY`] is the design the frozen C++ devices oversample with (the saturation and the
//! amp, with an integer latency). It was found from the C++ device's output alone, not from source:
//! the elliptic half-band family fitted to the frozen bundle's
//! impulse response and to its output through a nonlinearity.

use crate::polyphase_iir::{
    Allpass, Decimator, HalfBandSpec, Interpolator, dc_delay, elliptic_coefficients,
};

/// The most doublings a cascade has.
pub const MAX_STAGES: usize = 3;

/// One doubling: the half-band on the way up and the one on the way down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageSpec {
    pub up: HalfBandSpec,
    pub down: HalfBandSpec,
}

const fn spec(sections: usize, transition: f64) -> HalfBandSpec {
    HalfBandSpec {
        sections,
        transition,
    }
}

/// The C++ devices' design, first doubling first: up through 7 sections (transition 0.05 of the
/// doubled rate), down through 6 (0.06); the second doubling up through 5 (0.10), down through 4
/// (0.12); the third (the amp's 8x) up through 4 (0.10), down through 3 (0.12). Latency 4 samples
/// at 2x, 6 at 4x and 6 at 8x, as the C++ reports. The first two were fitted to the saturation,
/// the third to the amp.
pub const MAX_QUALITY: [StageSpec; 3] = [
    StageSpec {
        up: spec(7, 0.05),
        down: spec(6, 0.06),
    },
    StageSpec {
        up: spec(5, 0.10),
        down: spec(4, 0.12),
    },
    StageSpec {
        up: spec(4, 0.10),
        down: spec(3, 0.12),
    },
];

/// The delay of `stages` at DC, in base-rate samples, each stage's on its own.
pub fn stage_delays(stages: &[StageSpec]) -> Vec<f64> {
    stages
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let at = f64::from(2u32 << i);
            (dc_delay(&elliptic_coefficients(s.up)) + dc_delay(&elliptic_coefficients(s.down))) / at
        })
        .collect()
}

/// The whole-sample latency of `stages` and the fractional delay the Thiran section adds to reach
/// it: the cascade's delay at DC rounded up, plus one sample when there is more than one stage.
pub fn latency_of(stages: &[StageSpec]) -> (u32, f64) {
    let exact: f64 = stage_delays(stages).iter().sum();
    let whole = exact.ceil() + if stages.len() > 1 { 1.0 } else { 0.0 };
    (whole as u32, whole - exact)
}

#[derive(Clone, Copy, Debug, Default)]
struct Channel {
    up: [Interpolator; MAX_STAGES],
    down: [Decimator; MAX_STAGES],
    thiran: Allpass,
}

/// An oversampler of a fixed number of channels and stages, with room for blocks of up to
/// `max_frames` base-rate samples; nothing is allocated after [`IirOversampler::new`].
#[derive(Clone, Debug)]
pub struct IirOversampler {
    stages: usize,
    channels: Vec<Channel>,
    buffers: Vec<Vec<f32>>,
    latency: u32,
}

impl IirOversampler {
    pub fn new(stages: &[StageSpec], channels: usize, max_frames: usize) -> Self {
        assert!(
            (1..=MAX_STAGES).contains(&stages.len()),
            "1 to {MAX_STAGES} stages"
        );
        let (latency, fraction) = latency_of(stages);
        let mut channel = Channel {
            thiran: Allpass::new(((1.0 - fraction) / (1.0 + fraction)) as f32),
            ..Channel::default()
        };
        for (i, s) in stages.iter().enumerate() {
            channel.up[i] = Interpolator::new(s.up);
            channel.down[i] = Decimator::new(s.down);
        }
        let factor = 1usize << stages.len();
        Self {
            stages: stages.len(),
            channels: vec![channel; channels],
            buffers: vec![vec![0.0; max_frames.max(1) * factor]; channels],
            latency,
        }
    }

    pub fn factor(&self) -> usize {
        1 << self.stages
    }

    /// The whole-sample delay a pass up and down adds.
    pub fn latency(&self) -> u32 {
        self.latency
    }

    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    /// Every filter's memory cleared.
    pub fn reset(&mut self) {
        for c in &mut self.channels {
            c.up.iter_mut().for_each(Interpolator::reset);
            c.down.iter_mut().for_each(Decimator::reset);
            c.thiran.reset();
        }
    }

    /// Channel `ch`'s `input` raised to the higher rate: the `factor() * input.len()` samples
    /// returned, to be worked on in place and brought down by [`IirOversampler::down`].
    pub fn up(&mut self, ch: usize, input: &[f32]) -> &mut [f32] {
        let factor = self.factor();
        let n = input.len().min(self.buffers[ch].len() / factor);
        let (c, out) = (&mut self.channels[ch], &mut self.buffers[ch]);
        for (i, x) in input[..n].iter().enumerate() {
            raise(
                &mut c.up,
                self.stages,
                0,
                *x,
                &mut out[i * factor..(i + 1) * factor],
            );
        }
        &mut out[..n * factor]
    }

    /// Channel `ch`'s higher-rate samples (as [`IirOversampler::up`] left them, worked on) brought
    /// back down into `output`, through the latency's Thiran section.
    pub fn down(&mut self, ch: usize, output: &mut [f32]) {
        let factor = self.factor();
        let n = output.len().min(self.buffers[ch].len() / factor);
        let (c, high) = (&mut self.channels[ch], &self.buffers[ch]);
        for (i, y) in output[..n].iter_mut().enumerate() {
            let v = lower(
                &mut c.down,
                self.stages,
                0,
                &high[i * factor..(i + 1) * factor],
            );
            *y = c.thiran.tick(v);
        }
    }
}

/// One sample at stage `at`'s rate up through the remaining stages into `out` (`2^(stages - at)`
/// samples, in time order).
fn raise(up: &mut [Interpolator], stages: usize, at: usize, x: f32, out: &mut [f32]) {
    let pair = up[at].tick(x);
    if at + 1 == stages {
        out[0] = pair[0];
        out[1] = pair[1];
    } else {
        let half = out.len() / 2;
        let (first, second) = out.split_at_mut(half);
        raise(up, stages, at + 1, pair[0], first);
        raise(up, stages, at + 1, pair[1], second);
    }
}

/// `high` (`2^(stages - at)` samples) down through the stages from the innermost to stage `at`.
fn lower(down: &mut [Decimator], stages: usize, at: usize, high: &[f32]) -> f32 {
    let pair = if at + 1 == stages {
        [high[0], high[1]]
    } else {
        let half = high.len() / 2;
        let even = lower(down, stages, at + 1, &high[..half]);
        let odd = lower(down, stages, at + 1, &high[half..]);
        [even, odd]
    };
    down[at].tick(pair)
}
