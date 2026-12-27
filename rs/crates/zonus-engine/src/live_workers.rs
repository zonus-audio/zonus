//! The live engine's worker threads: made on the message
//! thread, handed to the callback, and the ones they replace come back to be joined here.

use std::sync::Arc;

use zonus_io_api::{RealtimeContext, RealtimeMembership};

use crate::live_callback::{Command, EngineHandle};
use crate::perf::RealtimeState;
use crate::worker_pool::{WorkerPool, WorkerSetup};

/// A worker's setup that joins `context` (the stream's, `AudioStream::realtime_context`; none where
/// the stream offers none) and holds the membership for the worker's life, telling `live`'s
/// performance figures what became of it. A refusal is also reported once, by that worker, and it
/// runs on as an ordinary thread.
pub fn realtime_setup(
    context: Option<Arc<dyn RealtimeContext>>,
    live: Arc<crate::live::LiveShared>,
) -> WorkerSetup {
    Arc::new(move |index| -> Box<dyn std::any::Any> {
        let state = |s| {
            if let Some(t) = live.perf().threads.get(index) {
                t.set_realtime(s);
            }
        };
        let Some(context) = context.as_ref() else {
            state(RealtimeState::NotOffered);
            return Box::new(());
        };
        match context.join_current_thread() {
            Ok(member) => {
                state(RealtimeState::Joined);
                Box::new(member)
            }
            Err(e) => {
                eprintln!("audio worker {index}: not real-time: {e}");
                state(RealtimeState::Refused);
                Box::new(RealtimeMembership::none())
            }
        }
    })
}

impl EngineHandle {
    /// The tracks rendered on `threads` threads, the callback's included, from its next block;
    /// each worker runs `setup` first (the device's real-time context, `zonus-io`'s
    /// `AudioStream::realtime_join`). 1 renders them on the callback's thread alone. Spawns:
    /// message thread. Err only when the command queue is full; nothing changed then.
    pub fn set_render_threads(
        &mut self,
        threads: usize,
        setup: Option<WorkerSetup>,
    ) -> Result<(), String> {
        let threads = threads.max(1);
        self.send(Command::Workers(WorkerPool::for_threads(threads, setup)))?;
        self.render_threads = threads;
        self.live.perf().set_thread_count(threads);
        Ok(())
    }

    /// [`realtime_setup`] for this engine's workers in `context`.
    pub fn realtime_setup(&self, context: Option<Arc<dyn RealtimeContext>>) -> WorkerSetup {
        realtime_setup(context, Arc::clone(&self.live))
    }

    /// How many threads render the tracks, the callback's included.
    pub fn render_threads(&self) -> usize {
        self.render_threads
    }

    /// The chains that can be rendered `lookahead_ms` ahead from now on, on `threads` threads of
    /// their own each running `setup` first; 0 renders
    /// every track in the callback. The rings are the stage's: the next `set_tracks` (a rebuild)
    /// makes them for this lookahead. Spawns: message thread. Err only when the command queue is
    /// full; nothing changed then.
    pub fn set_anticipation(
        &mut self,
        lookahead_ms: u32,
        threads: usize,
        setup: Option<WorkerSetup>,
    ) -> Result<(), String> {
        let threads = threads.max(1);
        let runner = (lookahead_ms > 0).then(|| {
            crate::ahead_runner::AheadRunner::start(
                threads,
                setup,
                Arc::clone(&self.transport),
                Arc::clone(&self.live),
            )
        });
        self.send(Command::Anticipation(runner))?;
        self.anticipation_ms = lookahead_ms;
        self.live
            .perf()
            .set_ahead_thread_count(if lookahead_ms > 0 { threads } else { 0 });
        Ok(())
    }

    /// How far ahead the chains are rendered, in ms; 0 off.
    pub fn anticipation_ms(&self) -> u32 {
        self.anticipation_ms
    }

    /// The tracks (by box id) with a window of one of their devices open: each of them live
    /// while it is, every other track as it would be.
    /// The tracks handed over last; a build makes new ones, so call it again after one.
    pub fn set_open_editors(&self, tracks: &[zonus_box::Uuid]) {
        for t in &self.tracks {
            t.params.set_editor_open(tracks.contains(&t.box_id));
        }
    }
}
