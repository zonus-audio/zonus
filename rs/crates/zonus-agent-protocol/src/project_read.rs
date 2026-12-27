//! Project inspection requests and domain results. Times have explicit units on the wire.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ParameterDisplay;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FindQuery {
    /// Match a substring of the device name or type identifier, ignoring case.
    Device { text: String },
    /// Match a substring of the parameter ID or name, ignoring case.
    Parameter { text: String },
    /// Match a substring of the clip name, ignoring case.
    Clip { text: String },
    /// Match the exact packed ARGB track colour (zero is the default).
    TrackColour { argb: u32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectDescription {
    pub project_id: Uuid,
    pub name: Option<String>,
    pub sample_rate_hz: f64,
    pub master_output_bus: String,
    pub output_buses: Vec<AudioBus>,
    pub tempo_beat_offset: f64,
    pub tempo: Vec<TempoPoint>,
    pub meter: Vec<MeterPoint>,
    pub markers: Vec<TimelineMarker>,
    pub tracks: Vec<TrackDescription>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioBus {
    pub name: String,
    pub channels: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TempoPoint {
    /// Position on the project grid, in quarter-note beats.
    pub beat: f64,
    pub bpm: f64,
    /// Whether the tempo ramps from the preceding point into this one.
    pub ramp_from_previous: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeterPoint {
    /// Zero-based bar index.
    pub bar: i32,
    pub numerator: i32,
    pub denominator: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimelineMarker {
    pub name: String,
    pub start_seconds: f64,
    /// Zero for a point marker.
    pub length_seconds: f64,
    pub colour_argb: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackDescription {
    pub track_id: Uuid,
    pub name: String,
    pub master: bool,
    pub vca: bool,
    pub folder: bool,
    pub colour_argb: u32,
    pub channels: i32,
    pub gain: f32,
    pub pan: f32,
    pub muted: bool,
    pub soloed: bool,
    pub routing: TrackRouting,
    pub fx_bypassed: bool,
    pub fx_trees: Vec<FxTree>,
    pub clips: Vec<ClipDescription>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackRouting {
    pub parent_track_id: Option<Uuid>,
    pub parent_or_master_send: bool,
    pub parent_channels: ChannelMapping,
    pub audio_input_bus: String,
    pub midi_input: String,
    pub midi_output: String,
    pub midi_output_channel: i32,
    pub vca_master_ids: Vec<Uuid>,
    pub sends: Vec<Send>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ChannelMapping {
    pub source_first: i32,
    pub source_count: i32,
    pub destination_first: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SendDestination {
    Track { track_id: Uuid },
    Hardware { bus: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Send {
    pub destination: SendDestination,
    /// 0 post-fader, 1 pre-fader, 2 pre-FX.
    pub tap: i32,
    pub gain: f32,
    pub pan: f32,
    pub muted: bool,
    pub phase_inverted: bool,
    pub channels: ChannelMapping,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FxTree {
    pub tree_id: Uuid,
    pub tap: FxPathPoint,
    pub return_point: FxPathPoint,
    pub enabled: bool,
    pub wet: f32,
    pub layout: FxNode,
    pub devices: Vec<DeviceSummary>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FxPathPoint {
    PrePan,
    PostPan,
    PostFader,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FxNode {
    Device { device_id: Uuid },
    Serial { children: Vec<FxNode> },
    Parallel { children: Vec<FxNode> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceSummary {
    pub device_id: Uuid,
    pub name: String,
    pub identifier: String,
    pub hosted: bool,
    pub bypassed: bool,
    pub muted: bool,
    pub missing_reason: Option<String>,
    pub sidechains: Vec<Sidechain>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sidechain {
    pub input_index: i32,
    pub source_track_id: Uuid,
    pub tap: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceDescription {
    pub track_id: Uuid,
    pub tree_id: Uuid,
    pub device: DeviceSummary,
    pub parameters: Vec<Parameter>,
    /// Its automation lanes, by parameter ID, or "mix".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automation: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Parameter {
    pub id: String,
    pub name: Option<String>,
    /// Range and live value in the plugin's own units, available for a running device.
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub current: Option<f64>,
    /// The stored value. Hosted devices store normalised values.
    pub stored: Option<f64>,
    #[serde(flatten)]
    pub display: ParameterDisplay,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipKind {
    Audio,
    Midi,
    Comp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipDescription {
    pub clip_id: Uuid,
    pub kind: ClipKind,
    pub name: String,
    pub start_seconds: f64,
    pub length_seconds: f64,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SearchMatch {
    Device {
        track_id: Uuid,
        device: DeviceSummary,
    },
    Parameter {
        track_id: Uuid,
        device_id: Uuid,
        parameter: Parameter,
    },
    Clip {
        track_id: Uuid,
        clip: ClipDescription,
    },
    Track {
        track: super::TrackSummary,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MixCheck {
    pub metering_available: bool,
    pub device_status_available: bool,
    /// Whether the app could tell which tracks have a running instrument.
    pub instrument_status_available: bool,
    pub issues: Vec<MixIssue>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MixIssue {
    Clipping {
        track_id: Uuid,
        channels: Vec<usize>,
        peak_linear: f32,
    },
    NoOutput {
        track_id: Uuid,
    },
    MissingDevice {
        track_id: Uuid,
        device_id: Uuid,
        reason: String,
    },
    /// An enabled FX tree other than the track's default one, with no devices. It still diverts
    /// the signal at its tap and sums the unprocessed copy back at its return.
    EmptyFxTree {
        track_id: Uuid,
        tree_id: Uuid,
    },
    /// MIDI clips with no running instrument and no MIDI output port, so they make no sound.
    NoInstrument {
        track_id: Uuid,
    },
    MutedWithSends {
        track_id: Uuid,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandDescription {
    pub id: u32,
    pub name: String,
    pub category: String,
    pub enabled: bool,
    pub keys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryStep {
    pub summary: String,
    pub changes: Vec<HistoryChange>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryChange {
    pub box_id: Uuid,
    pub description: String,
}
