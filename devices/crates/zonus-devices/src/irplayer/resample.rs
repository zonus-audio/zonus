//! A response moved to another rate by four-point Lagrange interpolation when a file
//! loads, written from the published algorithm
//! (T. I. Laakso, V. Valimaki, M. Karjalainen, U. K. Laine, "Splitting the unit delay", IEEE Signal
//! Processing Magazine 13(1), 1996, section on Lagrange interpolation).
//!
//! Output sample `m` is the input read at `t = m * ratio` (`ratio` input samples per output one):
//! with `i = floor (t)` and `d = t - i`, the third-order Lagrange polynomial through the input at
//! `i - 1`, `i`, `i + 1` and `i + 2`, evaluated at `i + d`. Its taps (the formula's `prod_{j != k}
//! (D - j) / (k - j)` with `D = d + 1` over the points `0..=3`) sum to one and are exact for a
//! cubic, so a sample on the grid (`d = 0`) is copied unchanged and the delay is `d` at low
//! frequencies: an impulse lands where `t` puts it. There is no anti-alias filter, as in the C++:
//! moving a response down in rate folds what lies above the new Nyquist back into the band (held
//! to its measured criteria in the tests, not hidden). Samples before the first and after the last
//! read as silence.

/// The four taps for the points `i - 1`, `i`, `i + 1`, `i + 2` at fraction `d` of `[0, 1)`.
pub fn taps(d: f64) -> [f64; 4] {
    let (dm1, d1, d2) = (d - 1.0, d + 1.0, d - 2.0);
    [
        -d * dm1 * d2 / 6.0,
        d1 * dm1 * d2 / 2.0,
        -d1 * d * d2 / 2.0,
        d1 * d * dm1 / 6.0,
    ]
}

/// `input` at `ratio` input samples per output sample, `frames` samples of it.
pub fn resample(input: &[f32], ratio: f64, frames: usize) -> Vec<f32> {
    let at = |i: i64| -> f64 {
        usize::try_from(i)
            .ok()
            .and_then(|i| input.get(i))
            .map_or(0.0, |v| f64::from(*v))
    };
    (0..frames)
        .map(|m| {
            let t = m as f64 * ratio;
            let i = t.floor();
            let h = taps(t - i);
            let i = i as i64;
            (h[0] * at(i - 1) + h[1] * at(i) + h[2] * at(i + 1) + h[3] * at(i + 2)) as f32
        })
        .collect()
}

/// How many samples `frames` of input at `from` Hz make at `to` Hz (C++ `ceil (frames / ratio)`).
pub fn frames_at(frames: usize, from: f64, to: f64) -> usize {
    (frames as f64 / (from / to)).ceil() as usize
}

/// Every channel of a response from `from` Hz to `to` Hz, at most `limit` samples long.
pub fn resample_channels(channels: &[Vec<f32>], from: f64, to: f64, limit: usize) -> Vec<Vec<f32>> {
    let ratio = from / to;
    channels
        .iter()
        .map(|c| resample(c, ratio, frames_at(c.len(), from, to).min(limit).max(1)))
        .collect()
}
