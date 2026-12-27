//! Every integration test of zonus-model, as ONE binary: each file a module, the shared
//! fixtures at the root. Cargo links a binary per file otherwise -- each against the whole
//! dependency tree -- and macOS assesses every new binary at its first launch (about 10 s
//! each, measured by lane A), which a rebuild pays for every one of them.
//! Run one file's tests with: cargo test -p zonus-model --test model <file>::

mod automation;
mod automation_write;
mod bundle;
mod bundle_corpus;
mod click;
mod clipboard;
mod clips;
mod comps;
mod control_surface;
mod device_state_history;
mod follow_tempo_markers;
mod follow_tempo_takes;
mod freeze;
mod fx;
mod fx_native;
mod fx_roles;
mod instruments;
mod layouts;
mod logic_fixture;
mod logic_import;
mod logic_real_project;
mod markers;
mod media;
mod media_import;
mod meter_map;
mod midi_clips;
mod midi_files;
mod param_capture;
mod presets;
mod reaper_import;
mod recorded_takes;
mod recovery;
mod rpp;
mod schema;
mod sends;
mod session_import;
mod spectral_library;
mod take_import;
mod take_moves;
mod tempo_map;
mod time_conv;
mod track_templates;
mod tracks;
mod view_state;
mod warp_schedule;
