//! The fader law (the C++ `sdk/ui/MixerStripMath`'s taper): gain to 0..1 travel and back. The ONE
//! derivation of it, so an on-screen fader, a drawn header fader and a MIDI fader put unity in the
//! same place -- which is why it lives in the model, below every one of them.

/// The fader tops out at +6 dB.
pub const FADER_TOP_DB: f32 = 6.0;
/// This dB value sits at the fader's mid-travel (the taper).
pub const FADER_MID_DB: f32 = -8.0;

pub fn db_to_gain(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}
/// ~1.995
pub fn fader_top_gain() -> f32 {
    db_to_gain(FADER_TOP_DB)
}
/// ~0.398, the skew mid-point.
pub fn fader_mid_gain() -> f32 {
    db_to_gain(FADER_MID_DB)
}

/// A range with a skew: a proportion of the travel to a power.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkewedRange {
    pub start: f32,
    pub end: f32,
    pub skew: f32,
}

impl SkewedRange {
    /// `setSkewForCentre`: `centre` lands at half the travel.
    pub fn with_centre(start: f32, end: f32, centre: f32) -> Self {
        let skew = 0.5f32.ln() / ((centre - start) / (end - start)).ln();
        Self { start, end, skew }
    }
    pub fn convert_to_0to1(&self, v: f32) -> f32 {
        let p = ((v - self.start) / (self.end - self.start)).clamp(0.0, 1.0);
        if self.skew == 1.0 {
            p
        } else {
            p.powf(self.skew)
        }
    }
    pub fn convert_from_0to1(&self, p: f32) -> f32 {
        let mut p = p.clamp(0.0, 1.0);
        if self.skew != 1.0 && p > 0.0 {
            p = (p.ln() / self.skew).exp();
        }
        self.start + (self.end - self.start) * p
    }
}

/// Gain to 0..1 travel and back, with the taper.
pub fn fader_range() -> SkewedRange {
    SkewedRange::with_centre(0.0, fader_top_gain(), fader_mid_gain())
}
