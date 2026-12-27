use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum ImportRequest {
    /// Import local audio files into the open project, one new track per file, all starting together.
    ImportAudio {
        /// Absolute paths to audio files on the machine running Zonus, in track order.
        #[cfg_attr(feature = "schema", schemars(length(min = 1)))]
        paths: Vec<String>,
        /// Start position in nonnegative timeline seconds. Omit to use the current playhead.
        position_seconds: Option<f64>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum ImportResponse {
    ImportAudio {
        imported: Vec<ImportedAudio>,
        failures: Vec<AudioImportFailure>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedAudio {
    pub path: String,
    pub track_id: Uuid,
    pub clip_id: Uuid,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioImportFailure {
    pub path: String,
    pub reason: String,
}
