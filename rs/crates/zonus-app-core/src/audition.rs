//! The Browser's audition (C++ `AuditionBar` and `computeMonoPeaks`): a whole file's waveform as
//! mono peaks, one per bucket, and where a click on it seeks to.

/// `buckets` mono peaks over `len` samples of `channels` channels: each the loudest magnitude any
/// channel has in its bucket, at most 1. `magnitude(channel, start, n)` reads the source.
pub fn mono_peaks(
    len: usize,
    channels: usize,
    buckets: usize,
    magnitude: &dyn Fn(usize, i64, usize) -> f32,
) -> Vec<f32> {
    if len == 0 || buckets == 0 || channels == 0 {
        return Vec::new();
    }
    let per = (len / buckets).max(1);
    (0..buckets)
        .map_while(|b| {
            let start = b * per;
            (start < len).then(|| {
                let n = per.min(len - start);
                (0..channels)
                    .map(|c| magnitude(c, start as i64, n))
                    .fold(0.0f32, f32::max)
                    .min(1.0)
            })
        })
        .collect()
}

/// The audition bar's mono peaks from a file's summary (a media's stored `.wfc`, or one built for
/// it), `frames` of the file long -- 0 when its header does not say, and then the summary's own
/// extent -- in `buckets`: what the bar draws for a chosen file without reading the audio again.
/// Empty when the summary is not built.
pub fn summary_peaks(
    peaks: &zonus_media::peaks::WaveformPeaks,
    frames: usize,
    buckets: usize,
) -> Vec<f32> {
    if !peaks.is_built() {
        return Vec::new();
    }
    let frames = if frames > 0 {
        frames
    } else {
        peaks.buckets() * zonus_media::peaks::BUCKET_SAMPLES
    };
    mono_peaks(frames, peaks.channels(), buckets, &|c, at, n| {
        let (lo, hi) = peaks.query(c, at, at + n as i64);
        lo.abs().max(hi.abs())
    })
}

/// Where in a file of `length` samples a click at `fraction` (0..1 across the waveform) seeks.
pub fn seek_to(length: i64, fraction: f64) -> i64 {
    (fraction.clamp(0.0, 1.0) * length.max(0) as f64).round() as i64
}
