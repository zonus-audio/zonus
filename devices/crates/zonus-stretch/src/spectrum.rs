//! The spectral half of `SignalsmithStretch` (`signalsmith-stretch.h`, commit 57b93f4):
//! `processSpectrum` and what it steps through — the energy smoothing, the peak finding, the output
//! map that moves the peaks by the transpose, the formant correction, and the phase prediction from
//! the previous block (horizontal) and the neighbouring bins (vertical).
//!
//! `std::complex` arithmetic is in libc++'s functions, so clang fuses nothing across it: complex
//! adds, subtractions and scalings here are plain. `_impl::mul` and `_impl::norm` are single
//! expressions, so they are fused (`cmul`, `cmul_conj`, `norm`).

use std::f64::consts::PI;

use zonus_dsp::contract::mul_add;

use crate::fft::polar;
use crate::stretch::{
    Band, C, MAX_CLEAN_STRETCH, NOISE_FLOOR, Peak, PitchMapPoint, Prediction, SMOOTH_ENERGY_STEPS,
    SPLIT_MAIN_PREDICTION, Stretch,
};

/// `_impl::mul<false>`: `a * b`.
#[inline]
fn cmul(a: C, b: C) -> C {
    C::new(
        mul_add(a.re, b.re, -(a.im * b.im)),
        mul_add(a.re, b.im, a.im * b.re),
    )
}

/// `_impl::mul<true>`: `a * conj(b)`.
#[inline]
fn cmul_conj(a: C, b: C) -> C {
    C::new(
        mul_add(b.re, a.re, b.im * a.im),
        mul_add(b.re, a.im, -(b.im * a.re)),
    )
}

/// `_impl::norm`.
#[inline]
pub(crate) fn norm(a: C) -> f32 {
    mul_add(a.re, a.re, a.im * a.im)
}

/// `Prediction::makeOutput`.
#[inline]
fn make_output(prediction: &Prediction, phase: C) -> C {
    let mut phase = phase;
    let mut phase_norm = norm(phase);
    if phase_norm <= NOISE_FLOOR {
        // The prediction is too weak: fall back to the input.
        phase = prediction.input;
        phase_norm = norm(prediction.input) + NOISE_FLOOR;
    }
    phase * (prediction.energy / phase_norm).sqrt()
}

/// `getBand` / `getFractional` over one member of the bands: zero outside `[0, bands)`.
#[inline]
fn band_at<T: Default + Copy>(bands: &[Band], count: i32, index: i32, member: fn(&Band) -> T) -> T {
    if index < 0 || index >= count {
        return T::default();
    }
    member(&bands[index as usize])
}

#[inline]
fn fractional_c(
    bands: &[Band],
    count: i32,
    low_index: i32,
    fractional: f32,
    member: fn(&Band) -> C,
) -> C {
    let low = band_at(bands, count, low_index, member);
    let high = band_at(bands, count, low_index + 1, member);
    low + (high - low) * fractional
}

#[inline]
fn fractional_at_c(bands: &[Band], count: i32, input_index: f32, member: fn(&Band) -> C) -> C {
    let low_index = input_index.floor() as i32;
    let frac_index = input_index - low_index as f32;
    fractional_c(bands, count, low_index, frac_index, member)
}

#[inline]
fn fractional_f(
    bands: &[Band],
    count: i32,
    low_index: i32,
    fractional: f32,
    member: fn(&Band) -> f32,
) -> f32 {
    let low = band_at(bands, count, low_index, member);
    let high = band_at(bands, count, low_index + 1, member);
    mul_add(high - low, fractional, low)
}

fn input_of(b: &Band) -> C {
    b.input
}
fn prev_input_of(b: &Band) -> C {
    b.prev_input
}
fn input_energy_of(b: &Band) -> f32 {
    b.input_energy
}

impl Stretch {
    fn band_to_freq(&self, b: f32) -> f32 {
        self.stft.bin_to_freq(b)
    }

    fn freq_to_band(&self, f: f32) -> f32 {
        self.stft.freq_to_bin(f)
    }

    pub(crate) fn process_spectrum(&mut self, mut step: usize) {
        let bands = self.bands;
        let count = bands as i32;
        let channels = self.channels;
        let interval = self.stft.default_interval();
        let mut time_factor = self.block_process.time_factor;

        let smoothing_bins = self.stft.fft_samples() as f32 / interval as f32;
        let long_vertical_step = smoothing_bins.round() as i32;
        time_factor = time_factor.max(1.0 / MAX_CLEAN_STRETCH);
        let random_time_factor = time_factor > MAX_CLEAN_STRETCH;
        let dist_low = mul_add(
            MAX_CLEAN_STRETCH * 2.0,
            random_time_factor as i32 as f32,
            -time_factor,
        );
        let dist_high = time_factor;

        if self.block_process.new_spectrum {
            if step < channels {
                let channel = step;
                let two_pi = (2.0 * PI) as f32;
                let mut rot = polar(self.band_to_freq(0.0) * interval as f32 * two_pi);
                let freq_step = self.band_to_freq(1.0) - self.band_to_freq(0.0);
                let rot_step = polar(freq_step * interval as f32 * two_pi);
                for bin in &mut self.channel_bands[channel * bands..(channel + 1) * bands] {
                    bin.output = cmul(bin.output, rot);
                    bin.prev_input = cmul(bin.prev_input, rot);
                    rot = cmul(rot, rot_step);
                }
                return;
            }
            step -= channels;
        }
        if self.block_process.mapped_frequencies {
            if step < SMOOTH_ENERGY_STEPS {
                self.smooth_energy(step, smoothing_bins);
                return;
            }
            step -= SMOOTH_ENERGY_STEPS;
            if step == 0 {
                self.find_peaks();
                return;
            }
            step -= 1;
        }
        if step == 0 {
            if self.block_process.mapped_frequencies {
                self.update_output_map();
            } else {
                // Not pitch-shifting, so no peaks to find.
                for bin in &mut self.channel_bands {
                    bin.input_energy = norm(bin.input);
                }
                for (b, point) in self.output_map.iter_mut().enumerate() {
                    *point = PitchMapPoint {
                        input_bin: b as f32,
                        freq_grad: 1.0,
                    };
                }
            }
            return;
        }
        step -= 1;
        if self.block_process.process_formants {
            if step < 3 {
                self.update_formants(step);
                return;
            }
            step -= 3;
        }

        // The preliminary output prediction, from the phase vocoder.
        if step < channels {
            let c = step;
            let bins = &mut self.channel_bands[c * bands..(c + 1) * bands];
            let predictions = &mut self.channel_predictions[c * bands..(c + 1) * bands];
            for b in 0..bands {
                let map_point = self.output_map[b];
                let low_index = map_point.input_bin.floor() as i32;
                let frac_index = map_point.input_bin - low_index as f32;

                let prediction = &mut predictions[b];
                let prev_energy = prediction.energy;
                prediction.energy =
                    fractional_f(bins, count, low_index, frac_index, input_energy_of);
                // The energy scaled by the local stretch factor.
                prediction.energy *= map_point.freq_grad.max(0.0);
                prediction.input = fractional_c(bins, count, low_index, frac_index, input_of);

                let prev_input = fractional_c(bins, count, low_index, frac_index, prev_input_of);
                let freq_twist = cmul_conj(prediction.input, prev_input);
                let phase = cmul(bins[b].output, freq_twist);
                bins[b].output = phase / (prev_energy.max(prediction.energy) + NOISE_FLOOR);
            }
            return;
        }
        step -= channels;

        if step < SPLIT_MAIN_PREDICTION {
            // A re-prediction from the phase differences between frequencies.
            let chunk = step;
            let start_b = bands * chunk / SPLIT_MAIN_PREDICTION;
            let end_b = bands * (chunk + 1) / SPLIT_MAIN_PREDICTION;
            let lvs = long_vertical_step;
            for b in start_b..end_b {
                // The channel with the most energy is predicted; the others are locked to it.
                let mut max_channel = 0;
                let mut max_energy = self.channel_predictions[b].energy;
                for c in 1..channels {
                    let e = self.channel_predictions[c * bands + b].energy;
                    if e > max_energy {
                        max_channel = c;
                        max_energy = e;
                    }
                }

                let base = max_channel * bands;
                let prediction = self.channel_predictions[base + b];
                let bins = &self.channel_bands[base..base + bands];
                let mut phase = C::new(0.0, 0.0);
                let map_point = self.output_map[b];
                let bi = b as i32;

                // Upwards vertical steps.
                if b > 0 {
                    let bin_time_factor = if random_time_factor {
                        self.random_engine.uniform_f32(dist_low, dist_high)
                    } else {
                        time_factor
                    };
                    let down_input = fractional_at_c(
                        bins,
                        count,
                        map_point.input_bin - bin_time_factor,
                        input_of,
                    );
                    let short_vertical_twist = cmul_conj(prediction.input, down_input);
                    phase += cmul(bins[b - 1].output, short_vertical_twist);

                    if bi >= lvs {
                        let at = mul_add(-(lvs as f32), bin_time_factor, map_point.input_bin);
                        let long_down_input = fractional_at_c(bins, count, at, input_of);
                        let long_vertical_twist = cmul_conj(prediction.input, long_down_input);
                        phase += cmul(bins[b - lvs as usize].output, long_vertical_twist);
                    }
                }
                // Downwards vertical steps.
                if b < bands - 1 {
                    let up_prediction = self.channel_predictions[base + b + 1];
                    let up_map_point = self.output_map[b + 1];

                    let bin_time_factor = if random_time_factor {
                        self.random_engine.uniform_f32(dist_low, dist_high)
                    } else {
                        time_factor
                    };
                    let down_input = fractional_at_c(
                        bins,
                        count,
                        up_map_point.input_bin - bin_time_factor,
                        input_of,
                    );
                    let short_vertical_twist = cmul_conj(up_prediction.input, down_input);
                    phase += cmul_conj(bins[b + 1].output, short_vertical_twist);

                    if bi < count - lvs {
                        let ahead = b + lvs as usize;
                        let long_up_prediction = self.channel_predictions[base + ahead];
                        let long_up_map_point = self.output_map[ahead];
                        let at =
                            mul_add(-(lvs as f32), bin_time_factor, long_up_map_point.input_bin);
                        let long_down_input = fractional_at_c(bins, count, at, input_of);
                        let long_vertical_twist =
                            cmul_conj(long_up_prediction.input, long_down_input);
                        phase += cmul_conj(bins[ahead].output, long_vertical_twist);
                    }
                }

                let output = make_output(&prediction, phase);
                self.channel_bands[base + b].output = output;

                // Every other channel is locked in phase to it.
                for c in 0..channels {
                    if c != max_channel {
                        let channel_prediction = self.channel_predictions[c * bands + b];
                        let channel_twist = cmul_conj(channel_prediction.input, prediction.input);
                        let channel_phase = cmul(output, channel_twist);
                        self.channel_bands[c * bands + b].output =
                            make_output(&channel_prediction, channel_phase);
                    }
                }
            }
            return;
        }
        step -= SPLIT_MAIN_PREDICTION;

        if self.block_process.new_spectrum && step == 0 {
            for bin in &mut self.channel_bands {
                bin.prev_input = bin.input;
            }
        }
    }

    /// The energy across all channels, smoothed down and up the spectrum.
    fn smooth_energy(&mut self, step: usize, smoothing_bins: f32) {
        let bands = self.bands;
        let smoothing_slew = 1.0 / mul_add(smoothing_bins, 0.5, 1.0);
        if step == 0 {
            self.energy.fill(0.0);
            for c in 0..self.channels {
                for (b, bin) in self.channel_bands[c * bands..(c + 1) * bands]
                    .iter_mut()
                    .enumerate()
                {
                    let e = norm(bin.input);
                    bin.input_energy = e; // used to interpolate the prediction's energy
                    self.energy[b] += e;
                }
            }
            self.smoothed_energy.copy_from_slice(&self.energy);
            self.smooth_energy_state = 0.0;
            return;
        }

        // The other two steps are repeated smoothing passes, down and up.
        let mut e = self.smooth_energy_state;
        for s in self.smoothed_energy.iter_mut().rev() {
            e = mul_add(*s - e, smoothing_slew, e);
            *s = e;
        }
        for s in self.smoothed_energy.iter_mut() {
            e = mul_add(*s - e, smoothing_slew, e);
            *s = e;
        }
        self.smooth_energy_state = e;
    }

    fn map_freq(&self, freq: f32) -> f32 {
        if freq > self.freq_tonality_limit {
            return mul_add(self.freq_multiplier - 1.0, self.freq_tonality_limit, freq);
        }
        freq * self.freq_multiplier
    }

    /// The spectral peaks of the energy across all channels.
    fn find_peaks(&mut self) {
        self.peaks.clear();
        let bands = self.bands;
        let mut start = 0;
        while start < bands {
            if self.energy[start] > self.smoothed_energy[start] {
                let mut end = start;
                let mut band_sum = 0.0f32;
                let mut energy_sum = 0.0f32;
                while end < bands && self.energy[end] > self.smoothed_energy[end] {
                    band_sum = mul_add(end as f32, self.energy[end], band_sum);
                    energy_sum += self.energy[end];
                    end += 1;
                }
                let avg_band = band_sum / energy_sum;
                let avg_freq = self.band_to_freq(avg_band);
                let peak = Peak {
                    input: avg_band,
                    output: self.freq_to_band(self.map_freq(avg_freq)),
                };
                // Reserved for every band in `configure`; peaks are at least two bands apart.
                if self.peaks.len() < self.peaks.capacity() {
                    self.peaks.push(peak);
                }
                start = end;
            }
            start += 1;
        }
    }

    fn update_output_map(&mut self) {
        let bands = self.bands as i32;
        let map = &mut self.output_map;
        let peaks = &self.peaks;
        if peaks.is_empty() {
            for (b, point) in map.iter_mut().enumerate() {
                *point = PitchMapPoint {
                    input_bin: b as f32,
                    freq_grad: 1.0,
                };
            }
            return;
        }
        let bottom_offset = peaks[0].input - peaks[0].output;
        for b in 0..bands.min(peaks[0].output.ceil() as i32) {
            map[b as usize] = PitchMapPoint {
                input_bin: b as f32 + bottom_offset,
                freq_grad: 1.0,
            };
        }
        // Interpolated between the peaks.
        for p in 1..peaks.len() {
            let (prev, next) = (peaks[p - 1], peaks[p]);
            let range_scale = 1.0 / (next.output - prev.output);
            let out_offset = prev.input - prev.output;
            let out_scale = next.input - next.output - prev.input + prev.output;
            let grad_scale = out_scale * range_scale;
            let start_bin = 0.max(prev.output.ceil() as i32);
            let end_bin = bands.min(next.output.ceil() as i32);
            for b in start_bin..end_bin {
                let r = (b as f32 - prev.output) * range_scale;
                let h = r * r * mul_add(-2.0, r, 3.0);
                let out_b = mul_add(h, out_scale, b as f32 + out_offset);

                let grad_h = 6.0 * r * (1.0 - r);
                let grad_b = mul_add(grad_h, grad_scale, 1.0);

                map[b as usize] = PitchMapPoint {
                    input_bin: out_b,
                    freq_grad: grad_b,
                };
            }
        }
        let last = peaks[peaks.len() - 1];
        let top_offset = last.input - last.output;
        for b in 0.max(last.output as i32)..bands {
            map[b as usize] = PitchMapPoint {
                input_bin: b as f32 + top_offset,
                freq_grad: 1.0,
            };
        }
    }

    /// The inverse of mapping the formants as `mapFreq` maps the frequencies.
    fn inv_map_formant(&self, freq: f32) -> f32 {
        if freq * self.inv_formant_multiplier > self.freq_tonality_limit {
            return mul_add(
                1.0 - self.formant_multiplier,
                self.freq_tonality_limit,
                freq,
            );
        }
        freq * self.inv_formant_multiplier
    }

    /// A very rough fundamental, in bands, from the three highest peaks of the formant metric.
    fn estimate_frequency(&mut self) -> f32 {
        let fm = &self.formant_metric;
        let bands = self.bands as i32;
        let mut peak_indices = [0usize; 3];
        for b in 1..(bands - 1).max(1) as usize {
            let e = fm[b];
            // Local maxima only.
            if e < fm[b - 1] || e <= fm[b + 1] {
                continue;
            }
            if e > fm[peak_indices[0]] {
                if e > fm[peak_indices[1]] {
                    if e > fm[peak_indices[2]] {
                        peak_indices = [peak_indices[1], peak_indices[2], b];
                    } else {
                        peak_indices = [peak_indices[1], b, peak_indices[2]];
                    }
                } else {
                    peak_indices[0] = b;
                }
            }
        }

        let mut peak_estimate = peak_indices[2] as i32;
        // The comparisons are in double: the literals 0.1 and 0.01 are.
        if fm[peak_indices[1]] as f64 > fm[peak_indices[2]] as f64 * 0.1 {
            let mut diff = (peak_estimate - peak_indices[1] as i32).abs();
            if diff > peak_estimate / 8 && diff < peak_estimate * 7 / 8 {
                peak_estimate %= diff;
            }
            if fm[peak_indices[0]] as f64 > fm[peak_indices[2]] as f64 * 0.01 {
                diff = (peak_estimate - peak_indices[0] as i32).abs();
                if diff > peak_estimate / 8 && diff < peak_estimate * 7 / 8 {
                    peak_estimate %= diff;
                }
            }
        }
        let weight = fm[peak_indices[2]];
        // Smoothed a bit.
        let weighted = mul_add(peak_estimate as f32, weight, -self.freq_estimate_weighted);
        self.freq_estimate_weighted = mul_add(weighted, 0.25, self.freq_estimate_weighted);
        self.freq_estimate_weight = mul_add(
            weight - self.freq_estimate_weight,
            0.25,
            self.freq_estimate_weight,
        );

        self.freq_estimate_weighted / (self.freq_estimate_weight + 1e-30)
    }

    fn update_formants(&mut self, step: usize) {
        let bands = self.bands;
        if step == 0 {
            self.formant_metric.fill(0.0);
            for c in 0..self.channels {
                for (b, bin) in self.channel_bands[c * bands..(c + 1) * bands]
                    .iter()
                    .enumerate()
                {
                    self.formant_metric[b] += bin.input_energy;
                }
            }
            self.freq_estimate = self.freq_to_band(self.formant_base_freq);
            if self.formant_base_freq <= 0.0 {
                self.freq_estimate = self.estimate_frequency();
            }
        } else if step == 1 {
            let mut decay = 1.0 - 1.0 / mul_add(self.freq_estimate, 0.5, 1.0);
            let mut e = 0.0f32;
            let fm = &mut self.formant_metric[..bands];
            for _ in 0..2 {
                for v in fm.iter_mut().rev() {
                    e = v.max(e * decay);
                    *v = e;
                }
                for v in fm.iter_mut() {
                    e = v.max(e * decay);
                    *v = e;
                }
            }
            decay = 1.0 / decay;
            for _ in 0..2 {
                for v in fm.iter_mut().rev() {
                    e = v.min(e * decay);
                    *v = e;
                }
                for v in fm.iter_mut() {
                    e = v.min(e * decay);
                    *v = e;
                }
            }
        } else {
            for b in 0..bands {
                let input_f = self.band_to_freq(b as f32);
                let mut output_f = if self.formant_compensation {
                    self.map_freq(input_f)
                } else {
                    input_f
                };
                output_f = self.inv_map_formant(output_f);

                let input_e = self.formant_metric[b];
                let target_e = self.formant_at(self.freq_to_band(output_f));

                let formant_ratio = target_e / (input_e + 1e-30);
                let energy_ratio = formant_ratio;

                for c in 0..self.channels {
                    // What decides the output energy, so this is what reaches the output.
                    self.channel_bands[c * bands + b].input_energy *= energy_ratio;
                }
            }
        }
    }

    /// `getFormant`: the formant metric, linearly interpolated at a fractional band.
    fn formant_at(&self, band: f32) -> f32 {
        if band < 0.0 {
            return 0.0;
        }
        let band = band.min(self.bands as f32);
        let floor_band = band.floor() as i32;
        let frac_band = band - floor_band as f32;
        let low = self.formant_metric[floor_band as usize];
        let high = self.formant_metric[floor_band as usize + 1];
        mul_add(high - low, frac_band, low)
    }
}
