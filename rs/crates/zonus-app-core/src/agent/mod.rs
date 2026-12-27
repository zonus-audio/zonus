//! Headless agent operations on an open project. Transport can serialize these types with serde.

mod agent_batch;
mod agent_device_edit;
mod agent_devices;
mod agent_edit;
mod agent_mix;
mod agent_project;
mod agent_project_edit;
mod agent_read;
mod agent_tempo;
mod agent_timeline;

pub use agent_batch::{batch_removals, edit_batch};
pub use agent_device_edit::{EditRun, edit_device};
pub use agent_devices::{DeviceContext, FileLoader, device_types};
pub use agent_edit::edit;
pub use agent_mix::tracks_without_instrument;
pub use agent_project_edit::{
    edit_project, editable_clip, editable_device, invalid, sample_position, track,
};
pub use agent_read::{CommandContext, ReadContext, read};
pub use agent_tempo::{edit_tempo, require_audio_clip};
pub use agent_timeline::{edit_timeline, render_bounds};
pub use zonus_agent_protocol::{
    AgentError, EditRequest, EditResponse, ReadRequest, ReadResponse, TrackSummary,
};
