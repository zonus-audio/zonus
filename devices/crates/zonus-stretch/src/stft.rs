//! The self-normalising STFT the stretch analyses and resynthesises through: signalsmith-linear's
//! `DynamicSTFT<float, false, STFT_SPECTRUM_MODIFIED>` (`stft.h`, commit 5668673) — the one
//! instantiation signalsmith-stretch uses, so the template's two parameters are fixed here: no split
//! computation (one step per channel), and the half-bin spectrum, whose bin `b` is the frequency
//! `(b + 1/2) / N` and whose windowed input before the window's centre is negated.
//!
//! The input is a ring of `blockSamples + extraInputHistory`; the output is a ring of `blockSamples`
//! that accumulates each synthesis, divided on reading by the window products accumulated beside it,
//! so the output's gain is whatever the analysis-synthesis cycle put in, normalised.

use rustfft::num_complex::Complex;
use zonus_dsp::contract::mul_add;

use crate::fft::{ModifiedRealFft, real_fast_size_above};
use crate::window::{ApproximateConfinedGaussian, Kaiser, force_perfect_reconstruction};

const ALMOST_ZERO: f32 = 1e-30;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowShape {
    Ignore,
    Acg,
    Kaiser,
}

/// `DynamicSTFT::Input`: available so the stretch can save and restore the input state.
#[derive(Default)]
pub struct StftInput {
    pos: usize,
    buffer: Vec<f32>,
}

impl StftInput {
    /// `operator=`: a copy into the buffer already there (no allocation at equal sizes).
    pub fn assign_from(&mut self, other: &Self) {
        self.pos = other.pos;
        self.buffer.clone_from(&other.buffer);
    }
}

/// `DynamicSTFT::Output`.
#[derive(Default)]
pub struct StftOutput {
    pos: usize,
    buffer: Vec<f32>,
    window_products: Vec<f32>,
}

impl StftOutput {
    pub fn assign_from(&mut self, other: &Self) {
        self.pos = other.pos;
        self.buffer.clone_from(&other.buffer);
        self.window_products.clone_from(&other.window_products);
    }
}

#[derive(Default)]
pub struct Stft {
    fft: ModifiedRealFft,
    pub input: StftInput,
    pub output: StftOutput,
    analysis_channels: usize,
    synthesis_channels: usize,
    input_length_samples: usize,
    block_samples: usize,
    fft_samples: usize,
    fft_bins: usize,
    default_interval: usize,
    analysis_window: Vec<f32>,
    synthesis_window: Vec<f32>,
    analysis_offset: usize,
    synthesis_offset: usize,
    spectrum_buffer: Vec<Complex<f32>>,
    time_buffer: Vec<f32>,
    samples_since_synthesis: usize,
    samples_since_analysis: usize,
}

impl Stft {
    /// Allocates.
    pub fn configure(
        &mut self,
        in_channels: usize,
        out_channels: usize,
        block_samples: usize,
        extra_input_history: usize,
        interval_samples: usize,
        asymmetry: f32,
    ) {
        self.analysis_channels = in_channels;
        self.synthesis_channels = out_channels;
        self.block_samples = block_samples;
        self.fft_samples = real_fast_size_above(block_samples.div_ceil(2)) * 2;
        self.fft.resize(self.fft_samples);
        self.fft_bins = self.fft_samples / 2;

        self.input_length_samples = self.block_samples + extra_input_history;
        self.input
            .buffer
            .resize(self.input_length_samples * self.analysis_channels, 0.0);

        self.output
            .buffer
            .resize(self.block_samples * self.synthesis_channels, 0.0);
        self.output.window_products.resize(self.block_samples, 0.0);
        self.spectrum_buffer.resize(
            self.fft_bins * self.analysis_channels.max(self.synthesis_channels),
            Complex::new(0.0, 0.0),
        );
        self.time_buffer.resize(self.fft_samples, 0.0);

        self.analysis_window.resize(self.block_samples, 0.0);
        self.synthesis_window.resize(self.block_samples, 0.0);
        let interval = if interval_samples != 0 {
            interval_samples
        } else {
            block_samples / 4
        };
        self.set_interval(interval, WindowShape::Acg, asymmetry);

        self.reset(1.0);
    }

    pub fn block_samples(&self) -> usize {
        self.block_samples
    }
    pub fn fft_samples(&self) -> usize {
        self.fft_samples
    }
    pub fn default_interval(&self) -> usize {
        self.default_interval
    }
    pub fn bands(&self) -> usize {
        self.fft_bins
    }
    pub fn analysis_latency(&self) -> usize {
        self.block_samples - self.analysis_offset
    }
    pub fn synthesis_latency(&self) -> usize {
        self.synthesis_offset
    }
    pub fn latency(&self) -> usize {
        self.synthesis_latency() + self.analysis_latency()
    }
    pub fn bin_to_freq(&self, b: f32) -> f32 {
        (b + 0.5) / self.fft_samples as f32
    }
    pub fn freq_to_bin(&self, f: f32) -> f32 {
        mul_add(f, self.fft_samples as f32, -0.5)
    }

    pub fn reset(&mut self, product_weight: f32) {
        self.input.pos = self.block_samples;
        self.output.pos = 0;
        self.input.buffer.fill(0.0);
        self.output.buffer.fill(0.0);
        self.spectrum_buffer.fill(Complex::new(0.0, 0.0));
        self.output.window_products.fill(0.0);
        self.add_window_product();
        let interval = self.default_interval;
        let wp = &mut self.output.window_products;
        let mut i = self.block_samples as i64 - interval as i64 - 1;
        while i >= 0 {
            let iu = i as usize;
            wp[iu] += wp[iu + interval];
            i -= 1;
        }
        for v in wp.iter_mut() {
            *v = mul_add(*v, product_weight, ALMOST_ZERO);
        }
        self.move_output(interval); // ready for the first block immediately
    }

    pub fn write_input(&mut self, channel: usize, offset: usize, input: &[f32]) {
        let len = self.input_length_samples;
        let buffer = &mut self.input.buffer[channel * len..(channel + 1) * len];
        let offset_pos = (self.input.pos + offset) % len;
        let input_wrap_index = len - offset_pos;
        let chunk1 = input.len().min(input_wrap_index);
        buffer[offset_pos..offset_pos + chunk1].copy_from_slice(&input[..chunk1]);
        buffer[..input.len() - chunk1].copy_from_slice(&input[chunk1..]);
    }

    pub fn move_input(&mut self, samples: usize, clear_input: bool) {
        let len = self.input_length_samples;
        if clear_input {
            let input_wrap_index = len - self.input.pos;
            let chunk1 = samples.min(input_wrap_index);
            for c in 0..self.analysis_channels {
                let buffer = &mut self.input.buffer[c * len..(c + 1) * len];
                buffer[self.input.pos..self.input.pos + chunk1].fill(0.0);
                buffer[..samples - chunk1].fill(0.0);
            }
        }
        self.input.pos = (self.input.pos + samples) % len;
        self.samples_since_analysis += samples;
    }

    pub fn samples_since_analysis(&self) -> usize {
        self.samples_since_analysis
    }

    pub fn read_output(&self, channel: usize, offset: usize, output: &mut [f32]) {
        let block = self.block_samples;
        let buffer = &self.output.buffer[channel * block..(channel + 1) * block];
        let wp = &self.output.window_products;
        let offset_pos = (self.output.pos + offset) % block;
        let output_wrap_index = block - offset_pos;
        let chunk1 = output.len().min(output_wrap_index);
        for (i, o) in output.iter_mut().enumerate() {
            let i2 = if i < chunk1 {
                offset_pos + i
            } else {
                i + offset_pos - block
            };
            *o = buffer[i2] / wp[i2];
        }
    }

    pub fn add_output(&mut self, channel: usize, offset: usize, new_output: &[f32]) {
        let block = self.block_samples;
        let length = block.min(new_output.len());
        let buffer = &mut self.output.buffer[channel * block..(channel + 1) * block];
        let wp = &self.output.window_products;
        let offset_pos = (self.output.pos + offset) % block;
        let output_wrap_index = block - offset_pos;
        let chunk1 = length.min(output_wrap_index);
        for (i, &v) in new_output.iter().enumerate().take(length) {
            let i2 = if i < chunk1 {
                offset_pos + i
            } else {
                i + offset_pos - block
            };
            buffer[i2] = mul_add(v, wp[i2], buffer[i2]);
        }
    }

    pub fn move_output(&mut self, samples: usize) {
        let block = self.block_samples;
        if samples == 1 {
            // "avoid all the loops/chunks if we can" — and, as in the C++, without counting the
            // sample in `samplesSinceSynthesis`.
            for c in 0..self.synthesis_channels {
                self.output.buffer[self.output.pos + c * block] = 0.0;
            }
            self.output.window_products[self.output.pos] = ALMOST_ZERO;
            self.output.pos += 1;
            if self.output.pos >= block {
                self.output.pos = 0;
            }
            return;
        }
        let pos = self.output.pos;
        let output_wrap_index = block - pos;
        let chunk1 = samples.min(output_wrap_index);
        for c in 0..self.synthesis_channels {
            let buffer = &mut self.output.buffer[c * block..(c + 1) * block];
            buffer[pos..pos + chunk1].fill(0.0);
            buffer[..samples - chunk1].fill(0.0);
        }
        self.output.window_products[pos..pos + chunk1].fill(ALMOST_ZERO);
        self.output.window_products[..samples - chunk1].fill(ALMOST_ZERO);
        self.output.pos = (pos + samples) % block;
        self.samples_since_synthesis += samples;
    }

    pub fn samples_since_synthesis(&self) -> usize {
        self.samples_since_synthesis
    }

    pub fn spectrum(&self, channel: usize) -> &[Complex<f32>] {
        let bins = self.fft_bins;
        &self.spectrum_buffer[channel * bins..(channel + 1) * bins]
    }

    pub fn spectrum_mut(&mut self, channel: usize) -> &mut [Complex<f32>] {
        let bins = self.fft_bins;
        &mut self.spectrum_buffer[channel * bins..(channel + 1) * bins]
    }

    pub fn analysis_offset(&self) -> usize {
        self.analysis_offset
    }
    pub fn synthesis_offset(&self) -> usize {
        self.synthesis_offset
    }

    pub fn set_interval(&mut self, default_interval: usize, shape: WindowShape, asymmetry: f32) {
        self.default_interval = default_interval;
        if shape == WindowShape::Ignore {
            return;
        }
        let block = self.block_samples;
        let bandwidth = block as f64 / default_interval as f64;
        let warp = asymmetry as f64;
        match shape {
            WindowShape::Acg => ApproximateConfinedGaussian::with_bandwidth(bandwidth).fill(
                &mut self.synthesis_window,
                block,
                warp,
                false,
            ),
            WindowShape::Kaiser => Kaiser::with_bandwidth(bandwidth, true).fill(
                &mut self.synthesis_window,
                block,
                warp,
                true,
            ),
            WindowShape::Ignore => {}
        }

        self.analysis_offset = block / 2;
        self.synthesis_offset = block / 2;
        if self.analysis_channels == 0 {
            self.analysis_window.fill(1.0);
        } else if asymmetry == 0.0 {
            force_perfect_reconstruction(&mut self.synthesis_window, block, default_interval);
            self.analysis_window.copy_from_slice(&self.synthesis_window);
        } else {
            for i in 0..block {
                self.analysis_window[i] = self.synthesis_window[block - 1 - i];
            }
        }
        // The offsets are the peaks' indices.
        for i in 0..block {
            if self.analysis_window[i] > self.analysis_window[self.analysis_offset] {
                self.analysis_offset = i;
            }
            if self.synthesis_window[i] > self.synthesis_window[self.synthesis_offset] {
                self.synthesis_offset = i;
            }
        }
    }

    pub fn analyse_steps(&self) -> usize {
        self.analysis_channels
    }

    /// One channel's analysis: the windowed input, centred on the window's peak, through the FFT.
    pub fn analyse_step(&mut self, step: usize, samples_in_past: usize) {
        let channel = step;
        let len = self.input_length_samples;
        let block = self.block_samples;
        let fft = self.fft_samples;
        let a_off = self.analysis_offset;

        let offset_pos = (len * 2 + self.input.pos - block - samples_in_past) % len;
        let input_wrap_index = len - offset_pos;
        let chunk1 = a_off.min(input_wrap_index);
        let chunk2 = a_off.max(block.min(input_wrap_index));

        self.samples_since_analysis = samples_in_past;
        let buffer = &self.input.buffer[channel * len..(channel + 1) * len];
        let window = &self.analysis_window;
        let tb = &mut self.time_buffer;
        for i in 0..a_off {
            let w = -window[i]; // the modified spectrum negates the first half
            let bi = if i < chunk1 {
                offset_pos + i
            } else {
                i + offset_pos - len
            };
            tb[i + (fft - a_off)] = buffer[bi] * w;
        }
        for i in a_off..block {
            let w = window[i];
            let bi = if i < chunk2 {
                offset_pos + i
            } else {
                i + offset_pos - len
            };
            tb[i - a_off] = buffer[bi] * w;
        }
        tb[block - a_off..fft - a_off].fill(0.0);

        let bins = self.fft_bins;
        let spectrum = &mut self.spectrum_buffer[channel * bins..(channel + 1) * bins];
        self.fft.fft(&self.time_buffer, spectrum);
    }

    pub fn synthesise_steps(&self) -> usize {
        self.synthesis_channels
    }

    /// One channel's synthesis, the first adding in the gain of a pure analysis-synthesis cycle.
    pub fn synthesise_step(&mut self, step: usize) {
        if step == 0 {
            self.add_window_product();
        }
        let channel = step;
        let bins = self.fft_bins;
        let spectrum = &self.spectrum_buffer[channel * bins..(channel + 1) * bins];
        self.fft.ifft(spectrum, &mut self.time_buffer);

        let block = self.block_samples;
        let fft = self.fft_samples;
        let s_off = self.synthesis_offset;
        let pos = self.output.pos;
        let buffer = &mut self.output.buffer[channel * block..(channel + 1) * block];
        let output_wrap_index = block - pos;
        let chunk1 = s_off.min(output_wrap_index);
        let chunk2 = block.min(s_off.max(output_wrap_index));
        let window = &self.synthesis_window;
        let tb = &self.time_buffer;

        for (i, &wi) in window.iter().enumerate().take(s_off) {
            let w = -wi;
            let ti = i + (fft - s_off);
            let bi = if i < chunk1 { pos + i } else { i + pos - block };
            buffer[bi] = mul_add(tb[ti], w, buffer[bi]);
        }
        for (i, &w) in window.iter().enumerate().take(block).skip(s_off) {
            let ti = i - s_off;
            let bi = if i < chunk2 { pos + i } else { i + pos - block };
            buffer[bi] = mul_add(tb[ti], w, buffer[bi]);
        }
    }

    fn add_window_product(&mut self) {
        self.samples_since_synthesis = 0;

        let block = self.block_samples as i64;
        let window_shift = self.synthesis_offset as i64 - self.analysis_offset as i64;
        let w_min = window_shift.max(0);
        let w_max = block.min(block + window_shift);

        let pos = self.output.pos as i64;
        let output_wrap_index = block - pos;
        let chunk1 = w_max.min(w_min.max(output_wrap_index));
        let fft = self.fft_samples as f32;
        let wp = &mut self.output.window_products;
        for i in w_min..w_max {
            let wa = self.analysis_window[(i - window_shift) as usize];
            let ws = self.synthesis_window[i as usize];
            let bi = if i < chunk1 { pos + i } else { i + pos - block } as usize;
            wp[bi] = mul_add(wa * ws, fft, wp[bi]);
        }
    }
}
