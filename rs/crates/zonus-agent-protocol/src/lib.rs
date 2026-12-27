//! Wire types shared by the app and clients of the Zonus agent endpoint.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

mod analysis;
mod devices;
mod editing;
mod import;
mod project_file;
mod project_read;
mod render;
mod tempo;
mod timeline;
pub use analysis::*;
pub use devices::*;
pub use editing::*;
pub use import::*;
pub use project_file::*;
pub use project_read::*;
pub use render::*;
pub use tempo::*;
pub use timeline::*;

/// Version the app and bridge must agree on when opening a connection.
pub const PROTOCOL_VERSION: u32 = 11;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReadRequest {
    /// List track IDs and names in project order.
    ListTracks,
    /// Describe the project timeline, tracks, routing, FX trees and clips.
    DescribeProject,
    /// Describe one track and its routing, FX trees and clips.
    DescribeTrack { track_id: Uuid },
    /// Describe one device and its live or saved parameters.
    DescribeDevice { device_id: Uuid },
    /// Check audio routing, inserts and the mixer's latched clipping.
    CheckMix,
    /// Search for devices, device parameters, clip names or a track colour.
    Find { query: FindQuery },
    /// List registered commands and macros with their current keys and enablement.
    ListCommands,
    /// Summarise the live undo and redo log, including history restored with the project.
    HistorySummary,
    /// List timeline regions in start order, with positions and lengths in seconds.
    ListRegions,
    /// List the built-in devices and installed plug-ins that insert_device accepts. Name built-in
    /// types to get only those, with their parameters.
    ListDeviceTypes {
        /// Type IDs to describe with their parameters. Omit for the whole list without them.
        device_type_ids: Option<Vec<String>>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum ReadResponse {
    ListTracks {
        tracks: Vec<TrackSummary>,
    },
    DescribeProject {
        project: ProjectDescription,
    },
    DescribeTrack {
        track: TrackDescription,
    },
    DescribeDevice {
        device: DeviceDescription,
    },
    CheckMix {
        mix: MixCheck,
    },
    Find {
        matches: Vec<SearchMatch>,
    },
    ListCommands {
        commands: Vec<CommandDescription>,
    },
    HistorySummary {
        undo: Vec<HistoryStep>,
        redo: Vec<HistoryStep>,
    },
    ListRegions {
        regions: Vec<TimelineMarker>,
    },
    ListDeviceTypes {
        device_types: Vec<DeviceType>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackSummary {
    pub track_id: Uuid,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum EditRequest {
    /// Rename an existing track by ID.
    RenameTrack { track_id: Uuid, name: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum EditResponse {
    RenameTrack {
        track_id: Uuid,
        name: String,
        changed: bool,
    },
}

/// Machine-readable refusal codes. An error leaves the project and its history unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum AgentError {
    UnknownTrack {
        track_id: Uuid,
    },
    UnknownDevice {
        device_id: Uuid,
    },
    ReadContextUnavailable,
    InvalidTrackName {
        track_id: Uuid,
    },
    /// The track's name cannot be changed (the master is always "Master").
    TrackNameFixed {
        track_id: Uuid,
    },
    TrackDeleteDisabled {
        track_id: Uuid,
    },
    UnknownClip {
        clip_id: Uuid,
    },
    AudioClipRequired {
        clip_id: Uuid,
    },
    InvalidTempoPosition,
    InvalidTempoRange,
    InvalidTempoBpm,
    InvalidTempoFactor,
    TempoPointNotFound,
    TempoAnchorFixed,
    InvalidMeter,
    InvalidMarkerPosition,
    InvalidRegionRange,
    RegionNotFound {
        name: String,
    },
    AmbiguousRegion {
        name: String,
    },
    InvalidRenderRange,
    RenderFailed {
        reason: String,
    },
    AnalysisFailed {
        reason: String,
    },
    ImportFailed {
        reason: String,
    },
    UnsavedChanges,
    SaveFailed {
        reason: String,
    },
    FollowTempoUnavailable {
        clip_id: Uuid,
        reason: String,
    },
    TempoDetectionUnavailable {
        clip_id: Uuid,
        reason: String,
    },
    EditInProgress,
    InvalidEdit {
        reason: String,
    },
    EditLocked {
        id: Uuid,
    },
    UnknownDeviceType {
        device_type_id: String,
    },
    UnknownParameter {
        device_id: Uuid,
        param_id: String,
    },
    ParamOutOfRange {
        device_id: Uuid,
        param_id: String,
    },
    /// An edit of a batch was refused, so none was made.
    BatchEditRefused {
        failure: Box<BatchFailure>,
    },
    UnknownCommand {
        id: u32,
    },
    CommandDisabled {
        id: u32,
    },
    CommandRequiresConfirmation {
        id: u32,
    },
}

/// One UTF-8 JSON request per connection, terminated by a newline. Authentication and the version
/// are checked for every connection, before any request reaches the project.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub protocol_version: u32,
    pub token: Option<String>,
    pub request: Request,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum Request {
    Read(ReadRequest),
    Edit(EditRequest),
    ProjectEdit(ProjectEdit),
    Device(DeviceEdit),
    Batch(BatchRequest),
    AppEdit(AppEdit),
    Tempo(TempoRequest),
    Detect(DetectRequest),
    Destructive(DestructiveRequest),
    TimelineEdit(TimelineEdit),
    Render(RenderRequest),
    Analysis(AnalysisRequest),
    Import(ImportRequest),
    ProjectFile(ProjectFileRequest),
    #[cfg_attr(feature = "schema", schemars(skip))]
    Probe(Probe),
}

/// Endpoint handshake. The listener checks the call's token and version before replying.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum Probe {
    Probe,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum DestructiveRequest {
    /// Delete a track by ID after confirmation in Zonus.
    DeleteTrack { track_id: Uuid },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Reply {
    Ok { result: ReplyBody },
    Error { error: Failure },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ReplyBody {
    Read(Box<ReadResponse>),
    Edit(EditResponse),
    Tempo(TempoResponse),
    Detect(DetectResponse),
    Destructive(DestructiveResponse),
    Probe(Probe),
    Editing(EditingResult),
    Batch(BatchResult),
    TimelineEdit(TimelineEditResult),
    Render(RenderResponse),
    Analysis(AnalysisResponse),
    Import(ImportResponse),
    ProjectFile(ProjectFileResponse),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum DestructiveResponse {
    DeleteTrack { track_id: Uuid },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Failure {
    InvalidRequest,
    Busy,
    Unauthorized,
    VersionMismatch {
        client_version: u32,
        server_version: u32,
    },
    Refused {
        error: AgentError,
    },
    ConfirmationDeclined,
    ProjectChanged,
    TimedOut,
}

// Discovery files are relative to the app's settings folder. On Windows the address file
// contains the full path of a local named pipe, as one line.
pub const ENDPOINT_DIR: &str = "agent";
pub const TOKEN_FILE: &str = "token";
pub const UNIX_SOCKET: &str = "socket";
pub const WINDOWS_ADDRESS_FILE: &str = "pipe";

/// Default discovery location shared by Zonus and standalone clients.
pub fn default_settings_dir() -> Option<std::path::PathBuf> {
    use std::{env, path::PathBuf};

    let home = |name| env::var_os(name).map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        home("HOME")?.join("Library")
    } else if cfg!(windows) {
        home("APPDATA")?
    } else {
        home("HOME")?.join(".config")
    };
    Some(base.join("Zonus"))
}

/// Locate the endpoint using the same settings override as the app.
pub fn settings_folder() -> Option<std::path::PathBuf> {
    std::env::var_os("ZONUS_SETTINGS_DIR")
        .map(std::path::PathBuf::from)
        .or_else(default_settings_dir)
}
