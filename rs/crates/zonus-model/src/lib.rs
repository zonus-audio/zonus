//! The Zonus project: schema, bundle I/O, import, templates, presets.
//!
//! Also the seam between the document's seconds and the engine's samples ([`time`], [`boxtime`])
//! and the plain timeline data ([`timeline`]) the schema writes and the engine builds from. In C++
//! those sat in `engine/`; here the engine depends on the model, so they live below it.

pub mod automation_curve;
pub mod automation_target;
pub mod automation_write;
pub mod base64;
pub mod boxtime;
pub mod bundle;
pub mod bus_bindings;
pub mod bus_layout;
pub mod channel_choices;
pub mod click_notes;
pub mod clip_channel_modes;
pub mod clip_loop;
pub mod comp_map;
pub mod control_surface;
pub mod cue;
pub mod device_state;
pub mod devices;
pub mod fader_law;
pub mod file_name;
pub mod freeze_files;
pub mod fx_preset;
pub mod fx_role;
pub mod fx_tree;
pub mod import;
pub mod marker_list;
pub mod media_identity;
pub mod media_import;
pub mod media_index;
pub mod meter_map;
pub mod metronome_patterns;
pub mod midi_clip;
pub mod midi_clip_io;
pub mod midi_play;
pub mod paths;
pub mod plugin;
pub mod preset_file;
pub mod project;
pub mod recovery;
pub mod schema;
pub mod scratch_media;
pub mod sendedit;
pub mod sendroute;
pub mod smf;
pub mod spectral_library;
pub mod tempo_map;
pub mod time;
pub mod timeline;
pub mod timeline_mapping;
pub mod track_io;
pub mod track_layouts;
pub mod track_template;
pub mod typed_value;
pub mod warp_schedule;
