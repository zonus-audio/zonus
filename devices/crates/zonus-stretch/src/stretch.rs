//! The phase vocoder: signalsmith-stretch 1.3.2's `SignalsmithStretch<float>`
//! (`signalsmith-stretch.h`, commit 57b93f4 — the one the frozen C++ devices are built from), its
//! configuration and its `process`, translated in the C++ order of operations with the multiply-adds
//! clang fuses (`-ffp-contract=on`) written as `mul_add`. The spectral processing it steps through is
//! in `spectrum.rs`.
//!
//! Translated: `configure`, the two presets, `reset`, the transpose (factor or semitones, with the
//! tonality limit), the formant factor and base, the latencies and `process`, including the
//! split-computation mode. Not translated, because no device reaches them: `seek`, `outputSeek`,
//! `flush`, `exact` and the custom frequency map (`setFreqMap`, a `std::function`), so `process`
//! here never sees a seek and the frequency map is always the transpose.
//!
//! Real time: `configure` allocates; `process`, `reset` and every setter do not.

use rustfft::num_complex::Complex;

use crate::random::MinStdRand;
pub(crate) use crate::state::{Band, BlockProcess, Peak, PitchMapPoint, Prediction};
use crate::stft::{Stft, StftInput, StftOutput, WindowShape};

pub(crate) type C = Complex<f32>;

pub(crate) const NOISE_FLOOR: f32 = 1e-15;
/// The time-stretch ratio before the phases start being randomised.
pub(crate) const MAX_CLEAN_STRETCH: f32 = 2.0;
/// The main prediction is split in this many steps ("it's just heavy").
pub(crate) const SPLIT_MAIN_PREDICTION: usize = 8;
pub(crate) const SMOOTH_ENERGY_STEPS: usize = 3;

pub struct Stretch {
    pub(crate) split_computation: bool,
    pub(crate) block_process: BlockProcess,
    pub(crate) silence_counter: usize,
    pub(crate) silence_first: bool,

    pub(crate) freq_multiplier: f32,
    pub(crate) freq_tonality_limit: f32,

    pub(crate) formant_compensation: bool,
    pub(crate) formant_multiplier: f32,
    pub(crate) inv_formant_multiplier: f32,

    pub(crate) stft: Stft,
    pub(crate) stashed_input: StftInput,
    pub(crate) stashed_output: StftOutput,

    pub(crate) channels: usize,
    pub(crate) bands: usize,
    pub(crate) prev_input_offset: i32,
    pub(crate) did_seek: bool,
    pub(crate) seek_time_factor: f32,

    pub(crate) channel_bands: Vec<Band>,
    pub(crate) peaks: Vec<Peak>,
    pub(crate) energy: Vec<f32>,
    pub(crate) smoothed_energy: Vec<f32>,
    pub(crate) output_map: Vec<PitchMapPoint>,
    pub(crate) channel_predictions: Vec<Prediction>,
    pub(crate) random_engine: MinStdRand,
    pub(crate) process_spectrum_steps: usize,
    pub(crate) smooth_energy_state: f32,

    pub(crate) freq_estimate_weighted: f32,
    pub(crate) freq_estimate_weight: f32,
    pub(crate) freq_estimate: f32,
    pub(crate) formant_metric: Vec<f32>,
    pub(crate) formant_base_freq: f32,
}

impl Default for Stretch {
    fn default() -> Self {
        Self::new(MinStdRand::DEFAULT_SEED)
    }
}

impl Stretch {
    /// `SignalsmithStretch(long seed)`. The C++ default constructor seeds from `std::random_device`;
    /// see `random.rs` for why a fixed seed changes nothing a shifter outputs.
    pub fn new(seed: u32) -> Self {
        Self {
            split_computation: false,
            block_process: BlockProcess::default(),
            silence_counter: 0,
            silence_first: true,
            freq_multiplier: 1.0,
            freq_tonality_limit: 0.5,
            formant_compensation: false,
            formant_multiplier: 1.0,
            inv_formant_multiplier: 1.0,
            stft: Stft::default(),
            stashed_input: StftInput::default(),
            stashed_output: StftOutput::default(),
            channels: 0,
            bands: 0,
            prev_input_offset: -1,
            did_seek: false,
            seek_time_factor: 1.0,
            channel_bands: Vec::new(),
            peaks: Vec::new(),
            energy: Vec::new(),
            smoothed_energy: Vec::new(),
            output_map: Vec::new(),
            channel_predictions: Vec::new(),
            random_engine: MinStdRand::new(seed),
            process_spectrum_steps: 0,
            smooth_energy_state: 0.0,
            freq_estimate_weighted: 0.0,
            freq_estimate_weight: 0.0,
            freq_estimate: 0.0,
            formant_metric: Vec::new(),
            formant_base_freq: 0.0,
        }
    }

    /// The difference between the internal position (the centre of a block) and the input.
    pub fn input_latency(&self) -> usize {
        self.stft.analysis_latency()
    }

    pub fn output_latency(&self) -> usize {
        self.stft.synthesis_latency()
            + if self.split_computation {
                self.stft.default_interval()
            } else {
                0
            }
    }

    pub fn reset(&mut self) {
        self.stft.reset(0.1);
        self.stashed_input.assign_from(&self.stft.input);
        self.stashed_output.assign_from(&self.stft.output);

        self.prev_input_offset = -1;
        self.channel_bands.fill(Band::default());
        self.silence_counter = 0;
        self.did_seek = false;
        self.block_process = BlockProcess::default();
        self.freq_estimate_weighted = 0.0;
        self.freq_estimate_weight = 0.0;
    }

    /// `presetDefault`: 120 ms blocks, 30 ms apart.
    pub fn preset_default(&mut self, channels: usize, sample_rate: f32, split_computation: bool) {
        let rate = sample_rate as f64;
        self.configure(
            channels,
            (rate * 0.12) as usize,
            (rate * 0.03) as usize,
            split_computation,
        );
    }

    /// `presetCheaper`: 100 ms blocks, 40 ms apart.
    pub fn preset_cheaper(&mut self, channels: usize, sample_rate: f32, split_computation: bool) {
        let rate = sample_rate as f64;
        self.configure(
            channels,
            (rate * 0.1) as usize,
            (rate * 0.04) as usize,
            split_computation,
        );
    }

    /// Allocates. Like the C++, keeps the transpose, the formant settings, the predictions' energies
    /// and the position bookkeeping (`reset` clears the last).
    pub fn configure(
        &mut self,
        channels: usize,
        block_samples: usize,
        interval_samples: usize,
        split_computation: bool,
    ) {
        self.split_computation = split_computation;
        self.channels = channels;
        self.stft.configure(
            channels,
            channels,
            block_samples,
            interval_samples + 1,
            0,
            0.0,
        );
        self.stft
            .set_interval(interval_samples, WindowShape::Kaiser, 0.0);
        self.stft.reset(0.1);
        self.stashed_input.assign_from(&self.stft.input);
        self.stashed_output.assign_from(&self.stft.output);

        self.bands = self.stft.bands();
        let bands = self.bands;
        self.channel_bands.clear();
        self.channel_bands.resize(bands * channels, Band::default());

        // At most one peak in two bands; reserved for every band, so `findPeaks` never grows it.
        self.peaks.reserve(bands.max(1));
        self.energy.resize(bands, 0.0);
        self.smoothed_energy.resize(bands, 0.0);
        self.output_map.resize(bands, PitchMapPoint::default());
        self.channel_predictions
            .resize(channels * bands, Prediction::default());

        self.block_process = BlockProcess::default();
        self.formant_metric.resize(bands + 2, 0.0);
    }

    pub fn block_samples(&self) -> usize {
        self.stft.block_samples()
    }

    pub fn interval_samples(&self) -> usize {
        self.stft.default_interval()
    }

    pub fn split_computation(&self) -> bool {
        self.split_computation
    }

    /// The frequency multiplier, and an optional tonality limit (as a fraction of the sample rate).
    pub fn set_transpose_factor(&mut self, multiplier: f32, tonality_limit: f32) {
        self.freq_multiplier = multiplier;
        if tonality_limit > 0.0 {
            // "compromise between input and output limits"
            self.freq_tonality_limit = tonality_limit / multiplier.sqrt();
        } else {
            self.freq_tonality_limit = 1.0;
        }
    }

    /// `std::pow(2, semitones/12)`: the int base promotes the call to `double`.
    pub fn set_transpose_semitones(&mut self, semitones: f32, tonality_limit: f32) {
        self.set_transpose_factor(
            2.0f64.powf((semitones / 12.0) as f64) as f32,
            tonality_limit,
        );
    }

    pub fn set_formant_factor(&mut self, multiplier: f32, compensate_pitch: bool) {
        self.formant_multiplier = multiplier;
        self.inv_formant_multiplier = 1.0 / multiplier;
        self.formant_compensation = compensate_pitch;
    }

    pub fn set_formant_semitones(&mut self, semitones: f32, compensate_pitch: bool) {
        self.set_formant_factor(
            2.0f64.powf((semitones / 12.0) as f64) as f32,
            compensate_pitch,
        );
    }

    /// A rough guess of the fundamental, for the formant analysis; 0 detects it.
    pub fn set_formant_base(&mut self, base_freq: f32) {
        self.formant_base_freq = base_freq;
    }

    /// `copyInput`: the input up to `to_index` into the STFT's history, at most one block and one
    /// interval of it.
    fn copy_input(
        &mut self,
        inputs: &[f32],
        input_samples: usize,
        to_index: i32,
        prev_copied: &mut i32,
    ) {
        let max = (self.stft.block_samples() + self.stft.default_interval()) as i32;
        let length = max.min(to_index - *prev_copied);
        if length > 0 {
            let offset = (to_index - length) as usize;
            for c in 0..self.channels {
                let channel = &inputs[c * input_samples..(c + 1) * input_samples];
                self.stft
                    .write_input(c, 0, &channel[offset..offset + length as usize]);
            }
        }
        self.stft.move_input(length.max(0) as usize, false);
        *prev_copied = to_index;
    }

    /// The C++ `process(inputs, inputSamples, outputs, outputSamples)` on planar buffers: channel `c`
    /// of the input is `inputs[c * input_samples..][..input_samples]`, and of the output likewise.
    pub fn process(
        &mut self,
        inputs: &[f32],
        input_samples: usize,
        outputs: &mut [f32],
        output_samples: usize,
    ) {
        let channels = self.channels;
        let mut prev_copied_input = 0i32;

        let mut total_energy = 0.0f32;
        for c in 0..channels {
            for &s in &inputs[c * input_samples..(c + 1) * input_samples] {
                total_energy = zonus_dsp::contract::mul_add(s, s, total_energy);
            }
        }

        if total_energy < NOISE_FLOOR {
            if self.silence_counter >= 2 * self.stft.block_samples() {
                if self.silence_first {
                    // The first block of silence processing.
                    self.silence_first = false;
                    self.block_process = BlockProcess::default();
                    for b in &mut self.channel_bands {
                        b.input = C::new(0.0, 0.0);
                        b.prev_input = C::new(0.0, 0.0);
                        b.output = C::new(0.0, 0.0);
                        b.input_energy = 0.0;
                    }
                }

                if input_samples > 0 {
                    // Copied from the input, wrapping around if needed.
                    for output_index in 0..output_samples {
                        let input_index = output_index % input_samples;
                        for c in 0..channels {
                            outputs[c * output_samples + output_index] =
                                inputs[c * input_samples + input_index];
                        }
                    }
                } else {
                    outputs[..channels * output_samples].fill(0.0);
                }

                // The input still goes into the history.
                self.copy_input(
                    inputs,
                    input_samples,
                    input_samples as i32,
                    &mut prev_copied_input,
                );
                return;
            } else {
                self.silence_counter += input_samples;
            }
        } else {
            self.silence_counter = 0;
            self.silence_first = true;
        }

        let interval = self.stft.default_interval();
        for output_index in 0..output_samples {
            let new_block = self.block_process.samples_since_last >= interval;
            if new_block {
                self.begin_block(
                    inputs,
                    input_samples,
                    output_index,
                    output_samples,
                    &mut prev_copied_input,
                );
            }

            let mut process_to_step = if new_block {
                self.block_process.steps
            } else {
                0
            };
            if self.split_computation {
                let ratio = (self.block_process.samples_since_last + 1) as f32 / interval as f32;
                let steps = self.block_process.steps;
                process_to_step = steps.min(((steps as f32 + 0.999) * ratio) as usize);
            }

            while self.block_process.step < process_to_step {
                let step = self.block_process.step;
                self.block_process.step += 1;
                self.run_step(step);
            }

            self.block_process.samples_since_last += 1;
            if self.split_computation {
                std::mem::swap(&mut self.stashed_output, &mut self.stft.output);
            }
            for c in 0..channels {
                let mut v = [0.0f32];
                self.stft.read_output(c, 0, &mut v);
                outputs[c * output_samples + output_index] = v[0];
            }
            self.stft.move_output(1);
            if self.split_computation {
                std::mem::swap(&mut self.stashed_output, &mut self.stft.output);
            }
        }

        self.copy_input(
            inputs,
            input_samples,
            input_samples as i32,
            &mut prev_copied_input,
        );
        self.prev_input_offset -= input_samples as i32;
    }

    /// "Time to process a spectrum! Where should it come from in the input?"
    fn begin_block(
        &mut self,
        inputs: &[f32],
        input_samples: usize,
        output_index: usize,
        output_samples: usize,
        prev_copied_input: &mut i32,
    ) {
        let interval = self.stft.default_interval();
        let bp = &mut self.block_process;
        bp.step = 0;
        bp.steps = 0; // how many processing steps this block will have
        bp.samples_since_last = 0;

        let input_offset =
            (output_index as f32 * input_samples as f32 / output_samples as f32).round() as i32;
        let input_interval = input_offset - self.prev_input_offset;
        self.prev_input_offset = input_offset;

        self.copy_input(inputs, input_samples, input_offset, prev_copied_input);
        // The input state is saved: it is what is analysed later.
        self.stashed_input.assign_from(&self.stft.input);
        if self.split_computation {
            // The current output is saved and read from; the actual input jumps an interval forward,
            // ready for the synthesis.
            self.stashed_output.assign_from(&self.stft.output);
            self.stft.move_output(interval);
        }

        let analyse_steps = self.stft.analyse_steps();
        let bp = &mut self.block_process;
        bp.new_spectrum = self.did_seek || input_interval > 0;
        bp.mapped_frequencies = self.freq_multiplier != 1.0;
        if bp.new_spectrum {
            // The previous input has to be the right distance in the past (give or take a sample).
            bp.reanalyse_prev = self.did_seek || (input_interval - interval as i32).abs() > 1;
            if bp.reanalyse_prev {
                bp.steps += analyse_steps + 1;
            }
            // A new input to analyse.
            bp.steps += analyse_steps + 1;
        }

        bp.process_formants =
            self.formant_multiplier != 1.0 || (self.formant_compensation && bp.mapped_frequencies);

        bp.time_factor = if self.did_seek {
            self.seek_time_factor
        } else {
            interval as f32 / input_interval.max(1) as f32
        };
        self.did_seek = false;

        self.update_process_spectrum_steps();
        let synthesise_steps = self.stft.synthesise_steps();
        let bp = &mut self.block_process;
        bp.steps += self.process_spectrum_steps;
        bp.steps += synthesise_steps + 1;
    }

    /// One step of the block's work, as the C++ `while (blockProcess.step < processToStep)` body.
    fn run_step(&mut self, mut step: usize) {
        let analyse_steps = self.stft.analyse_steps();
        let interval = self.stft.default_interval();
        let bands = self.bands;
        if self.block_process.new_spectrum {
            if self.block_process.reanalyse_prev {
                // The past input.
                if step < analyse_steps {
                    std::mem::swap(&mut self.stashed_input, &mut self.stft.input);
                    self.stft.analyse_step(step, interval);
                    std::mem::swap(&mut self.stashed_input, &mut self.stft.input);
                    return;
                }
                step -= analyse_steps;
                if step < 1 {
                    // The previous analysis into the bands.
                    for c in 0..self.channels {
                        let spectrum = self.stft.spectrum(c);
                        let channel_bands = &mut self.channel_bands[c * bands..(c + 1) * bands];
                        for (band, s) in channel_bands.iter_mut().zip(spectrum) {
                            band.prev_input = *s;
                        }
                    }
                    return;
                }
                step -= 1;
            }

            // The latest (stashed) input.
            if step < analyse_steps {
                std::mem::swap(&mut self.stashed_input, &mut self.stft.input);
                self.stft.analyse_step(step, 0);
                std::mem::swap(&mut self.stashed_input, &mut self.stft.input);
                return;
            }
            step -= analyse_steps;
            if step < 1 {
                for c in 0..self.channels {
                    let spectrum = self.stft.spectrum(c);
                    let channel_bands = &mut self.channel_bands[c * bands..(c + 1) * bands];
                    for (band, s) in channel_bands.iter_mut().zip(spectrum) {
                        band.input = *s;
                    }
                }
                return;
            }
            step -= 1;
        }

        if step < self.process_spectrum_steps {
            self.process_spectrum(step);
            return;
        }
        step -= self.process_spectrum_steps;

        if step < 1 {
            // The bands into the spectrum.
            for c in 0..self.channels {
                let channel_bands = &self.channel_bands[c * bands..(c + 1) * bands];
                let spectrum = self.stft.spectrum_mut(c);
                for (s, band) in spectrum.iter_mut().zip(channel_bands) {
                    *s = band.output;
                }
            }
            return;
        }
        step -= 1;

        if step < self.stft.synthesise_steps() {
            self.stft.synthesise_step(step);
        }
    }

    fn update_process_spectrum_steps(&mut self) {
        let bp = self.block_process;
        let mut steps = 0;
        if bp.new_spectrum {
            steps += self.channels;
        }
        if bp.mapped_frequencies {
            steps += SMOOTH_ENERGY_STEPS;
            steps += 1; // findPeaks
        }
        steps += 1; // updating the output map
        steps += self.channels; // the preliminary phase-vocoder prediction
        steps += SPLIT_MAIN_PREDICTION;
        if bp.new_spectrum {
            steps += 1; // .input -> .prevInput
        }
        if bp.process_formants {
            steps += 3;
        }
        self.process_spectrum_steps = steps;
    }
}
