//! What the performance panel reads of the live engine beside the audio threads' figures:
//! the streamed sources and the frames they played as
//! silence because a window was not read in yet, and the frames the takes being recorded dropped.

use crate::buffer::AudioBuffer;
use crate::live::Stage;
use crate::live_callback::EngineHandle;

/// The streamed sources the playing tracks read, counted once each, and their misses so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamFacts {
    pub sources: usize,
    pub misses: u64,
}

/// What Zonus's own parts hold in memory, as the owners count it (Perf-3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryFacts {
    pub media: crate::runtime_clips::MediaMemory,
    pub stretch_renders: usize,
    pub stretch_bytes: u64,
    /// The playing tracks' buffers and event lists, and their FX slots'.
    pub engine_bytes: u64,
    /// Frozen tracks' captures, played in place of their clips and chains.
    pub frozen_tracks: usize,
    pub frozen_bytes: u64,
}

fn buffer_bytes(b: &AudioBuffer) -> u64 {
    (b.num_channels() * b.num_samples() * std::mem::size_of::<f32>()) as u64
}

/// The bytes `stage` allocated for its tracks: their buffers and event lists, its own per track,
/// and every FX slot's; and its frozen captures. Message thread, at the hand-over.
pub(crate) fn stage_bytes(stage: &Stage) -> (u64, usize, u64) {
    let event = std::mem::size_of::<zonus_plugin_api::Event>() as u64;
    let lists = crate::fx_graph::EVENT_CAPACITY as u64 * event;
    let mut bytes: u64 = stage
        .track_buffers
        .iter()
        .chain(&stage.pre_fader_buffers)
        .map(buffer_bytes)
        .sum::<u64>()
        + stage.track_midi.len() as u64 * lists
        + stage
            .ahead
            .as_deref()
            .map_or(0, crate::anticipation::AheadStage::bytes);
    let (mut frozen, mut frozen_bytes) = (0, 0);
    for t in &stage.tracks {
        bytes += [
            &t.comp_scratch,
            &t.pre_fx_buffer,
            &t.divert_scratch,
            &t.sidechain_buffer,
        ]
        .into_iter()
        .map(buffer_bytes)
        .sum::<u64>();
        for tree in &t.fx_trees {
            bytes += buffer_bytes(&tree.out) + buffer_bytes(&tree.graph.chain_in) + lists;
            for s in &tree.graph.slots {
                bytes += buffer_bytes(&s.input)
                    + buffer_bytes(&s.output)
                    + buffer_bytes(&s.sidechain)
                    + 3 * lists;
            }
        }
        if let Some(f) = &t.frozen_audio {
            frozen += 1;
            // Held in RAM only when it was read whole; a streamed capture's windows are counted
            // with the media it is opened beside.
            if f.ram().is_some() {
                frozen_bytes += f.len() as u64 * f.channels() as u64 * 4;
            }
        }
    }
    (bytes, frozen, frozen_bytes)
}

impl EngineHandle {
    /// What the engine's own parts hold in memory now. Message thread.
    pub fn memory_facts(&self) -> MemoryFacts {
        let (stretch_renders, stretch_bytes) = self.stretches.cache.borrow().memory();
        let (engine_bytes, frozen_tracks, frozen_bytes) = self.stage_memory;
        MemoryFacts {
            media: self.media_kept.memory(),
            stretch_renders,
            stretch_bytes,
            engine_bytes,
            frozen_tracks,
            frozen_bytes,
        }
    }

    /// The playing tracks' streamed sources and their misses since they opened. Message thread.
    pub fn stream_facts(&self) -> StreamFacts {
        let mut seen: Vec<*const zonus_media::source::StreamAudioSource> = Vec::new();
        let mut misses = 0;
        for u in &self.stream_uses {
            let p = std::sync::Arc::as_ptr(&u.source);
            if !seen.contains(&p) {
                seen.push(p);
                misses += u.source.miss_count() as u64;
            }
        }
        StreamFacts {
            sources: seen.len(),
            misses,
        }
    }

    /// The frames the takes being recorded have dropped so far.
    pub fn recording_dropped_frames(&self) -> u64 {
        self.recording.dropped_frames()
    }
}
