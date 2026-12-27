//! A polyphonic pitch shifter at a time ratio of exactly 1: the C++ `dsp::SpectralShifter`
//! (`devices/src/dsp/SpectralShifter.{h,cpp}`) on the stretch.
//!
//! Its latency is not optional and not small: a phase vocoder has to see a block before it can say
//! anything about it. A device publishes `latency_samples` to the host and delays its own dry path by
//! the same amount (`ShifterBank` holds the delay). `Quality` is the knob on that trade: `Standard`
//! is the library's default preset (120 ms blocks, 30 ms apart), `Medium` and `Low` halve and
//! quarter it, keeping the 4:1 of block to hop.
//!
//! Real time: `prepare` allocates (and primes, as the C++ does); `process`, `reset`,
//! `set_semitones` and `set_preserve_formants` do not.

use crate::stretch::Stretch;

/// How much latency the shift may cost. The values are the C++ enum's (`ShifterBank` indexes by them).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quality {
    /// 120 ms.
    Standard = 0,
    /// 60 ms: the default a device should want.
    Medium = 1,
    /// 30 ms: a live path above the bass register.
    Low = 2,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Standard, Quality::Medium, Quality::Low];

    /// The block length, in seconds.
    pub fn block_seconds(self) -> f64 {
        match self {
            Quality::Standard => 0.12,
            Quality::Medium => 0.06,
            Quality::Low => 0.03,
        }
    }

    pub fn from_index(index: usize) -> Option<Quality> {
        Self::ALL.get(index).copied()
    }
}

pub struct SpectralShifter {
    stretch: Stretch,
    channels: usize,
    latency: usize,
    semitones: f32,
    formants: bool,
    /// The host's buffer is shifted in place, but the stretch reads and writes through separate
    /// buffers: the input is copied out first. Both are planar, `max_block` samples a channel.
    scratch_in: Vec<f32>,
    scratch_out: Vec<f32>,
    max_block: usize,
}

impl Default for SpectralShifter {
    fn default() -> Self {
        Self {
            stretch: Stretch::default(),
            channels: 0,
            latency: 0,
            semitones: 0.0,
            formants: false,
            scratch_in: Vec::new(),
            scratch_out: Vec::new(),
            max_block: 0,
        }
    }
}

impl SpectralShifter {
    pub fn new() -> Self {
        Self::default()
    }

    /// The block and hop the C++ configures at `quality`: `(int) (rate * seconds)` and
    /// `(int) (rate * seconds * 0.25)`.
    pub fn block_and_interval(sample_rate: f64, quality: Quality) -> (usize, usize) {
        let seconds = quality.block_seconds();
        (
            (sample_rate * seconds) as i32 as usize,
            (sample_rate * seconds * 0.25) as i32 as usize,
        )
    }

    /// Allocates; never on the audio thread. Safe to call again with any argument; the semitones and
    /// the formant setting carry over. `max_block` is the longest block `process` will be given
    /// without splitting it (the C++ instead grows its scratch on the audio thread when a host breaks
    /// its maximum).
    pub fn prepare(
        &mut self,
        sample_rate: f64,
        num_channels: usize,
        quality: Quality,
        max_block: usize,
    ) {
        let ch = num_channels.max(1);
        self.channels = ch;

        let (block, interval) = Self::block_and_interval(sample_rate, quality);
        self.stretch.configure(ch, block, interval, false);
        self.latency = self.stretch.input_latency() + self.stretch.output_latency();

        // `configure` does not carry these over.
        self.set_semitones(self.semitones);
        self.set_preserve_formants(self.formants);

        let hop = ((sample_rate * quality.block_seconds() * 0.25) as i32).max(1) as usize;
        self.max_block = max_block.max(hop).max(1);
        self.scratch_in = vec![0.0; ch * self.max_block];
        self.scratch_out = vec![0.0; ch * self.max_block];

        // The C++ primes the library with one hop of silence and forgets it, because the library
        // allocates on its first process call. This translation does not allocate there, but the
        // prime is kept: it moves the random engine and the position bookkeeping as the C++ does.
        self.scratch_in[..ch * hop].fill(0.0);
        self.stretch.process(
            &self.scratch_in[..ch * hop],
            hop,
            &mut self.scratch_out[..ch * hop],
            hop,
        );
        self.reset();
    }

    /// Drops the tail without reallocating.
    pub fn reset(&mut self) {
        self.stretch.reset();
    }

    /// The shift in semitones; fractions are cents. Cheap enough to set every block.
    pub fn set_semitones(&mut self, semitones: f32) {
        self.semitones = semitones;
        self.stretch.set_transpose_semitones(semitones, 0.0);
    }

    pub fn semitones(&self) -> f32 {
        self.semitones
    }

    /// Holds the formants where the input put them instead of moving them with the pitch: factor 1,
    /// compensating the transpose.
    pub fn set_preserve_formants(&mut self, preserve: bool) {
        self.formants = preserve;
        self.stretch.set_formant_factor(1.0, preserve);
    }

    /// What the shift costs, in samples. Zero before `prepare`.
    pub fn latency_samples(&self) -> usize {
        self.latency
    }

    pub fn num_channels(&self) -> usize {
        self.channels
    }

    /// Shifts `num_samples` of each channel in place. Channels beyond the prepared count are left
    /// untouched. A block longer than `max_block` is processed in pieces of it.
    pub fn process(&mut self, channels: &mut [&mut [f32]], num_samples: usize) {
        let ch = channels.len().min(self.channels);
        if ch == 0 || num_samples == 0 || self.max_block == 0 {
            return;
        }
        let mut at = 0;
        while at < num_samples {
            let n = (num_samples - at).min(self.max_block);
            for (c, channel) in channels.iter().enumerate().take(ch) {
                self.scratch_in[c * n..(c + 1) * n].copy_from_slice(&channel[at..at + n]);
            }
            // Prepared for more channels than were handed in: the rest read silence.
            self.scratch_in[ch * n..self.channels * n].fill(0.0);
            self.stretch.process(
                &self.scratch_in[..self.channels * n],
                n,
                &mut self.scratch_out[..self.channels * n],
                n,
            );
            for (c, channel) in channels.iter_mut().enumerate().take(ch) {
                channel[at..at + n].copy_from_slice(&self.scratch_out[c * n..(c + 1) * n]);
            }
            at += n;
        }
    }

    /// `process` on one channel.
    pub fn process_mono(&mut self, samples: &mut [f32]) {
        let n = samples.len();
        self.process(&mut [samples], n);
    }
}
