use serde::{Deserialize, Serialize};

use super::TimelineMarker;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum TimelineEdit {
    /// Add a point marker at a nonnegative timeline position in seconds.
    AddMarker { name: String, position: f64 },
    /// Add a timeline region. Start and end are nonnegative seconds and end must be after start.
    AddRegion { name: String, start: f64, end: f64 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum TimelineEditResult {
    AddMarker { marker: TimelineMarker },
    AddRegion { region: TimelineMarker },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct NamedRegion {
    /// Exact, case-sensitive name of a unique timeline region.
    pub region: String,
}
