//! The STFT's windows: signalsmith-linear's `DynamicSTFT::Kaiser`, `ApproximateConfinedGaussian`
//! and `forcePerfectReconstruction` (`stft.h`, commit 5668673), in `double` as the C++ computes
//! them and stored in `float` as it stores them.

use std::f64::consts::PI;

use zonus_dsp::contract::mul_add_f64;

/// `Kaiser`.
pub struct Kaiser {
    beta: f64,
    inv_b0: f64,
}

fn bessel0(x: f64) -> f64 {
    const SIGNIFICANCE_LIMIT: f64 = 1e-4;
    let mut result = 0.0;
    let mut term = 1.0;
    let mut m = 0.0;
    while term > SIGNIFICANCE_LIMIT {
        result += term;
        m += 1.0;
        term *= (x * x) / (4.0 * m * m);
    }
    result
}

fn heuristic_bandwidth(bandwidth: f64) -> f64 {
    let shaped = bandwidth + 8.0 / ((bandwidth + 3.0) * (bandwidth + 3.0));
    mul_add_f64(0.25, (3.0 - bandwidth).max(0.0), shaped)
}

/// The offset of a window's sample grid: `(size & 1) ? 1 : (isForSynthesis ? 0 : 2)`.
fn offset_i(size: usize, is_for_synthesis: bool) -> usize {
    if size & 1 == 1 {
        1
    } else if is_for_synthesis {
        0
    } else {
        2
    }
}

impl Kaiser {
    pub fn new(beta: f64) -> Self {
        Self {
            beta,
            inv_b0: 1.0 / bessel0(beta),
        }
    }

    pub fn with_bandwidth(bandwidth: f64, heuristic_optimal: bool) -> Self {
        Self::new(Self::bandwidth_to_beta(bandwidth, heuristic_optimal))
    }

    pub fn bandwidth_to_beta(bandwidth: f64, heuristic_optimal: bool) -> f64 {
        let mut bandwidth = bandwidth;
        if heuristic_optimal {
            bandwidth = heuristic_bandwidth(bandwidth);
        }
        bandwidth = bandwidth.max(2.0);
        let alpha = mul_add_f64(bandwidth * bandwidth, 0.25, -1.0).sqrt();
        alpha * PI
    }

    pub fn fill(&self, data: &mut [f32], size: usize, warp: f64, is_for_synthesis: bool) {
        let inv_size = 1.0 / size as f64;
        let offset = offset_i(size, is_for_synthesis);
        for (i, d) in data.iter_mut().enumerate().take(size) {
            let mut r = mul_add_f64((2 * i + offset) as f64, inv_size, -1.0);
            r = (r + warp) / mul_add_f64(r, warp, 1.0);
            let arg = mul_add_f64(-r, r, 1.0).sqrt();
            *d = (bessel0(self.beta * arg) * self.inv_b0) as f32;
        }
        if warp != 0.0 {
            warp_vertically(data, size, warp);
        }
    }
}

/// "Warp window vertically as well, to restore some width" — both windows end with it.
fn warp_vertically(data: &mut [f32], size: usize, warp: f64) {
    for d in data.iter_mut().take(size) {
        // `2*data[i] - 1` is `float` arithmetic; the rest is `double`.
        let shaped = zonus_dsp::contract::mul_add(2.0, *d, -1.0) as f64;
        let scale = ((warp + 1.0) / mul_add_f64(warp, shaped, 1.0)).sqrt();
        *d = (*d as f64 * scale) as f32;
    }
}

/// `ApproximateConfinedGaussian`.
pub struct ApproximateConfinedGaussian {
    gaussian_factor: f64,
}

impl ApproximateConfinedGaussian {
    pub fn bandwidth_to_sigma(bandwidth: f64) -> f64 {
        0.3 / bandwidth.sqrt()
    }

    pub fn with_bandwidth(bandwidth: f64) -> Self {
        Self::new(Self::bandwidth_to_sigma(bandwidth))
    }

    pub fn new(sigma: f64) -> Self {
        Self {
            gaussian_factor: 0.0625 / (sigma * sigma),
        }
    }

    fn gaussian(&self, x: f64) -> f64 {
        (-x * x * self.gaussian_factor).exp()
    }

    pub fn fill(&self, data: &mut [f32], size: usize, warp: f64, is_for_synthesis: bool) {
        let inv_size = 1.0 / size as f64;
        let offset_scale = self.gaussian(1.0) / (self.gaussian(3.0) + self.gaussian(-1.0));
        let norm = 1.0
            / mul_add_f64(
                -(2.0 * offset_scale),
                self.gaussian(2.0),
                self.gaussian(0.0),
            );
        let offset = offset_i(size, is_for_synthesis);
        for (i, d) in data.iter_mut().enumerate().take(size) {
            let mut r = mul_add_f64((2 * i + offset) as f64, inv_size, -1.0);
            r = (r + warp) / mul_add_f64(r, warp, 1.0);
            let shape = mul_add_f64(
                -offset_scale,
                self.gaussian(r - 2.0) + self.gaussian(r + 2.0),
                self.gaussian(r),
            );
            *d = (norm * shape) as f32;
        }
        if warp != 0.0 {
            warp_vertically(data, size, warp);
        }
    }
}

/// `forcePerfectReconstruction`: each phase of the hop scaled so its squares sum to one. The
/// squares are `float` products added into a `double`, as in the C++ (`sum2 += data*data`).
pub fn force_perfect_reconstruction(data: &mut [f32], window_length: usize, interval: usize) {
    for i in 0..interval {
        let mut sum2 = 0.0f64;
        let mut index = i;
        while index < window_length {
            sum2 += (data[index] * data[index]) as f64;
            index += interval;
        }
        let factor = 1.0 / sum2.sqrt();
        let mut index = i;
        while index < window_length {
            data[index] = (data[index] as f64 * factor) as f32;
            index += interval;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kaiser_window_peaks_at_one_in_the_middle_and_tapers() {
        let mut w = vec![0.0f32; 1440];
        Kaiser::with_bandwidth(4.0, true).fill(&mut w, 1440, 0.0, true);
        println!("w[0] {} w[720] {} w[1439] {}", w[0], w[720], w[1439]);
        assert_eq!(w[720], 1.0);
        assert!(w[0] < 0.05 && w[1439] < 0.05);
    }
}
