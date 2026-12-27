//! Files dropped on the lanes, in the app (C++ `ArrangementView::filesDropped` and
//! `MainComponent::importFilesToTrack`): the outline while they are over the lanes, the questions
//! a drop asks (`import_questions`), the audio copied or converted into the project's media on a
//! thread of its own, and the result placed as one undo step once it is all there.
//!
//! A project with no folder yet imports into its scratch media (`scratch_media`), which the first
//! save takes into the bundle.
//!
//! A file the project already has is not copied again (C++ `importOrReuse`):
//! the model's `Matcher` finds it -- it is project media, a path imported before and
//! unchanged, or the same bytes -- and the clip plays that media; what the batch learnt goes into
//! the media index once it is placed.
//!
//! The read runs behind a progress window with Cancel (C++ `ImportFlow`'s `runWithProgress`,
//! "Importing audio..."), which shows only for an import still far from done after half a second
//! (`ProgressJob::should_show`), as Export Audio's and a freeze's; the status line counts the files
//! too. A cancelled import places nothing, as C++'s does: the read stops before its next file.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use zonus_agent_protocol::{
    AgentError, AudioImportFailure, Failure, ImportRequest, ImportResponse, ImportedAudio,
    ReplyBody,
};
use zonus_app_core::agent;
use zonus_app_core::file_drop::{AudioPlan, DropTarget, FileDrag, audio_plan};
use zonus_app_core::import_questions::{self as q, Question};
use zonus_app_ui::arrangement::FileDropAction;
use zonus_box::Uuid;
use zonus_model::project::{
    ImportBatchResult, ImportDestination, ImportedFile, MidiImportOptions, MidiImportQuestions,
};
use zonus_model::smf;
use zonus_ui_winit::{Alert, AlertLevel, FileDialog};

use super::agent::{refused, wire_reply};
use super::export::ThreadProgress;
use super::{Host, ZonusApp};
use crate::agent_endpoint::Answer;

/// What File > Import offers: the audio formats and MIDI files.
fn importable_extensions() -> Vec<&'static str> {
    let mut all = zonus_app_core::import_flow::AUDIO_EXTENSIONS.to_vec();
    all.extend(["mid", "midi"]);
    all
}

/// How often the loop looks at a running import.
const POLL: Duration = Duration::from_millis(50);

/// Where an import's files go once they are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placement {
    Batch {
        dest: ImportDestination,
        track: Option<Uuid>,
        at: i64,
    },
    TakeRow {
        comp: Uuid,
        lane: i32,
        at: i64,
    },
}

enum Message {
    Reading {
        index: usize,
        name: String,
    },
    /// How far the file being read is, 0 to 1.
    Fraction(f64),
    Done {
        files: Vec<ImportedFile>,
        failures: Vec<AudioImportFailure>,
        /// What the batch learnt of its files, for the media index.
        identities: Vec<zonus_model::media_index::Entry>,
    },
}

/// An import running on its thread.
pub(crate) struct ImportJob {
    rx: mpsc::Receiver<Message>,
    place: Placement,
    total: usize,
    run: ThreadProgress,
    /// The file being read, and how far.
    at: (usize, f64),
    agent: Option<AgentImport>,
}

struct AgentImport {
    reply: Answer,
    project_generation: u64,
    media: PathBuf,
    rate: f64,
}

impl ImportJob {
    pub(super) fn is_agent_import(&self) -> bool {
        self.agent.is_some()
    }
}

/// A file's length at `rate`, from its header, whatever its format (C++ `lengthInSamples`); 0 when
/// it states none or is not audio: what the drop outline is drawn as long as.
fn header_length(path: &std::path::Path, rate: f64) -> i64 {
    match zonus_media::import::probe_file(path) {
        Ok(p) if p.sample_rate > 0 => {
            let from = f64::from(p.sample_rate);
            p.frames
                .map_or(0, |n| (n as f64 * rate / from).round() as i64)
        }
        _ => 0,
    }
}

fn name_of(p: &std::path::Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// An audio file's rate and channels, for the matcher: from its header, whatever its format.
fn probe(path: &std::path::Path) -> Option<(f64, i32)> {
    let p = zonus_media::import::probe_file(path).ok()?;
    Some((f64::from(p.sample_rate), p.channels as i32))
}

/// Reads `paths` into `media` (and their peaks into `peaks`) at `rate`, reporting as it goes; a
/// file the project already has (`index`, the media folder) is placed from its media instead.
fn read_all(
    paths: Vec<PathBuf>,
    rate: f64,
    (media, peaks): (PathBuf, PathBuf),
    index: zonus_model::media_index::Index,
    tx: mpsc::Sender<Message>,
    cancel: Arc<AtomicBool>,
    require_regular_file: bool,
) {
    use zonus_model::media_identity::Matcher;
    let in_media = media.clone();
    let available = Box::new(move |name: &str| in_media.join(name).is_file());
    let mut matcher = Matcher::new(Some(media.clone()), index, Some(available), Box::new(probe));
    let read_ahead = zonus_media::source::ReadAhead::start();
    let mut target = zonus_media::import::StreamTarget::new(media.clone(), &read_ahead);
    target.peaks_dir = Some(peaks);
    let (mut files, mut failures, mut identities) = (Vec::new(), Vec::new(), Vec::new());
    for (index, path) in paths.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let name = name_of(path);
        let _ = tx.send(Message::Reading {
            index,
            name: name.clone(),
        });
        if require_regular_file && !path.is_file() {
            failures.push(AudioImportFailure {
                path: path.to_string_lossy().into_owned(),
                reason: "The path does not point to an accessible regular file.".into(),
            });
            continue;
        }
        // A percent at a time, so a long file moves the bar without flooding the channel.
        let mut sent = -1;
        let mut report = |f: f64| {
            let percent = (f * 100.0) as i32;
            if percent != sent {
                sent = percent;
                let _ = tx.send(Message::Fraction(f));
            }
        };
        // The media the project already has when it has the file, else imported (the model's
        // `import_or_reuse`, C++ `importOrReuse`).
        let m = zonus_model::media_import::import_or_reuse(
            &mut matcher,
            path,
            rate,
            Some(&media),
            Some(&target),
            &mut report,
        );
        match m.file {
            Some(file) => {
                if !m.identity.name.is_empty() {
                    identities.push(m.identity);
                }
                files.push(file);
            }
            None => failures.push(AudioImportFailure {
                path: m.source_file,
                reason: m.error,
            }),
        }
    }
    let _ = tx.send(Message::Done {
        files,
        failures,
        identities,
    });
}

impl ZonusApp {
    /// Where imported media goes: the bundle's folders, or the scratch folder of a project that
    /// has none yet (made the project's media folder now, so the clips resolve from it).
    pub(crate) fn import_folders(&mut self) -> (PathBuf, PathBuf) {
        let p = &mut self.session.project;
        if let (Some(m), Some(k)) = (p.media_dir(), p.peaks_dir()) {
            return (m.to_path_buf(), k.to_path_buf());
        }
        let dir = zonus_model::scratch_media::dir_for(p.root());
        let (m, k) = (dir.join("media"), dir.join("peaks"));
        p.set_media_folders(&m, &k);
        (m, k)
    }

    /// Reads `paths` on a thread; `place` puts them once they are all read.
    pub(crate) fn start_import(
        &mut self,
        host: &mut dyn Host,
        paths: Vec<PathBuf>,
        place: Placement,
    ) {
        if paths.is_empty() {
            return;
        }
        if let Err(failure) = self.start_audio_import(host, paths, place, None) {
            let reason = match &failure {
                Failure::Busy => "Another file operation is in progress.",
                Failure::Refused {
                    error: AgentError::ImportFailed { reason },
                } => reason,
                _ => "The import could not start.",
            };
            self.status(host.ui(), &format!("Import failed: {reason}"));
        }
    }

    pub(super) fn import_audio_for_agent(
        &mut self,
        host: &mut dyn Host,
        request: ImportRequest,
        reply: Answer,
    ) {
        let ImportRequest::ImportAudio {
            paths,
            position_seconds,
        } = request;
        let input = self.check_agent_edit().and_then(|()| {
            let paths: Vec<_> = paths.into_iter().map(PathBuf::from).collect();
            if paths.is_empty() || paths.iter().any(|path| !path.is_absolute()) {
                return Err(refused(agent::invalid(
                    "Supply at least one absolute audio file path.",
                )));
            }
            if let Some(path) = paths
                .iter()
                .find(|path| !zonus_app_core::import_flow::is_audio_file(path))
            {
                return Err(refused(agent::invalid(format!(
                    "Unsupported audio file extension: {}",
                    path.display(),
                ))));
            }
            let at = position_seconds.map_or_else(
                || Ok(self.audio.transport().position()),
                |seconds| agent::sample_position(&self.session.project, seconds).map_err(refused),
            )?;
            Ok((
                paths,
                Placement::Batch {
                    dest: ImportDestination::NewTracks,
                    track: None,
                    at,
                },
            ))
        });
        match input {
            Ok((paths, place)) => {
                // The worker returns the outcome once the clips are placed.
                let _ = self.start_audio_import(host, paths, place, Some(reply));
            }
            Err(error) => reply.send(wire_reply(Err(error))),
        }
    }

    fn start_audio_import(
        &mut self,
        host: &mut dyn Host,
        paths: Vec<PathBuf>,
        place: Placement,
        reply: Option<Answer>,
    ) -> Result<(), Failure> {
        let fail = |reply: Option<Answer>, error: Failure| {
            if let Some(reply) = reply {
                reply.send(wire_reply(Err(error.clone())));
            }
            Err(error)
        };
        if self.import.is_some()
            || self.session_import.is_some()
            || (reply.is_some() && self.saving_ahead.is_some())
        {
            return fail(reply, Failure::Busy);
        }
        let folders = self.import_folders();
        let rate = self.audio.rate();
        // Every file already the project's media by the checks that read nothing (placed again
        // from the Project Media list, a file imported before and untouched since): placed at once,
        // no thread and no progress window (C++ `quickReuse`). Only when all are, so the placement
        // keeps the files' order.
        // Agent paths are checked on the worker, including paths the project has seen before.
        if reply.is_none() {
            let matcher = self
                .session
                .project
                .media_matcher(Vec::new(), Box::new(probe));
            if let Some((files, identities)) = zonus_model::media_import::quick_reuse(
                &self.session.project,
                &matcher,
                &paths,
                rate,
            ) {
                self.finish_import(host, place, &files, &identities);
                return Ok(());
            }
        }
        // The media the project knows, for the files it already has (C++ `makeMediaMatcher`).
        let index = zonus_model::media_index::read_index(
            &(self.session.project).view_property(zonus_model::schema::key::MEDIA_INDEX),
        );
        let (tx, rx) = mpsc::channel();
        let total = paths.len();
        let run = ThreadProgress::new("Importing audio\u{2026}");
        let stop = run.flag();
        let media = folders.0.clone();
        let require_regular_file = reply.is_some();
        let spawned = std::thread::Builder::new()
            .name("zonus import".into())
            .spawn(move || read_all(paths, rate, folders, index, tx, stop, require_regular_file));
        if let Err(e) = spawned {
            return fail(
                reply,
                refused(AgentError::ImportFailed {
                    reason: e.to_string(),
                }),
            );
        }
        self.import = Some(ImportJob {
            rx,
            place,
            total,
            run,
            at: (0, 0.0),
            agent: reply.map(|reply| AgentImport {
                reply,
                project_generation: self.agent_project_generation,
                media,
                rate,
            }),
        });
        Ok(())
    }

    /// The import's progress window, while it is up.
    #[cfg(test)]
    pub(crate) fn import_window(&self) -> Option<zonus_ui::WindowKey> {
        self.import.as_ref().and_then(|j| j.run.window())
    }

    /// The progress window up now, as a slow import's comes up.
    #[cfg(test)]
    pub(crate) fn show_import_window(&mut self, host: &mut dyn Host) {
        if let Some(j) = &mut self.import {
            j.run.show_now(host);
        }
    }

    /// Cancel in the import's progress window.
    pub(crate) fn import_action(&mut self, action: &zonus_ui::Action) -> bool {
        let audio = (self.import.as_mut()).is_some_and(|j| j.run.cancel_pressed(action));
        audio || (self.session_import.as_mut()).is_some_and(|j| j.run.cancel_pressed(action))
    }

    /// Once a frame while an import runs: its progress on the status line, and the files placed
    /// when they are all read. When to look again, while it runs.
    pub(crate) fn poll_import(&mut self, host: &mut dyn Host, now: Instant) -> Option<Instant> {
        let mut job = self.import.take()?;
        let project_changed = job.agent.as_ref().is_some_and(|agent| {
            agent.project_generation != self.agent_project_generation
                || self.session.project.media_dir() != Some(agent.media.as_path())
                || self.audio.rate() != agent.rate
        });
        if project_changed
            || job
                .agent
                .as_ref()
                .is_some_and(|agent| !agent.reply.is_waiting())
        {
            job.run.flag().store(true, Ordering::Relaxed);
        }
        let mut done = None;
        let mut reading = None;
        let disconnected = loop {
            let m = match job.rx.try_recv() {
                Ok(m) => m,
                Err(mpsc::TryRecvError::Empty) => break false,
                Err(mpsc::TryRecvError::Disconnected) => break true,
            };
            match m {
                Message::Reading { index, name } => {
                    job.at = (index, 0.0);
                    reading = Some((index, name));
                }
                Message::Fraction(f) => job.at.1 = f,
                Message::Done {
                    files,
                    failures,
                    identities,
                } => {
                    done = Some((files, failures, identities));
                    break false;
                }
            }
        };
        if disconnected {
            job.run.close(host);
            let reason = "The audio import worker stopped before completing the import.";
            self.status(host.ui(), reason);
            if let Some(agent) = job.agent {
                agent
                    .reply
                    .send(wire_reply(Err(refused(AgentError::ImportFailed {
                        reason: reason.into(),
                    }))));
            }
            return None;
        }
        let (total, place) = (job.total, job.place);
        if let Some((index, name)) = reading {
            job.run
                .progress
                .set_status(format!("{name} ({}/{total})", index + 1));
            self.status(
                host.ui(),
                &format!("Importing {} of {total}: {name}", index + 1),
            );
        }
        let (index, fraction) = job.at;
        job.run
            .progress
            .set_progress((index as f64 + fraction) / total.max(1) as f64);
        let Some((files, failures, identities)) = done else {
            job.run.keep(host);
            self.import = Some(job);
            return Some(now + POLL);
        };
        job.run.close(host);
        if let Some(agent) = job.agent {
            if agent.reply.is_waiting() {
                let result = if project_changed {
                    Err(Failure::ProjectChanged)
                } else if job.run.cancelled() {
                    self.status(host.ui(), "Import cancelled");
                    Err(Failure::ConfirmationDeclined)
                } else {
                    self.check_agent_edit().map(|()| {
                        let batch = self.finish_import(host, place, &files, &identities);
                        let imported = files
                            .into_iter()
                            .zip(batch.tracks.into_iter().zip(batch.clips))
                            .map(|(file, (track_id, clip_id))| ImportedAudio {
                                path: file.source_file,
                                track_id,
                                clip_id,
                            })
                            .collect();
                        ReplyBody::Import(ImportResponse::ImportAudio { imported, failures })
                    })
                };
                agent.reply.send(wire_reply(result));
            }
        } else if job.run.cancelled() {
            self.status(host.ui(), "Import cancelled");
        } else {
            self.finish_import(host, place, &files, &identities);
            if !failures.is_empty() {
                let messages: Vec<_> = failures
                    .iter()
                    .map(|failure| {
                        format!(
                            "{}: {}",
                            name_of(std::path::Path::new(&failure.path)),
                            failure.reason
                        )
                    })
                    .collect();
                self.show_failures(host, &messages);
            }
        }
        None
    }

    /// Places the read files in one undo step, updates the media index and refreshes the app.
    fn finish_import(
        &mut self,
        host: &mut dyn Host,
        place: Placement,
        files: &[ImportedFile],
        identities: &[zonus_model::media_index::Entry],
    ) -> ImportBatchResult {
        let batch = if files.is_empty() {
            ImportBatchResult::default()
        } else {
            self.place_import(place, files)
        };
        if !batch.clips.is_empty() {
            // What the batch learnt, so the next import of these files reuses their media.
            self.session.project.merge_media_index(identities);
            if let Err(e) = self.adopt_engine() {
                eprintln!("zonus: {e}");
            }
            self.refresh_arrangement(host.ui());
            self.show_title(host);
        }
        let n = batch.clips.len();
        self.status(
            host.ui(),
            &format!("Imported {n} file{}", if n == 1 { "" } else { "s" }),
        );
        batch
    }

    /// The read files placed, one undo step. Empty when their target went while they were read.
    fn place_import(&mut self, place: Placement, files: &[ImportedFile]) -> ImportBatchResult {
        let p = &mut self.session.project;
        match place {
            Placement::Batch { dest, track, at } => {
                let target = match track {
                    // The target could have gone while the files were read.
                    Some(t) if p.track_box(t).is_none() => return ImportBatchResult::default(),
                    Some(t) => t,
                    // A positional destination off the tracks lands on a track made for it.
                    None if dest != ImportDestination::NewTracks => p.add_track("", Uuid::nil()),
                    None => Uuid::nil(),
                };
                p.import_clip_batch(dest, target, at, files)
            }
            Placement::TakeRow { comp, lane, at } => ImportBatchResult {
                clips: p.import_into_take_lane(comp, lane, at, files),
                ..ImportBatchResult::default()
            },
        }
    }

    fn show_failures(&mut self, host: &mut dyn Host, failures: &[String]) {
        let title = format!(
            "{} file{} could not be imported",
            failures.len(),
            if failures.len() == 1 { "" } else { "s" }
        );
        self.ask(host, AlertLevel::Warning, &title, &failures.join("\n"), &[]);
    }

    /// `question` in the app's own dialog; `then` gets the button pressed, `None` when dismissed.
    fn ask_question(
        &mut self,
        host: &mut dyn Host,
        question: &Question,
        then: impl FnOnce(&mut ZonusApp, &mut dyn Host, Option<usize>) + 'static,
    ) {
        let alert = (question.buttons.iter()).fold(
            Alert::new(AlertLevel::Info, &question.title, &question.text),
            |a, b| a.button(b.as_str()),
        );
        self.ask_then(host, alert, then);
    }

    pub(crate) fn ask(
        &mut self,
        host: &mut dyn Host,
        level: AlertLevel,
        title: &str,
        text: &str,
        buttons: &[&str],
    ) -> Option<usize> {
        let w = self.main_window()?;
        let alert = buttons
            .iter()
            .fold(Alert::new(level, title, text), |a, b| a.button(*b));
        host.alert(w, &alert)
    }

    /// Files over the lanes: the outline follows; dropped, they are imported.
    pub(crate) fn file_drop(&mut self, host: &mut dyn Host, action: FileDropAction) {
        let rate = self.audio.rate();
        match action {
            FileDropAction::Over { x, y, files } => {
                let a = &mut self.arrangement;
                if a.file_drag.is_none() {
                    a.file_drag = FileDrag::new(&files, &|p| header_length(p, rate));
                }
                if let Some(d) = a.file_drag.as_mut() {
                    d.at = Some((x, y));
                }
                self.show_arrangement(host.ui());
            }
            FileDropAction::Leave => {
                if self.arrangement.file_drag.take().is_some() {
                    self.show_arrangement(host.ui());
                }
            }
            FileDropAction::Drop { x, y, files } => {
                let drag = self.arrangement.file_drag.take();
                self.show_arrangement(host.ui());
                let Some(drag) =
                    drag.or_else(|| FileDrag::new(&files, &|p| header_length(p, rate)))
                else {
                    return;
                };
                self.import_dropped(host, drag, x, y);
            }
        }
    }

    fn import_dropped(&mut self, host: &mut dyn Host, drag: FileDrag, x: f32, y: f32) {
        let p = &self.session.project;
        let point = self
            .arrangement
            .file_drop_point(p, &self.view, x, y, drag.length, self.snap_playhead());
        let track = match point.target {
            DropTarget::Track(t) => Some(t),
            _ => None,
        };
        self.import_files_to(host, drag, track, point.target, point.at);
    }

    /// File > Import: the chosen files onto the selected track, else the top lane that takes clips
    /// (none: new tracks), at the playhead (C++ `importFilesToTarget`).
    pub(crate) fn import_command(&mut self, host: &mut dyn Host) {
        let Some(w) = self.main_window() else {
            return;
        };
        let dialog = FileDialog::new()
            .title("Import audio or MIDI files")
            .filter("Audio or MIDI", &importable_extensions());
        let paths = host.pick_files(w, &dialog);
        self.import_paths(host, &paths);
    }

    /// `paths` onto the selected track, else the top lane that takes clips (none: new tracks), at
    /// the playhead: File > Import's, and the Browser's double click.
    pub(crate) fn import_paths(&mut self, host: &mut dyn Host, paths: &[std::path::PathBuf]) {
        let rate = self.audio.rate();
        let Some(drag) = FileDrag::new(paths, &|p| header_length(p, rate)) else {
            return;
        };
        let p = &self.session.project;
        let order: Vec<usize> = self.arrangement.lanes().iter().map(|l| l.index).collect();
        let selected = self.view.selected_tracks().first().copied();
        let track = p
            .clip_target_index(selected, &order)
            .and_then(|i| p.tracks().get(i).copied());
        if let Some(t) = track {
            self.view.select_track(Some(t));
        }
        let target = track.map_or(DropTarget::NewTracks, DropTarget::Track);
        let at = self.audio.transport().position();
        self.import_files_to(host, drag, track, target, at);
    }

    /// `drag`'s files to `target` at `at`: the MIDI files their own way, the audio by `audio_plan`,
    /// asking where several go.
    fn import_files_to(
        &mut self,
        host: &mut dyn Host,
        drag: FileDrag,
        track: Option<Uuid>,
        target: DropTarget,
        at: i64,
    ) {
        if !drag.midi.is_empty() {
            self.import_midi(host, &drag.midi, track, at);
        }
        if drag.audio.is_empty() {
            return;
        }
        let place = match audio_plan(drag.audio.len(), target) {
            AudioPlan::Batch { dest, track } => Placement::Batch { dest, track, at },
            AudioPlan::TakeRow { comp, lane } => Placement::TakeRow { comp, lane, at },
            AudioPlan::Ask { track } => {
                return self.ask_audio_destination(host, drag.audio, track, at);
            }
        };
        self.start_import(host, drag.audio, place);
    }

    /// MIDI files: one asks what its song needs asked; several go on new tracks, every part of
    /// every file, with no file's timing taken (C++ `importMidiFiles`).
    fn import_midi(
        &mut self,
        host: &mut dyn Host,
        paths: &[PathBuf],
        track: Option<Uuid>,
        at: i64,
    ) {
        let mut failures = Vec::new();
        let read = |p: &PathBuf, failures: &mut Vec<String>| {
            let song = std::fs::read(p)
                .map_err(|e| e.to_string())
                .and_then(|b| smf::read(&b));
            match song {
                Ok(s) if !s.tracks.is_empty() => Some(s),
                Ok(_) => {
                    failures.push(format!(
                        "{}: the file holds no notes or controllers",
                        name_of(p)
                    ));
                    None
                }
                Err(e) => {
                    failures.push(format!("{}: {e}", name_of(p)));
                    None
                }
            }
        };
        let stem = |p: &PathBuf| {
            p.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let mut options = MidiImportOptions {
            target_track: track.unwrap_or(Uuid::nil()),
            at_sample: at,
            ..Default::default()
        };
        let song = if let [path] = paths {
            let Some(song) = read(path, &mut failures) else {
                return self.show_failures(host, &failures);
            };
            options.file_name = stem(path);
            let asks = self
                .session
                .project
                .midi_import_questions(&song, options.target_track);
            return self.midi_destination_then(host, song, options, asks, name_of(path));
        } else {
            let mut all = smf::Song::default();
            let mut timed = 0;
            for path in paths {
                let Some(song) = read(path, &mut failures) else {
                    continue;
                };
                timed += usize::from(song.has_timing());
                for mut t in song.tracks {
                    if t.name.is_empty() {
                        t.name = stem(path);
                    }
                    all.tracks.push(t);
                }
                let file = name_of(path);
                all.report
                    .extend(song.report.iter().map(|l| format!("{file}: {l}")));
            }
            if timed > 0 {
                all.report.push(
                    "the files' tempo, time signatures and markers were not taken: of several \
                     files, none is the one to take"
                        .into(),
                );
            }
            options.target_track = Uuid::nil(); // several files: new tracks
            all
        };
        if !song.tracks.is_empty() {
            self.finish_midi_import(host, &song, &options);
        }
        if !failures.is_empty() {
            self.show_failures(host, &failures);
        }
    }

    /// One MIDI file's destination asked when it needs asking, then its timing.
    fn midi_destination_then(
        &mut self,
        host: &mut dyn Host,
        song: smf::Song,
        mut options: MidiImportOptions,
        asks: MidiImportQuestions,
        file: String,
    ) {
        if !asks.ask_destination {
            return self.midi_timing_then(host, song, options, asks, file);
        }
        let name = self.session.project.track_name(options.target_track);
        let question = q::midi_destination(&file, song.tracks.len(), &name);
        self.ask_question(host, &question, move |app, host, pressed| {
            if let Some(dest) = q::midi_destination_of(pressed) {
                options.destination = dest;
                app.midi_timing_then(host, song, options, asks, file);
            }
        });
    }

    /// One MIDI file's timing offered when it has one the project lacks, then the import.
    fn midi_timing_then(
        &mut self,
        host: &mut dyn Host,
        song: smf::Song,
        mut options: MidiImportOptions,
        asks: MidiImportQuestions,
        file: String,
    ) {
        if !asks.offer_timing {
            return self.finish_midi_import(host, &song, &options);
        }
        let question = q::midi_timing(&file, asks.timing_by_default);
        self.ask_question(host, &question, move |app, host, pressed| {
            if let Some(take) = q::midi_timing_of(pressed, asks.timing_by_default) {
                options.take_timing = take;
                app.finish_midi_import(host, &song, &options);
            }
        });
    }

    fn finish_midi_import(
        &mut self,
        host: &mut dyn Host,
        song: &smf::Song,
        options: &MidiImportOptions,
    ) {
        let result = self.session.project.import_midi_song(song, options);
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        self.refresh_arrangement(host.ui());
        self.show_title(host);
        let report: Vec<&String> = song.report.iter().chain(&result.report).collect();
        if !report.is_empty() {
            let text = report
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n");
            self.ask(
                host,
                AlertLevel::Info,
                "MIDI imported",
                &format!("Imported, with this left out or changed:\n{text}"),
                &[],
            );
        }
    }
}
