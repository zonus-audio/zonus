use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::RenderRange;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum AnalysisRequest {
    /// Analyse an offline render and return loudness, peaks, correlation and octave-band energy.
    Measure {
        /// Explicit timeline seconds or the exact name of a region. Omit for the whole project.
        range: Option<RenderRange>,
        /// Post-fader output of this track or folder. Omit for the master mix.
        track_id: Option<Uuid>,
    },
    /// Match the master to a loudness target while observing a measured true-peak ceiling.
    MatchLoudness {
        target_lufs: f64,
        /// Ceiling in dBTP.
        max_true_peak: f64,
        /// Explicit timeline seconds or the exact name of a region. Omit for the whole project.
        range: Option<RenderRange>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum AnalysisResponse {
    Measure {
        track_id: Option<Uuid>,
        start_seconds: f64,
        end_seconds: f64,
        report: AnalysisReport,
    },
    MatchLoudness {
        start_seconds: f64,
        end_seconds: f64,
        limiter_id: Option<Uuid>,
        rounds: Vec<LoudnessRound>,
        /// The zero-based index of the settings kept in the project (zero is the baseline).
        applied_round: usize,
        changed: bool,
        stop: LoudnessStop,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoudnessRound {
    pub master_gain: f32,
    pub limiter_input_db: Option<f32>,
    pub limiter_ceiling_db: Option<f32>,
    pub integrated_lufs: Option<f64>,
    pub true_peak_dbtp: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoudnessStop {
    Matched,
    NoMeasurableLoudness,
    PeakCeiling,
    FaderLimit,
    LimiterLimit,
    NoProgress,
    RoundLimit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnalysisReport {
    pub sample_rate_hz: f64,
    pub channels: usize,
    pub frames: u64,
    pub integrated_lufs: Option<f64>,
    pub short_term_max_lufs: Option<f64>,
    pub momentary_max_lufs: Option<f64>,
    pub loudness_range_lu: Option<f64>,
    pub true_peak_dbtp: Option<f64>,
    pub sample_peak_dbfs: Option<f64>,
    pub crest_factor_db: Option<f64>,
    pub stereo_correlation: Option<f64>,
    pub octave_bands: Vec<OctaveBand>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OctaveBand {
    pub center_hz: f64,
    pub lower_hz: f64,
    pub upper_hz: f64,
    /// Band power averaged across channels, where a full-scale DC signal has total power 1.
    pub mean_square: f64,
}
