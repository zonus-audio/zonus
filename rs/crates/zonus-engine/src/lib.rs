//! The Zonus engine (phase P2): what plays a project, offline and in real time.
//!
//! The real-time model: the audio callback takes no locks,
//! allocates nothing and touches no files. Parameter edits are atomics written in place; a
//! structural edit publishes a new snapshot that the audio thread picks up at block start, which
//! replaces C++'s try-lock that skipped a block.

pub mod ahead_runner;
mod anticipation;
pub mod atomic;
pub mod audio_clip;
mod audio_clip_render;
pub mod audio_ring;
pub mod automation;
mod block_plan;
mod block_schedule;
pub mod buffer;
pub mod channel_span;
pub mod click_sample;
pub mod clip_audio;
pub mod clip_stretch_player;
pub mod comp_group;
pub mod control_input;
pub mod cpu_load;
mod dag;
pub mod declicker;
pub mod device_adapters;
pub mod device_mini_view;
pub mod device_pool;
pub mod device_pump;
pub mod drift;
pub mod engine;
mod engine_render;
mod engine_routing;
pub mod freeze;
pub mod freeze_store;
pub mod fx_graph;
pub mod fx_inserts;
mod fx_plan;
mod fx_process;
pub mod latency_calibrator;
pub mod level_meter;
pub mod live;
pub mod live_automation;
pub mod live_bridge;
pub mod live_callback;
pub mod live_lane_solo;
pub mod live_midi;
pub mod live_panic;
pub mod live_perf;
pub mod live_preview;
pub mod live_record;
pub mod live_reopen;
pub mod live_stretch;
pub mod live_workers;
pub mod metronome;
pub mod midi_clip_plan;
pub mod midi_input;
pub mod midi_output_bus;
pub mod midi_recorder;
pub mod midi_schedule;
pub mod midi_take;
pub mod offline_build;
pub mod offline_renderer;
pub mod pan_law;
pub mod perf;
pub mod playhead_nav;
pub mod plugin_refs;
pub mod preview;
pub mod recorder;
pub mod reversed_source;
pub mod rt_guard;
pub mod runtime;
pub mod runtime_automation;
pub mod runtime_cc_captures;
pub mod runtime_clips;
pub mod runtime_devices;
pub mod shared_processor;
mod side_jobs;
pub mod stretch_cache;
pub mod stretch_renders;
pub mod stretch_worker;
pub mod take_slicing;
pub mod track;
mod track_automation;
pub mod track_fx;
mod track_midi;
pub mod track_params;
mod track_render;
mod track_task;
pub mod transport;
pub mod types;
pub mod vca;

/// The warp schedule is built by the model and played here.
pub use zonus_model::warp_schedule;
pub(crate) mod task_board;
pub mod worker_pool;
