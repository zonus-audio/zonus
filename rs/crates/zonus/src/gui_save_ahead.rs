//! Save and Save As behind a progress window (C++ `runWithDeferredProgress`, "Saving project..."):
//! the slow part of a save into a folder bundle -- the media copied in from where the project lived
//! (Save As, a project never saved) -- runs first on a thread of its own, the window showing only
//! when it is slow; the save itself then runs as always and finds the files in place. Nothing it
//! decides changes: the copying is additive (`zonus_model::bundle::copy_media_ahead`), and media an
//! edit names meanwhile is copied by the save, as ever. No Cancel, as C++'s had none.
//!
//! A save asked for while the copying runs -- the unsaved-changes question before a quit -- waits
//! for it first, so two copies of one file never race.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use zonus_agent_protocol::{AgentError, Failure, ProjectFileResponse, ReplyBody};
use zonus_app_core::session::ProjectKind;

use super::agent::{refused, wire_reply};
use super::export::ThreadProgress;
use super::{Host, ZonusApp};
use crate::agent_endpoint::Answer;

const POLL: Duration = Duration::from_millis(30);

enum Copying {
    Progress(f64),
    Done(Result<(), String>),
}

/// A save whose media is being copied in ahead.
pub(crate) struct SaveAhead {
    path: PathBuf,
    kind: ProjectKind,
    rx: Receiver<Copying>,
    run: ThreadProgress,
    thread: JoinHandle<()>,
    agent: Option<(Answer, u64)>,
}

impl ZonusApp {
    /// Writes the project to `path`: at once when there is nothing to copy in, else after the
    /// copying ahead (`poll_save_ahead`).
    pub(crate) fn write_ahead(&mut self, host: &mut dyn Host, path: PathBuf, kind: ProjectKind) {
        self.start_save_ahead(host, path, kind, None);
    }

    pub(super) fn write_ahead_for_agent(
        &mut self,
        host: &mut dyn Host,
        path: PathBuf,
        reply: Answer,
    ) {
        self.start_save_ahead(host, path, ProjectKind::Folder, Some(reply));
    }

    fn start_save_ahead(
        &mut self,
        host: &mut dyn Host,
        path: PathBuf,
        kind: ProjectKind,
        reply: Option<Answer>,
    ) {
        if self.saving_ahead.is_some() {
            if let Some(reply) = reply {
                reply.send(wire_reply(Err(Failure::Busy)));
            } else {
                self.status(host.ui(), "A save is under way");
            }
            return;
        }
        let agent = reply.map(|reply| (reply, self.agent_project_generation));
        let copies = match kind {
            ProjectKind::Folder => zonus_model::bundle::media_to_copy(&self.session.project, &path),
            _ => Vec::new(),
        };
        if copies.is_empty() {
            self.complete_save_ahead(host, &path, kind, agent, Ok(()));
            return;
        }
        let (tx, rx) = channel();
        let folder = path.clone();
        let thread = std::thread::Builder::new()
            .name("zonus save".into())
            .spawn(move || {
                let said = tx.clone();
                let r = zonus_model::bundle::copy_media_ahead(&copies, &folder, &mut |f| {
                    let _ = said.send(Copying::Progress(f));
                });
                let _ = tx.send(Copying::Done(r.map_err(|e| e.to_string())));
            });
        let Ok(thread) = thread else {
            // No thread: the save copies as it always did.
            self.complete_save_ahead(host, &path, kind, agent, Ok(()));
            return;
        };
        let mut run = ThreadProgress::with_cancel("Saving project\u{2026}", false);
        run.progress.set_status(self.session.name());
        self.saving_ahead = Some(SaveAhead {
            path,
            kind,
            rx,
            run,
            thread,
            agent,
        });
    }

    /// The copying ahead looked at: its window kept, and the save written once it is done.
    pub(crate) fn poll_save_ahead(&mut self, host: &mut dyn Host, now: Instant) -> Option<Instant> {
        let job = self.saving_ahead.as_mut()?;
        let mut done = None;
        loop {
            match job.rx.try_recv() {
                Ok(Copying::Progress(f)) => job.run.progress.set_progress(f),
                Ok(Copying::Done(result)) => {
                    done = Some(result);
                    break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    done = Some(Err("The save worker stopped while copying media.".into()));
                    break;
                }
            }
        }
        let Some(copy_result) = done else {
            job.run.keep(host);
            return Some(now + POLL);
        };
        let mut job = self.saving_ahead.take()?;
        let _ = job.thread.join();
        job.run.close(host);
        self.complete_save_ahead(host, &job.path, job.kind, job.agent, copy_result);
        None
    }

    fn complete_save_ahead(
        &mut self,
        host: &mut dyn Host,
        path: &Path,
        kind: ProjectKind,
        agent: Option<(Answer, u64)>,
        copy_result: Result<(), String>,
    ) {
        let Some((reply, generation)) = agent else {
            // The GUI save retries any missing copies and reports its own errors.
            self.write(host, path, kind);
            return;
        };
        if !reply.is_waiting() {
            return;
        }
        let result = if generation != self.agent_project_generation {
            Err(Failure::ProjectChanged)
        } else if self.import.is_some() || self.session_import.is_some() {
            Err(Failure::Busy)
        } else {
            self.check_agent_edit().and_then(|()| {
                copy_result
                    .and_then(|()| self.write_project(host, path, kind))
                    .map_err(|reason| refused(AgentError::SaveFailed { reason }))?;
                Ok(ReplyBody::ProjectFile(ProjectFileResponse::SaveProject {
                    folder: path.to_string_lossy().into_owned(),
                }))
            })
        };
        reply.send(wire_reply(result));
    }

    /// A save is about to run (`write`): any copying ahead finished first, its own save dropped,
    /// as this one writes the project now.
    pub(crate) fn finish_save_ahead(&mut self, host: &mut dyn Host) {
        if let Some(mut job) = self.saving_ahead.take() {
            let _ = job.thread.join();
            job.run.close(host);
            if let Some((reply, _)) = job.agent {
                reply.send(wire_reply(Err(Failure::ProjectChanged)));
            }
        }
    }

    /// The copying ahead run to its end and the save written, as the loop would.
    #[cfg(test)]
    pub(crate) fn finish_saving(&mut self, host: &mut dyn Host) {
        while self.poll_save_ahead(host, Instant::now()).is_some() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The copying's progress window up now, as a slow one's comes up; which it is.
    #[cfg(test)]
    pub(crate) fn show_save_progress(
        &mut self,
        host: &mut dyn Host,
    ) -> Option<zonus_ui::WindowKey> {
        let job = self.saving_ahead.as_mut()?;
        job.run.show_now(host);
        job.run.window()
    }
}
