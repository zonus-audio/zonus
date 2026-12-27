//! The one place seconds become samples and back (the port of `engine/TimeConv.h`).
//!
//! It lives in the model rather than the engine because the document is what stores seconds and
//! `boxtime` is the seam that reads them; the engine depends on the model and uses it from here.
//!
//! **Why a project stores seconds.** A sample is a unit of the sample rate, and the music is not: a
//! clip one second in at 44.1 kHz is 44 100 samples in, and reading that same number at 48 kHz puts
//! it at 0.919 s. Zonus stored samples, so changing a project's rate slid every clip forward in time
//! while the ruler, computed from the new rate, did not, and the picture came apart from the sound.
//! REAPER stores seconds for exactly this reason: `POSITION`, `LENGTH`, `SOFFS`, envelope points and
//! markers are all seconds in a `.RPP`, and its `SAMPLERATE` is recorded with nothing depending on
//! it.
//!
//! **Why it is one type and not two lines at each call site.** Converting a position is obvious.
//! Converting a LENGTH is not, and getting it wrong is a one-sample gap between clips that were
//! butted together:
//!
//! ```text
//! round(len * r)                              -- WRONG: two abutting clips can end up overlapping
//!                                                or leaving a hole, depending on where they sit
//! round((start+len) * r) - round(start * r)   -- right: edges are rounded, spans follow
//! ```
//!
//! A span is the difference of two rounded edges, never a rounded duration. Measured over 200
//! abutting spans whose length is exactly 22 050.5 samples: the edge rule leaves 0 gaps and 0
//! overlaps, and the naive rule disagrees with it on 105 of the 200. A fixture of half-second clips
//! would not have shown it, because half a second at 44.1 kHz is 22 050 samples exactly.
//!
//! **Precision.** A double holds three hours of seconds to about 2 µs, a tenth of a sample at
//! 48 kHz, so the stored value is never what loses accuracy. The rounding is.
//!
//! **The rate is whichever governs the number being converted**, which in Zonus is the ENGINE's
//! rate, for offsets into media as much as for timeline positions. Measured rather than assumed:
//! the RAM importer resamples on the way in and a streamed source presents the engine's rate, so
//! three seconds of a 44.1 kHz file in a 48 kHz project reads as 144 000 samples, not 132 300.

/// A count of samples, or a sample position.
pub type SampleCount = i64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeConv {
    rate_hz: f64,
}

impl TimeConv {
    /// A rate of zero or less makes a converter that answers zero rather than dividing by it.
    pub fn new(sample_rate: f64) -> Self {
        Self {
            rate_hz: if sample_rate > 0.0 { sample_rate } else { 0.0 },
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate_hz
    }

    pub fn valid(&self) -> bool {
        self.rate_hz > 0.0
    }

    /// A point in time, rounded to nearest (halves away from zero, like `llround`): an edge lands
    /// on the sample it is closest to. A non-finite value from a corrupt document is 0, never a
    /// wild index.
    pub fn to_samples(&self, seconds: f64) -> SampleCount {
        if !self.valid() || !seconds.is_finite() {
            return 0;
        }
        (seconds * self.rate_hz).round() as SampleCount
    }

    pub fn to_seconds(&self, samples: SampleCount) -> f64 {
        if self.valid() {
            samples as f64 / self.rate_hz
        } else {
            0.0
        }
    }

    /// How many samples a span covers, measured from where it STARTS: the difference of two
    /// rounded edges, so two spans that abut in seconds still abut in samples. Never negative.
    pub fn span_length(&self, start_seconds: f64, length_seconds: f64) -> SampleCount {
        if !self.valid() || !start_seconds.is_finite() || !length_seconds.is_finite() {
            return 0;
        }
        let from = self.to_samples(start_seconds);
        let to = self.to_samples(start_seconds + length_seconds);
        (to - from).max(0)
    }

    /// The seconds a span of `samples` covers when it starts at `start_seconds`. The inverse of
    /// `span_length`, and the one to use when writing a length back into the document.
    pub fn span_seconds(&self, start_seconds: f64, samples: SampleCount) -> f64 {
        if !self.valid() {
            return 0.0;
        }
        let from = self.to_samples(start_seconds);
        self.to_seconds(from + samples.max(0)) - start_seconds
    }
}
