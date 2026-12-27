use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{ChannelMapping, Dropped, SendDestination};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProjectEdit {
    /// Add a regular track. Omit the name for Zonus's next default name.
    AddTrack {
        name: Option<String>,
        parent_id: Option<Uuid>,
    },
    /// Set a track colour as an unsigned 32-bit ARGB value.
    SetTrackColour { track_id: Uuid, argb: u32 },
    /// Move a track to a zero-based project row (master is row 0); null parent means top level.
    MoveTrack {
        track_id: Uuid,
        index: usize,
        parent_id: Option<Uuid>,
    },
    /// Place sibling tracks in a new folder, preserving their project order.
    GroupTracks { track_ids: Vec<Uuid>, name: String },
    /// Set fader gain as a linear multiplier (1 is unity and 0 is silence).
    SetTrackVolume { track_id: Uuid, gain: f32 },
    /// Set track pan from -1 (left) to 1 (right).
    SetTrackPan { track_id: Uuid, pan: f32 },
    /// Set a track's mute switch.
    SetTrackMute { track_id: Uuid, muted: bool },
    /// Set a track's solo switch.
    SetTrackSolo { track_id: Uuid, soloed: bool },
    /// Add a track or hardware send. Gain is linear, pan is -1 to 1.
    AddSend {
        track_id: Uuid,
        destination: SendDestination,
        channels: Option<ChannelMapping>,
        gain: f32,
        pan: f32,
        tap: Option<SendTap>,
    },
    /// Update the send identified by destination and channel mapping.
    SetSend {
        track_id: Uuid,
        destination: SendDestination,
        channels: Option<ChannelMapping>,
        gain: Option<f32>,
        pan: Option<f32>,
        muted: Option<bool>,
        phase_inverted: Option<bool>,
        tap: Option<SendTap>,
    },
    /// Remove the send identified by destination and channel mapping.
    RemoveSend {
        track_id: Uuid,
        destination: SendDestination,
        channels: Option<ChannelMapping>,
    },
    /// Remove one device by instance ID.
    RemoveDevice { device_id: Uuid },
    /// Move a device in series after another device in the same FX tree.
    MoveDevice {
        device_id: Uuid,
        after_device_id: Uuid,
    },
    /// Set a device's bypass switch.
    SetDeviceBypass { device_id: Uuid, bypassed: bool },
    /// Create a MIDI clip. Positions use project ticks at 960 ticks per quarter note.
    AddMidiClip {
        track_id: Uuid,
        name: String,
        start_tick: i64,
        length_ticks: i64,
        notes: Vec<MidiNote>,
    },
    /// Replace a MIDI clip's source notes, preserving its window and non-note events.
    SetMidiNotes { clip_id: Uuid, notes: Vec<MidiNote> },
    /// Toggle an audio or MIDI clip's reverse switch.
    ReverseClip { clip_id: Uuid },
    /// Quantize a clip or comp's start on the arrangement grid.
    QuantizeClip { clip_id: Uuid },
    /// Remove the fades on an audio clip, MIDI clip or comp.
    RemoveClipFades { clip_id: Uuid },
    /// Set both fades in seconds using the standard fade shape.
    SetClipFades {
        clip_id: Uuid,
        fade_in_seconds: f64,
        fade_out_seconds: f64,
    },
    /// Split a clip or comp at a position in seconds and return the new right-hand ID.
    SplitClip {
        clip_id: Uuid,
        position_seconds: f64,
    },
    /// Move a clip or comp to a position in seconds on its current track.
    MoveClip {
        clip_id: Uuid,
        position_seconds: f64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MidiNote {
    /// Source tick relative to the beginning of the note list.
    pub start_tick: i64,
    pub length_ticks: i64,
    /// MIDI note number from 0 to 127.
    pub pitch: u8,
    /// Note-on velocity from 1 to 127.
    pub velocity: u8,
    /// MIDI channel from 1 to 16.
    pub channel: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum SendTap {
    PostFader,
    PreFader,
    PreFx,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum AppEdit {
    /// Insert a track template from Zonus's library by name, at the end or after a track.
    AddTrackFromTemplate {
        name: String,
        after_track_id: Option<Uuid>,
    },
    /// Save a new user preset from the committed settings of a Zonus device.
    SavePreset { device_id: Uuid, name: String },
    /// Load a named factory or user preset into a running Zonus device.
    LoadPreset {
        device_id: Uuid,
        name: String,
        user: bool,
    },
    /// Normalize an audio clip to 0 dBFS using the app's audio measurement.
    NormalizeClip { clip_id: Uuid },
    /// Run a registered command using the current app selection and context.
    RunCommand { id: u32 },
    /// Create a named macro in app settings from an ordered list of registry command IDs.
    CreateMacro { name: String, steps: Vec<u32> },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditingResult {
    /// Whether this call changed project undo history.
    pub changed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub created_ids: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<u32>,
    /// What replace_device did not carry over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped: Option<Dropped>,
}
