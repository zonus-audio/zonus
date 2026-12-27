//! The half-bin ("modified") real FFT the STFT runs on: signalsmith-linear's
//! `RealFFT<float, false, true>` (`fft.h`, commit 5668673), the split-complex path the C++ takes
//! because its complex FFT (`Pow2FFT<float>` on Accelerate) prefers split input.
//!
//! The spectrum is `X[k] = sum_n x[n] e^(-2 pi i (k + 1/2) n / N)` for `k < N/2`, unnormalised both
//! ways, so a forward and an inverse multiply by `N` (the STFT divides it out through its window
//! products, which carry the same `N`). It is built as the C++ builds it: the real input packed into
//! `N/2` complex samples and twisted by half a bin, one complex FFT of `N/2`, and a twiddle pass that
//! untangles the even and odd halves. Only the complex FFT is not translated: the C++ runs its own
//! mixed-radix `SplitFFT` around vDSP's power-of-two FFT; this runs `rustfft`, which is unnormalised
//! in both directions like vDSP. Same transform, different rounding — the reason the engine is class B.

use std::f64::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use zonus_dsp::contract::mul_add;

/// `SplitFFT::fastSizeAbove`: the smallest `2^n * m` (m in 1..=8, never 7) at or above `size`.
pub fn complex_fast_size_above(size: usize) -> usize {
    let mut pow2 = 1usize;
    while pow2 < 16 && pow2 < size {
        pow2 *= 2;
    }
    while pow2 * 8 < size {
        pow2 *= 2;
    }
    let mut multiple = size.div_ceil(pow2); // 1..=8
    if multiple == 7 {
        multiple += 1;
    }
    multiple * pow2
}

/// `RealFFT::fastSizeAbove`.
pub fn real_fast_size_above(size: usize) -> usize {
    complex_fast_size_above(size.div_ceil(2)) * 2
}

/// `std::polar(Sample(1), theta)` in libc++: `1 * cos`, `1 * sin`, both exact.
#[inline]
pub(crate) fn polar(theta: f32) -> Complex<f32> {
    Complex::new(theta.cos(), theta.sin())
}

#[derive(Default)]
pub struct ModifiedRealFft {
    size: usize,
    forward: Option<Arc<dyn Fft<f32>>>,
    inverse: Option<Arc<dyn Fft<f32>>>,
    tmp_time: Vec<Complex<f32>>,
    tmp_freq: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    twiddles: Vec<Complex<f32>>,
    half_bin_twists: Vec<Complex<f32>>,
}

impl ModifiedRealFft {
    /// `RealFFT::resize`. Allocates.
    pub fn resize(&mut self, size: usize) {
        let h_size = size / 2;
        self.size = size;
        self.tmp_time = vec![Complex::new(0.0, 0.0); h_size];
        self.tmp_freq = vec![Complex::new(0.0, 0.0); h_size];

        // The rotation by -i is baked into the twiddles, as in the C++ (`halfBinShift` branch).
        self.twiddles = (0..h_size / 2 + 1)
            .map(|i| {
                let rot_phase = zonus_dsp::contract::mul_add_f64(
                    i as f64 + 0.5,
                    -2.0 * PI / size as f64,
                    -(PI / 2.0),
                ) as f32;
                polar(rot_phase)
            })
            .collect();
        self.half_bin_twists = (0..h_size)
            .map(|i| {
                let twist_phase = (-2.0 * PI * i as f64 / size as f64) as f32;
                polar(twist_phase)
            })
            .collect();

        if h_size > 0 {
            let mut planner = FftPlanner::<f32>::new();
            let forward = planner.plan_fft_forward(h_size);
            let inverse = planner.plan_fft_inverse(h_size);
            let scratch_len = forward
                .get_outofplace_scratch_len()
                .max(inverse.get_outofplace_scratch_len());
            self.scratch = vec![Complex::new(0.0, 0.0); scratch_len];
            self.forward = Some(forward);
            self.inverse = Some(inverse);
        } else {
            self.scratch.clear();
            self.forward = None;
            self.inverse = None;
        }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// `fft(time, freq)`: `time` holds `size()` samples, `freq` receives `size() / 2` bins.
    pub fn fft(&mut self, time: &[f32], freq: &mut [Complex<f32>]) {
        let h_size = self.tmp_time.len();
        let Some(forward) = self.forward.as_ref() else {
            return;
        };
        for i in 0..h_size {
            let (tr, ti) = (time[2 * i], time[2 * i + 1]);
            let twist = self.half_bin_twists[i];
            self.tmp_time[i] = Complex::new(
                mul_add(tr, twist.re, -(ti * twist.im)),
                mul_add(ti, twist.re, tr * twist.im),
            );
        }
        forward.process_outofplace_with_scratch(
            &mut self.tmp_time,
            &mut self.tmp_freq,
            &mut self.scratch,
        );
        let f = &self.tmp_freq;
        for i in 0..h_size / 2 + 1 {
            let conj_i = h_size - 1 - i;
            let twiddle = self.twiddles[i];

            let odd_r = (f[i].re + f[conj_i].re) * 0.5;
            let odd_i = (f[i].im - f[conj_i].im) * 0.5;
            let even_ir = (f[i].re - f[conj_i].re) * 0.5;
            let even_ii = (f[i].im + f[conj_i].im) * 0.5;
            let even_rot_minus_ir = mul_add(even_ir, twiddle.re, -(even_ii * twiddle.im));
            let even_rot_minus_ii = mul_add(even_ii, twiddle.re, even_ir * twiddle.im);

            freq[i] = Complex::new(odd_r + even_rot_minus_ir, odd_i + even_rot_minus_ii);
            freq[conj_i] = Complex::new(odd_r - even_rot_minus_ir, even_rot_minus_ii - odd_i);
        }
    }

    /// `ifft(freq, time)`: `size() / 2` bins in, `size()` samples out, scaled by `size()`.
    pub fn ifft(&mut self, freq: &[Complex<f32>], time: &mut [f32]) {
        let h_size = self.tmp_time.len();
        let Some(inverse) = self.inverse.as_ref() else {
            return;
        };
        for i in 0..h_size / 2 + 1 {
            let conj_i = h_size - 1 - i;
            let twiddle = self.twiddles[i];

            // `freq[i] + conj(freq[conjI])` and `freq[i] - conj(freq[conjI])`, componentwise.
            let odd = Complex::new(freq[i].re + freq[conj_i].re, freq[i].im - freq[conj_i].im);
            let even_rot_minus_i =
                Complex::new(freq[i].re - freq[conj_i].re, freq[i].im + freq[conj_i].im);
            let even_i = Complex::new(
                mul_add(
                    even_rot_minus_i.re,
                    twiddle.re,
                    even_rot_minus_i.im * twiddle.im,
                ),
                mul_add(
                    even_rot_minus_i.im,
                    twiddle.re,
                    -(even_rot_minus_i.re * twiddle.im),
                ),
            );

            self.tmp_freq[i] = Complex::new(odd.re + even_i.re, odd.im + even_i.im);
            self.tmp_freq[conj_i] = Complex::new(odd.re - even_i.re, even_i.im - odd.im);
        }
        inverse.process_outofplace_with_scratch(
            &mut self.tmp_freq,
            &mut self.tmp_time,
            &mut self.scratch,
        );
        for i in 0..h_size {
            let t = self.tmp_time[i];
            let twist = self.half_bin_twists[i];
            time[2 * i] = mul_add(t.re, twist.re, t.im * twist.im);
            time[2 * i + 1] = mul_add(t.im, twist.re, -(t.re * twist.im));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The transform the C++ computes, by its definition, in f64.
    fn reference(x: &[f32]) -> Vec<(f64, f64)> {
        let n = x.len();
        (0..n / 2)
            .map(|k| {
                let mut acc = (0.0, 0.0);
                for (i, &v) in x.iter().enumerate() {
                    let ph = -2.0 * PI * (k as f64 + 0.5) * i as f64 / n as f64;
                    acc.0 += v as f64 * ph.cos();
                    acc.1 += v as f64 * ph.sin();
                }
                acc
            })
            .collect()
    }

    #[test]
    fn the_sizes_are_the_split_ffts() {
        // 30 ms, 60 ms and 120 ms at 48 kHz, through the STFT's `fastSizeAbove((block + 1) / 2) * 2`.
        for (block, want) in [
            (1440usize, 1536usize),
            (2880, 3072),
            (5760, 6144),
            (1323, 1536),
        ] {
            let got = real_fast_size_above(block.div_ceil(2)) * 2;
            println!("block {block}: fft {got} (want {want})");
            assert_eq!(got, want);
        }
    }

    #[test]
    fn it_is_the_half_bin_transform_unnormalised_both_ways() {
        for n in [16usize, 24, 96, 384] {
            let x: Vec<f32> = (0..n)
                .map(|i| ((i * 7919) % 97) as f32 / 97.0 - 0.5)
                .collect();
            let mut fft = ModifiedRealFft::default();
            fft.resize(n);
            let mut spec = vec![Complex::new(0.0f32, 0.0); n / 2];
            fft.fft(&x, &mut spec);
            let want = reference(&x);
            let worst = spec
                .iter()
                .zip(&want)
                .map(|(g, w)| ((g.re as f64 - w.0).abs()).max((g.im as f64 - w.1).abs()))
                .fold(0.0, f64::max);
            let mut back = vec![0.0f32; n];
            fft.ifft(&spec, &mut back);
            let round_trip = back
                .iter()
                .zip(&x)
                .map(|(b, v)| (*b as f64 / n as f64 - *v as f64).abs())
                .fold(0.0, f64::max);
            println!("n {n}: worst bin error {worst:e}, round trip / n error {round_trip:e}");
            assert!(worst < 1e-4 && round_trip < 1e-5);
        }
    }
}
