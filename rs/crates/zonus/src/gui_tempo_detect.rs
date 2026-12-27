//! Analyze > Detect Tempo from Clip, Detect Bars, Detect Beat Grid and Align Bars to Playhead
//! (lane I, the rest of P6; C++ `ArrangementView::detectTempoOnSelection` and its siblings,
//! `alignBarsToPlayhead`): the one selected clip
//! analysed on a worker thread behind the progress window (C++ `runWithProgress`, no Cancel; shown
//! once the analysis is slow, as every job's), the result written as one undo step when it is done,
//! and C++'s words for it in the app's own dialog. The logic is app-core's `tempo_detect`.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use zonus_agent_protocol::{AgentError, DetectRequest, DetectResponse, Failure, ReplyBody};
use zonus_app_core::agent;
use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::tempo_detect::{self, ClipAudio, Detection, Found, Notice, Request};
use zonus_box::Uuid;
use zonus_ui_winit::{Alert, AlertLevel};

use super::{Host, ZonusApp};
use crate::agent_endpoint::Answer;
use crate::gui::agent::{refused, wire_reply};
use crate::gui::export::ThreadProgress;

/// How often the progress window is brought up to date while an analysis runs.
const POLL: Duration = Duration::from_millis(50);

enum Message {
    Progress(f64),
    Done(Found),
}

/// An analysis under way.
pub(crate) struct DetectJob {
    request: Request,
    rx: mpsc::Receiver<Message>,
    agent: Option<(DetectRequest, Answer)>,
    revision: Option<u64>,
    /// Its progress window: "Detecting tempo…", no Cancel.
    pub(crate) run: ThreadProgress,
}

impl ZonusApp {
    /// Detect Tempo, Detect Bars, Detect Beat Grid or Align Bars; false for any other command.
    /// A detection with not exactly one clip selected, or one already running, does nothing (C++
    /// disables it).
    pub(crate) fn tempo_detect_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        let kind = match id {
            commands::DETECT_TEMPO => Detection::Tempo,
            commands::DETECT_BARS => Detection::Bars,
            commands::DETECT_BEAT_GRID => Detection::BeatGrid,
            commands::ALIGN_BARS => {
                let at = self.playhead_seconds();
                tempo_detect::align_bars(&mut self.session.project, at);
                self.after_tempo_edit(host.ui());
                self.show_title(host);
                return true;
            }
            _ => return false,
        };
        let [clip] = *self.view.selected_clips() else {
            return true;
        };
        if self.settings_ui.detect.is_some() {
            return true;
        }
        if let Err(error) = self.start_tempo_detection(host, kind, clip) {
            match error {
                DetectionStartError::Unavailable => {}
                DetectionStartError::Short(notice) => self.tell(host, &notice),
                DetectionStartError::Worker(error) => {
                    self.status(host.ui(), &format!("{}: {error}", kind.title()));
                }
            }
        }
        true
    }

    pub(in crate::gui) fn detect_for_agent(
        &mut self,
        host: &mut dyn Host,
        request: DetectRequest,
        reply: Answer,
    ) {
        let (kind, clip) = match request {
            DetectRequest::DetectTempo { clip_id } => (Detection::Tempo, clip_id),
            DetectRequest::DetectBars { clip_id } => (Detection::Bars, clip_id),
            DetectRequest::DetectBeatGrid { clip_id } => (Detection::BeatGrid, clip_id),
        };
        let result = if self.settings_ui.detect.is_some() {
            Err(Failure::Busy)
        } else {
            self.check_agent_edit()
                .and_then(|()| {
                    agent::require_audio_clip(&self.session.project, clip).map_err(refused)
                })
                .and_then(|()| {
                    self.start_tempo_detection(host, kind, clip)
                        .map_err(|error| {
                            refused(AgentError::TempoDetectionUnavailable {
                                clip_id: clip,
                                reason: match error {
                                    DetectionStartError::Unavailable => {
                                        "The clip's audio is unavailable.".into()
                                    }
                                    DetectionStartError::Short(notice) => notice.text,
                                    DetectionStartError::Worker(error) => error.to_string(),
                                },
                            })
                        })
                })
        };
        match result {
            Ok(job) => job.agent = Some((request, reply)),
            Err(error) => reply.send(wire_reply(Err(error))),
        }
    }

    fn start_tempo_detection(
        &mut self,
        host: &mut dyn Host,
        kind: Detection,
        clip: Uuid,
    ) -> Result<&mut DetectJob, DetectionStartError> {
        let project = &mut self.session.project;
        let c = self
            .audio
            .handle
            .runtime_clip(project, clip)
            .ok_or(DetectionStartError::Unavailable)?;
        let audio = ClipAudio {
            source: c.source_buffer(),
            source_offset: c.source_offset(),
            start_sample: c.start_sample(),
            length_samples: c.length_samples(),
            source_rate: c.source_sample_rate(),
        };
        let request = tempo_detect::request(project, kind, clip, audio, self.audio.rate())
            .map_err(DetectionStartError::Short)?;
        let revision = Some(project.graph().sync_count());
        let (tx, rx) = mpsc::channel();
        let worker = request.clone();
        std::thread::Builder::new()
            .name("zonus tempo detection".into())
            .spawn(move || {
                let progress_tx = tx.clone();
                let found = tempo_detect::run(&worker, &mut |f| {
                    let _ = progress_tx.send(Message::Progress(f));
                });
                let _ = tx.send(Message::Done(found));
            })
            .map_err(DetectionStartError::Worker)?;
        let mut run = ThreadProgress::with_cancel(kind.running(), false);
        run.keep(host);
        Ok(self.settings_ui.detect.insert(DetectJob {
            request,
            rx,
            agent: None,
            revision,
            run,
        }))
    }

    pub(in crate::gui) fn invalidate_tempo_detection(&mut self) {
        if let Some(job) = &mut self.settings_ui.detect {
            job.revision = None;
        }
    }

    /// While an analysis runs: its progress on the status line, and the result applied when it
    /// is done. When to look again, while it runs.
    pub(crate) fn poll_tempo_detect(
        &mut self,
        host: &mut dyn Host,
        now: Instant,
    ) -> Option<Instant> {
        let job = self.settings_ui.detect.as_mut()?;
        let mut progress = None;
        let found = loop {
            match job.rx.try_recv() {
                Ok(Message::Progress(f)) => progress = Some(f),
                Ok(Message::Done(found)) => break Some(found),
                Err(mpsc::TryRecvError::Disconnected) => break None,
                Err(mpsc::TryRecvError::Empty) => {
                    if let Some(f) = progress {
                        job.run.progress.set_progress(f);
                    }
                    job.run.keep(host);
                    return Some(now + POLL);
                }
            }
        };
        let mut job = self.settings_ui.detect.take()?;
        job.run.close(host);
        self.finish_tempo_detection(host, job, found);
        None
    }

    fn finish_tempo_detection(
        &mut self,
        host: &mut dyn Host,
        job: DetectJob,
        found: Option<Found>,
    ) {
        if job
            .agent
            .as_ref()
            .is_some_and(|(_, reply)| !reply.is_waiting())
        {
            return;
        }
        let revision = self.session.project.graph().sync_count();
        let apply = self.check_agent_edit().and_then(|()| {
            if job.revision != Some(revision) {
                return Err(Failure::ProjectChanged);
            }
            found.ok_or_else(|| {
                refused(AgentError::TempoDetectionUnavailable {
                    clip_id: job.request.clip,
                    reason: "The analysis worker stopped before returning a result.".into(),
                })
            })
        });
        let result = apply.map(|found| {
            let notice = tempo_detect::apply(&mut self.session.project, &job.request, found);
            let changed = self.session.project.graph().sync_count() != revision;
            if changed {
                self.after_tempo_edit(host.ui());
                self.show_title(host);
            }
            (notice, changed)
        });
        if let Some((request, reply)) = job.agent {
            reply.send(wire_reply(result.map(|(notice, changed)| {
                ReplyBody::Detect(DetectResponse {
                    request,
                    changed,
                    notice: notice.text,
                })
            })));
        } else {
            match result {
                Ok((notice, _)) => self.tell(host, &notice),
                Err(Failure::Refused {
                    error: AgentError::TempoDetectionUnavailable { reason, .. },
                }) => {
                    self.status(host.ui(), &reason);
                }
                Err(Failure::Refused {
                    error: AgentError::EditInProgress,
                }) => {
                    self.status(
                        host.ui(),
                        "Tempo detection was not applied because recording or another edit is in progress.",
                    );
                }
                Err(_) => self.status(host.ui(), "The project changed during tempo detection."),
            }
        }
    }

    fn tell(&mut self, host: &mut dyn Host, notice: &Notice) {
        if let Some(w) = self.main_window() {
            host.alert(
                w,
                &Alert::new(AlertLevel::Info, notice.title, notice.text.clone()),
            );
        }
    }
}

enum DetectionStartError {
    Unavailable,
    Short(Notice),
    Worker(std::io::Error),
}
