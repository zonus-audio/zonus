//! The background renderer for deferred clip stretches (the C++ `StretchWorker`).
//!
//! The split is the whole design: the WORKER only renders -- it is handed a source and a job, both
//! plain data, and hands back audio. Everything that touches the project (what to render next,
//! installing the result, rebuilding the clips) stays on the message thread, which pumps it. So
//! there is no lock around the document and nothing for the audio thread to trip over. Stopping is
//! part of dropping it, so a render cannot outlive its project.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use zonus_box::Uuid;
use zonus_media::source::AudioSourcePtr;

use crate::stretch_cache::{StretchJob, render_clip_stretch};

/// One render asked for.
pub struct Job {
    pub clip: Uuid,
    pub job: StretchJob,
    pub source: AudioSourcePtr,
}

/// One render done: empty when it produced nothing.
pub struct Finished {
    pub clip: Uuid,
    pub job: StretchJob,
    pub rendered: Vec<Vec<f32>>,
}

#[derive(Default)]
struct State {
    queued: VecDeque<Job>,
    finished: Vec<Finished>,
    in_flight: Option<Uuid>,
    stop: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    /// Bumped by `clear_queue` and on drop; a render started under another number is abandoned.
    generation: AtomicU64,
}

pub struct StretchWorker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Default for StretchWorker {
    fn default() -> Self {
        Self::start()
    }
}

impl StretchWorker {
    pub fn start() -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
            generation: AtomicU64::new(0),
        });
        let s = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("Zonus stretch render".into())
            .spawn(move || run(&s))
            .ok();
        Self { shared, thread }
    }

    /// Queue a render; ignored when that clip is already queued or in flight (the pump tops the
    /// queue up every tick).
    pub fn push(&self, job: Job) {
        let mut st = self.lock();
        if st.in_flight == Some(job.clip) || st.queued.iter().any(|q| q.clip == job.clip) {
            return;
        }
        st.queued.push_back(job);
        drop(st);
        self.shared.wake.notify_one();
    }

    /// Everything finished since the last call.
    pub fn take_finished(&self) -> Vec<Finished> {
        std::mem::take(&mut self.lock().finished)
    }

    /// How many are queued or being rendered.
    pub fn backlog(&self) -> usize {
        let st = self.lock();
        st.queued.len() + usize::from(st.in_flight.is_some())
    }

    /// Drops everything queued and abandons the one in flight: an abandoned render gives no
    /// result at all, so its clip stays pending if it still is.
    pub fn clear_queue(&self) {
        self.lock().queued.clear();
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for StretchWorker {
    fn drop(&mut self) {
        self.lock().stop = true;
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        self.shared.wake.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(s: &Shared) {
    loop {
        let job = {
            let mut st = s.state.lock().unwrap_or_else(|e| e.into_inner());
            st.in_flight = None;
            loop {
                if st.stop {
                    return;
                }
                if let Some(job) = st.queued.pop_front() {
                    // The FRONT: the message thread pushes in playhead order.
                    st.in_flight = Some(job.clip);
                    break job;
                }
                st = s.wake.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        };
        let started = s.generation.load(Ordering::Acquire);
        let abort = || s.generation.load(Ordering::Acquire) != started;
        let rendered = render_clip_stretch(job.source.as_ref(), &job.job, Some(&abort));
        if abort() {
            continue; // abandoned: no result, so silence is never cached
        }
        let mut st = s.state.lock().unwrap_or_else(|e| e.into_inner());
        st.finished.push(Finished {
            clip: job.clip,
            job: job.job,
            rendered,
        });
    }
}
