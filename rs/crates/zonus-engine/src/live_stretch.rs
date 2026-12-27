//! The live runtime's deferred stretches (C++ `Project::pumpStretchRendering`): the handle keeps
//! the renders across rebuilds (`stretch_cache.rs`), and the message thread pumps the worker --
//! installing what finished, then topping the queue up nearest the playhead first.

use std::cell::{RefCell, RefMut};
use std::rc::Rc;

use zonus_model::project::Project;

use crate::live_callback::EngineHandle;
use crate::stretch_cache::StretchCache;
use crate::stretch_worker::{Job, StretchWorker};

/// At most this many renders queued: a project with two hundred waiting clips should not pin two
/// hundred source buffers, and the order is re-decided every tick anyway.
const MAX_QUEUED: usize = 4;

/// What the handle holds for stretches.
pub(crate) struct LiveStretches {
    pub(crate) cache: Rc<RefCell<StretchCache>>,
    worker: Option<StretchWorker>,
}

impl Default for LiveStretches {
    fn default() -> Self {
        Self {
            cache: Rc::new(RefCell::new(StretchCache::deferring())),
            worker: None,
        }
    }
}

impl EngineHandle {
    /// The renders kept across rebuilds: for a save to write out (`stretch_renders`), a load to
    /// restore, an export to drain (`render_pending`).
    pub fn stretch_cache(&self) -> RefMut<'_, StretchCache> {
        self.stretches.cache.borrow_mut()
    }

    /// One tick of the background renders: installs what finished (returns how many; rebuild
    /// when any), then queues the waiting clips nearest `around` first. Message thread.
    pub fn pump_stretches(&mut self, project: &Project, around: i64) -> usize {
        let worker = self
            .stretches
            .worker
            .get_or_insert_with(StretchWorker::start);
        let mut cache = self.stretches.cache.borrow_mut();
        let mut installed = 0;
        // FIRST, so a clip that just landed is out of the pending set before it could be queued again.
        for f in worker.take_finished() {
            // A result nobody waits for any more (the clip went real time, or away) is dropped.
            if !cache.is_pending(f.clip) {
                continue;
            }
            cache.install(f.clip, f.job.key, f.rendered);
            installed += 1;
        }
        cache.prune(project);
        cache.count_batch(installed);
        let mut room = MAX_QUEUED.saturating_sub(worker.backlog());
        for id in cache.pending_in_playhead_order(project, around) {
            if room == 0 {
                break;
            }
            if let Some(p) = cache.pending_jobs().find(|(c, _)| *c == id).map(|(_, p)| p) {
                worker.push(Job {
                    clip: id,
                    job: p.job.clone(),
                    source: p.source.clone(),
                });
                room -= 1;
            }
        }
        installed
    }

    /// How many clips wait for their render.
    pub fn stretches_pending(&self) -> usize {
        self.stretches.cache.borrow().pending_count()
    }

    /// How far the batch of renders has come, 0 to 1 (`StretchCache::batch_progress`).
    pub fn stretch_progress(&self) -> f64 {
        self.stretches.cache.borrow().batch_progress()
    }
}
