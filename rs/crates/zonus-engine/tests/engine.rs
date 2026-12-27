//! Every integration test of zonus-engine, as ONE binary: each file a module, the shared
//! fixtures at the root. Cargo links a binary per file otherwise -- each against the whole
//! dependency tree -- and macOS assesses every new binary at its first launch (about 10 s
//! each, measured by lane A), which a rebuild pays for every one of them.
//! Run one file's tests with: cargo test -p zonus-engine --test engine <file>::

/// The allocation guard, for the files that check the audio thread allocates nothing: an
/// allocator is the binary's, so it is installed here once for all of them.
#[global_allocator]
static GUARD: zonus_engine::rt_guard::RtGuardAlloc = zonus_engine::rt_guard::RtGuardAlloc;

mod devices_fixture;
mod stretch_fixture;

mod anticipation;
mod audition;
mod automation;
mod automation_cc_write;
mod bridge;
mod clip_stretch_player;
mod clip_verbs;
mod clips;
mod comps;
mod device_adapters;
mod device_pump;
mod device_state;
mod follow_tempo_render;
mod formants_render;
mod freeze_render;
mod freeze_store;
mod fx;
mod fx_live;
mod graph_runtime;
mod hw_sends;
mod loop_stream;
mod looped_stretch;
mod master_meters;
mod media_kept;
mod media_rate;
mod metronome;
mod midi;
mod midi_live;
mod mini_view;
mod missing_retry;
mod multi_out;
mod panic;
mod parallel;
mod perf;
mod realtime;
mod render;
mod reopen;
mod reversed_stretch;
mod runtime_automation;
mod runtime_devices;
mod send_live;
mod solo_tails;
mod stretch_batch;
mod stretch_cache;
mod stretch_draft;
mod track;
mod transport;
mod vca;
mod warp_end;
