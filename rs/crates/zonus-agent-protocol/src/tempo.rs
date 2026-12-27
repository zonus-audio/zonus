use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::NamedRegion;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum TempoRequest {
    /// Move the nearest bar line onto the given timeline position in seconds.
    AlignBars { position: f64 },
    /// Set a tempo point at a project grid beat, in quarter notes. The transition leads into it.
    SetTempoPoint {
        position: f64,
        bpm: f64,
        transition: TempoTransition,
    },
    /// Remove the tempo point at a project grid beat, in quarter notes. The first point stays.
    RemoveTempoPoint { position: f64 },
    /// Set the time signature at a zero-based bar, for example "7/8". Each component is 1–64.
    SetMeter { bar: i32, signature: String },
    /// Multiply the tempo inside a range, keeping the tempo outside it.
    ScaleTempo { range: TempoRange, factor: f64 },
    /// Replace the range with a ramp down to the target, keeping later tempo points.
    Ritardando { range: TempoRange, to_bpm: f64 },
    /// Set Follow Project Tempo on an audio clip by ID.
    FollowTempo { clip_id: Uuid, on: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum TempoTransition {
    Ramp,
    Jump,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BeatRange {
    /// Inclusive start on the project grid, in quarter-note beats.
    pub start: f64,
    /// End on the project grid, in quarter-note beats. Scaling excludes this beat.
    pub end: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum TempoRange {
    Beats(BeatRange),
    Region(NamedRegion),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum DetectRequest {
    /// Analyse an audio clip and write the detected tempo map and the clip's native tempo.
    DetectTempo { clip_id: Uuid },
    /// Analyse an audio clip and re-anchor the tempo map to its detected downbeats.
    DetectBars { clip_id: Uuid },
    /// Analyse an audio clip and write tempo points that follow its detected beats.
    DetectBeatGrid { clip_id: Uuid },
}

/// Echo the tool and clip in the reply. A completed search with no clear result has changed=false.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectResponse {
    #[serde(flatten)]
    pub request: DetectRequest,
    pub changed: bool,
    pub notice: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TempoTool {
    AlignBars,
    SetTempoPoint,
    RemoveTempoPoint,
    SetMeter,
    ScaleTempo,
    Ritardando,
    FollowTempo,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TempoResponse {
    pub tool: TempoTool,
    pub changed: bool,
}
