//! An agent measurement uses a separate offline engine and runs in slices on the message thread.

use std::time::{Duration, Instant};

use zonus_agent_protocol::{
    AgentError, AnalysisRequest, AnalysisResponse, Failure, LoudnessStop, ReplyBody,
};
use zonus_app_core::agent::render_bounds;
use zonus_app_core::analysis_report::AnalysisRender;
use zonus_app_core::export_audio::is_audio_track;
use zonus_app_core::loudness_match::LoudnessMatch;
use zonus_box::Uuid;
use zonus_engine::offline_build::OfflineEngine;
use zonus_engine::offline_renderer::{Options, RenderSource};

use super::agent::{refused, wire_reply};
use super::{Host, ZonusApp};
use crate::agent_endpoint::Answer;

const SLICE: Duration = Duration::from_millis(15);

pub(super) struct AnalysisJob {
    offline: OfflineEngine,
    render: AnalysisRender,
    reply: Answer,
    purpose: Purpose,
    from: i64,
    to: i64,
    generation: u64,
    revision: u64,
}

enum Purpose {
    Measure { track_id: Option<Uuid> },
    Match(LoudnessMatch),
}

fn failed(reason: String) -> Failure {
    refused(AgentError::AnalysisFailed { reason })
}

impl ZonusApp {
    pub(super) fn measure_for_agent(&mut self, request: AnalysisRequest, reply: Answer) {
        let (range, track_id, targets) = match request {
            AnalysisRequest::Measure { range, track_id } => (range, track_id, None),
            AnalysisRequest::MatchLoudness {
                target_lufs,
                max_true_peak,
                range,
            } => (range, None, Some((target_lufs, max_true_peak))),
        };
        let begin = || {
            self.check_agent_edit()?;
            if self.agent_analysis.is_some() {
                return Err(Failure::Busy);
            }
            if self.recording() {
                return Err(refused(AgentError::EditInProgress));
            }
            let project = &mut self.session.project;
            if let Some(track_id) = track_id {
                if project.track_box(track_id).is_none() {
                    return Err(refused(AgentError::UnknownTrack { track_id }));
                }
                if !is_audio_track(project, track_id) {
                    return Err(failed(
                        "Omit track_id for the master. VCA tracks have no audio output.".into(),
                    ));
                }
            }
            let bounds = range
                .map(|range| render_bounds(project, range))
                .transpose()
                .map_err(refused)?;
            let mut offline = self.audio.handle.offline_engine(project).map_err(failed)?;
            let (from, to) = bounds.unwrap_or_else(|| (0, offline.engine.content_end()));
            if to <= from {
                return Err(refused(AgentError::InvalidRenderRange));
            }
            let source = if let Some(track_id) = track_id {
                let index = offline
                    .engine
                    .tracks()
                    .iter()
                    .position(|track| track.box_id() == track_id)
                    .ok_or_else(|| refused(AgentError::UnknownTrack { track_id }))?;
                RenderSource::Track(index)
            } else {
                RenderSource::Master
            };
            let purpose = if let Some((target, peak)) = targets {
                Purpose::Match(
                    LoudnessMatch::new(project, &offline, target, peak).map_err(refused)?,
                )
            } else {
                Purpose::Measure { track_id }
            };
            let options = Options {
                from,
                to,
                ..Options::default()
            };
            let render =
                AnalysisRender::begin(&mut offline.engine, &options, source).map_err(failed)?;
            Ok((offline, render, from, to, purpose))
        };
        match begin() {
            Ok((offline, render, from, to, purpose)) => {
                self.agent_analysis = Some(AnalysisJob {
                    offline,
                    render,
                    reply,
                    purpose,
                    from,
                    to,
                    generation: self.agent_project_generation,
                    revision: self.session.project.graph().sync_count(),
                });
            }
            Err(error) => reply.send(wire_reply(Err(error))),
        }
    }

    pub(super) fn poll_agent_analysis(
        &mut self,
        host: &mut dyn Host,
        now: Instant,
    ) -> Option<Instant> {
        let mut job = self.agent_analysis.take()?;
        if !job.reply.is_waiting() {
            job.render.cancel(&mut job.offline.engine);
            return None;
        }
        if job.generation != self.agent_project_generation
            || job.revision != self.session.project.graph().sync_count()
        {
            job.render.cancel(&mut job.offline.engine);
            job.reply.send(wire_reply(Err(Failure::ProjectChanged)));
            return None;
        }
        let until = Instant::now() + SLICE;
        while !job.render.is_done() {
            if let Err(reason) = job.render.step(&mut job.offline.engine) {
                job.render.cancel(&mut job.offline.engine);
                job.reply.send(wire_reply(Err(failed(reason))));
                return None;
            }
            if !job.reply.is_waiting() {
                job.render.cancel(&mut job.offline.engine);
                return None;
            }
            if Instant::now() >= until && !job.render.is_done() {
                self.agent_analysis = Some(job);
                return Some(now);
            }
        }
        let rate = job.offline.engine.sample_rate();
        let report = match job.render.finish(&mut job.offline.engine) {
            Ok(report) => report,
            Err(reason) => {
                job.reply.send(wire_reply(Err(failed(reason))));
                return None;
            }
        };
        let start_seconds = job.from as f64 / rate;
        let end_seconds = job.to as f64 / rate;
        match job.purpose {
            Purpose::Measure { track_id } => {
                job.reply.send(wire_reply(Ok(ReplyBody::Analysis(
                    AnalysisResponse::Measure {
                        track_id,
                        start_seconds,
                        end_seconds,
                        report,
                    },
                ))));
                None
            }
            Purpose::Match(mut matching) => {
                if !job.reply.is_waiting() {
                    return None;
                }
                if self.audio.rate() != rate {
                    job.reply.send(wire_reply(Err(Failure::ProjectChanged)));
                    return None;
                }
                if let Err(error) = self.check_agent_edit() {
                    job.reply.send(wire_reply(Err(error)));
                    return None;
                }
                if let Some(stop) = matching.observe(&report) {
                    let result = self.finish_loudness_match(
                        host,
                        matching,
                        stop,
                        start_seconds,
                        end_seconds,
                    );
                    job.reply.send(wire_reply(result));
                    return None;
                }

                drop(job.offline);
                let mut next = || {
                    let mut offline = self
                        .audio
                        .handle
                        .offline_engine_from_saved_state(&mut self.session.project)
                        .map_err(failed)?;
                    if offline.engine.sample_rate() != rate {
                        return Err(Failure::ProjectChanged);
                    }
                    matching.apply_trial(&mut offline).map_err(failed)?;
                    let options = Options {
                        from: job.from,
                        to: job.to,
                        ..Options::default()
                    };
                    let render =
                        AnalysisRender::begin(&mut offline.engine, &options, RenderSource::Master)
                            .map_err(failed)?;
                    Ok((offline, render))
                };
                match next() {
                    Ok((offline, render)) => {
                        self.agent_analysis = Some(AnalysisJob {
                            offline,
                            render,
                            purpose: Purpose::Match(matching),
                            ..job
                        });
                        Some(now)
                    }
                    Err(error) => {
                        job.reply.send(wire_reply(Err(error)));
                        None
                    }
                }
            }
        }
    }

    fn finish_loudness_match(
        &mut self,
        host: &mut dyn Host,
        matching: LoudnessMatch,
        stop: LoudnessStop,
        start_seconds: f64,
        end_seconds: f64,
    ) -> Result<ReplyBody, Failure> {
        let changed = matching
            .commit(&mut self.session.project)
            .map_err(refused)?;
        if changed {
            if matching.changes_limiter() {
                self.audio.handle.apply_live_params(&self.session.project);
                self.fx_edited(host.ui());
                self.show_device_windows(host.ui());
            } else {
                self.after_track_edit(host.ui());
            }
            self.show_title(host);
        }
        Ok(ReplyBody::Analysis(AnalysisResponse::MatchLoudness {
            start_seconds,
            end_seconds,
            limiter_id: matching.limiter_id(),
            applied_round: matching.applied_round(),
            changed,
            stop,
            rounds: matching.into_rounds(),
        }))
    }
}
