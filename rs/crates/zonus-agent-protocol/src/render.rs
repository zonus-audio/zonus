use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::NamedRegion;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum RenderRequest {
    /// Render WAV audio after the user chooses the destination in Zonus.
    RenderAudio {
        /// Explicit timeline seconds or the exact name of a region. Omit for the whole project.
        range: Option<RenderRange>,
        /// Omit for the master mix.
        #[serde(default)]
        target: RenderTarget,
        /// Extra audio after the range (0 to 30 seconds). Defaults to zero.
        #[serde(default)]
        tail_seconds: f64,
        /// 16, 24 or 32 (float). Defaults to 32-bit float.
        bit_depth: Option<u16>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum RenderRange {
    Seconds(SecondsRange),
    Region(NamedRegion),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SecondsRange {
    /// Start in seconds on the timeline.
    pub start: f64,
    /// Exclusive end in seconds on the timeline.
    pub end: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RenderTarget {
    #[default]
    Master,
    /// One post-fader WAV per requested track or folder.
    Tracks { track_ids: Vec<Uuid> },
    /// One WAV per top-level track or folder, mapped to the master channels before master processing.
    Stems,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum RenderResponse {
    RenderAudio { files: Vec<String> },
}
