//! Octave-band mean-square power via single-sided periodograms with a square-root Hann window, with 50% overlap.

use std::f64::consts::{SQRT_2, TAU};
use std::ops::Range;
use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex64};
use zonus_agent_protocol::OctaveBand;
use zonus_engine::buffer::AudioBuffer;

pub(super) struct Spectrum {
    window: Vec<f64>,
    channels: Vec<Vec<f32>>,
    position: usize,
    first_sample: usize,
    fft: Arc<dyn RealToComplex<f64>>,
    input: Vec<f64>,
    output: Vec<Complex64>,
    scratch: Vec<Complex64>,
    bands: Vec<OctaveBand>,
    bin_bands: Vec<Option<usize>>,
    window_power: f64,
}

impl Spectrum {
    pub fn new(rate: f64, channels: usize) -> Self {
        // Aim for roughly 3 Hz or finer bins while keeping the FFT bounded at high rates.
        let size = ((rate / 3.0).ceil() as usize)
            .clamp(2048, 65536)
            .next_power_of_two();
        let fft = RealFftPlanner::<f64>::new().plan_fft_forward(size);
        let bands: Vec<_> = (-6..=4)
            .map(|octave| 1000.0 * 2.0_f64.powi(octave))
            .filter(|&center| center / SQRT_2 < rate / 2.0)
            .map(|center| OctaveBand {
                center_hz: center,
                lower_hz: center / SQRT_2,
                upper_hz: (center * SQRT_2).min(rate / 2.0),
                mean_square: 0.0,
            })
            .collect();
        let bin_bands = (0..=size / 2)
            .map(|bin| {
                let hz = bin as f64 * rate / size as f64;
                bands
                    .iter()
                    .position(|band| hz >= band.lower_hz && hz < band.upper_hz)
                    .or_else(|| {
                        (bin == size / 2 && bands.last().is_some_and(|b| b.upper_hz == hz))
                            .then(|| bands.len() - 1)
                    })
            })
            .collect();
        Self {
            window: (0..size)
                .map(|i| (0.5 - 0.5 * (TAU * i as f64 / size as f64).cos()).sqrt())
                .collect(),
            channels: vec![vec![0.0; size]; channels],
            position: size / 2,
            first_sample: size / 2,
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            bands,
            bin_bands,
            window_power: 0.0,
        }
    }

    pub fn push(&mut self, block: &AudioBuffer, mut kept: Range<usize>) {
        let size = self.window.len();
        while !kept.is_empty() {
            let count = kept.len().min(size - self.position);
            let end = self.position + count;
            for (index, channel) in self.channels.iter_mut().enumerate() {
                channel[self.position..end]
                    .copy_from_slice(&block.channel(index)[kept.start..kept.start + count]);
            }
            self.position = end;
            kept.start += count;
            if self.position == size {
                self.accumulate();
                self.advance_window();
            }
        }
    }

    fn accumulate(&mut self) {
        let size = self.window.len();
        let samples = self.first_sample..self.position;
        self.window_power += self.window[samples.clone()]
            .iter()
            .map(|w| w * w)
            .sum::<f64>();
        for channel in &self.channels {
            self.input.fill(0.0);
            for i in samples.clone() {
                self.input[i] = f64::from(channel[i]) * self.window[i];
            }
            self.fft
                .process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch)
                .expect("buffers sized by this FFT plan");
            for (bin, (&index, value)) in self.bin_bands.iter().zip(&self.output).enumerate() {
                if let Some(index) = index {
                    let sides = if bin == size / 2 { 1.0 } else { 2.0 };
                    self.bands[index].mean_square += sides * value.norm_sqr();
                }
            }
        }
    }

    fn advance_window(&mut self) {
        let hop = self.window.len() / 2;
        for channel in &mut self.channels {
            channel.copy_within(hop..self.position, 0);
        }
        self.position -= hop;
        self.first_sample = self.first_sample.saturating_sub(hop);
    }

    pub fn finish(mut self) -> Vec<OctaveBand> {
        while self.position > self.first_sample {
            self.accumulate();
            if self.position <= self.window.len() / 2 {
                break;
            }
            self.advance_window();
        }
        let norm = self.window_power * self.window.len() as f64 * self.channels.len() as f64;
        if norm > 0.0 {
            for band in &mut self.bands {
                band.mean_square /= norm;
            }
        }
        self.bands
    }
}
