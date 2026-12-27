//! File > Import REAPER Project... and Import Logic Pro Project... in the app (the first is C++
//! `handleImportReaperProject`, `importReaperProjectFile`): the other
//! DAW's project read into a session, the session built into a new project off to one side, its media
//! read into that project's scratch folder off the GUI thread, several files at once, then bound to
//! the clips, the takes trimmed to their windows, and the project adopted as a new, unsaved one.
//! Until then the open project is untouched. What could not be brought across is said. The read runs
//! behind a progress window with Cancel (C++ "Importing REAPER project..."); a cancelled import
//! adopts nothing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use zonus_app_core::session::Session;
use zonus_media::import::StreamTarget;
use zonus_model::import::session::{ImportedFx, ImportedSession};
use zonus_model::import::session_import::{
    Build, LoadedMedia, apply_take_windows, attach_media, to_graph_importing_fx,
};
use zonus_model::import::{logic, reaper};
use zonus_model::project::Project;
use zonus_ui_winit::{Alert, AlertLevel, FileDialog};

use super::export::ThreadProgress;
use super::{Host, ZonusApp};

const POLL: Duration = Duration::from_millis(50);

/// How much decoded audio the readers may hold at once. A file that is not copied as it is is
/// decoded whole and converted whole (`zonus_media::import`), so four long recordings read side by
/// side could hold several gigabytes; past this the next one waits. One file is always let through,
/// however long, as the single reader always read it.
const MEMORY_BUDGET: u64 = 2 << 30;

/// One file as read: its media and its length on the timeline, or None.
type ReadFile = Option<(LoadedMedia, i64)>;

enum Message {
    /// A reader began on this file.
    Reading { index: usize, name: String },
    /// One more file read, or found unreadable.
    Finished,
    /// Each requested file as read, in the order requested.
    Done(Vec<ReadFile>),
}

/// An import of another DAW's project, its media being read.
pub(crate) struct SessionImport {
    /// The DAW it is from, as the app says it.
    daw: &'static str,
    rx: mpsc::Receiver<Message>,
    project: Project,
    build: Build,
    report: Vec<String>,
    file: String,
    /// Files begun and files done, and the name of the one begun last: what the window says.
    started: usize,
    finished: usize,
    reading: String,
    pub(crate) run: ThreadProgress,
}

impl SessionImport {
    /// The new project's id, which names its scratch folder.
    #[cfg(test)]
    pub(crate) fn project_root(&self) -> zonus_box::Uuid {
        self.project.root()
    }
}

/// The decoded audio the readers hold, against [`MEMORY_BUDGET`].
#[derive(Default)]
struct Budget {
    /// Bytes held, and files being read.
    held: Mutex<(u64, usize)>,
    freed: Condvar,
}

impl Budget {
    fn take(&self, bytes: u64) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        while held.1 > 0 && held.0 + bytes > MEMORY_BUDGET {
            held = self.freed.wait(held).unwrap_or_else(|e| e.into_inner());
        }
        held.0 += bytes;
        held.1 += 1;
    }

    fn give(&self, bytes: u64) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.0 -= bytes;
        held.1 -= 1;
        self.freed.notify_all();
    }
}

/// What reading `path` at `rate` holds in memory at its peak, from its header: nothing for a WAV
/// already at the rate (copied byte for byte), else the decoded file and its conversion.
fn peak_bytes(path: &Path, rate: f64) -> u64 {
    let same_rate = |r: f64| rate <= 0.0 || (r - rate).abs() < 1.0;
    let wav = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("wav") || e.eq_ignore_ascii_case("bwf"));
    if wav
        && let Ok(info) = zonus_wav::read_info(path)
        && same_rate(info.spec.sample_rate as f64)
    {
        return 0;
    }
    let Ok(probed) = zonus_media::import::probe_file(path) else {
        return 0; // it will not read either, and fails at once
    };
    let Some(frames) = probed.frames else {
        return MEMORY_BUDGET; // length unknown: read alone
    };
    let from = probed.sample_rate as f64;
    let ratio = if from > 0.0 && rate > 0.0 {
        rate / from
    } else {
        1.0
    };
    (frames as f64 * probed.channels as f64 * 4.0 * (1.0 + ratio)) as u64
}

/// Reads one file into the project's media folder.
fn read_one(path: &Path, rate: f64, target: &StreamTarget<'_>) -> ReadFile {
    // A file that will not read is no failed import: it becomes missing media with a Locate...
    // behind it, as in a project that moved.
    let read = zonus_media::import::import_file(path, rate, Some(target), &mut |_| {}).ok()?;
    let media = read
        .file
        .media
        .as_deref()?
        .file_name()?
        .to_string_lossy()
        .into_owned();
    let length = zonus_media::source::AudioSource::len(read.source.as_ref()) as i64;
    let loaded = LoadedMedia {
        media,
        source_rate: read.source_rate,
        channels: read.file.source_channels as i32,
    };
    Some((loaded, length))
}

/// Reads each requested file into `media` (and its peaks into `peaks`) at `rate`, several at once:
/// converting a file to the engine's rate takes far longer than reading it (a four-minute stereo
/// FLAC at 44.1 kHz, some 17 s to 48 kHz), and the files are independent of each other. Each file
/// is read exactly as one reader read it, so the media is the same.
fn read_media(
    files: Vec<String>,
    rate: f64,
    (media, peaks): (PathBuf, PathBuf),
    tx: mpsc::Sender<Message>,
    cancel: Arc<AtomicBool>,
    project: zonus_box::Uuid,
) {
    let read_ahead = zonus_media::source::ReadAhead::start();
    let mut target = StreamTarget::new(media, &read_ahead);
    target.peaks_dir = Some(peaks);
    let readers = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .min(files.len())
        .max(1);
    let (next, budget) = (AtomicUsize::new(0), Budget::default());
    let mut loaded: Vec<ReadFile> = (0..files.len()).map(|_| None).collect();
    std::thread::scope(|s| {
        let readers: Vec<_> = (0..readers)
            .map(|_| {
                let tx = tx.clone();
                let (target, next, budget, cancel, files) =
                    (&target, &next, &budget, &cancel, &files);
                s.spawn(move || {
                    let mut read = Vec::new();
                    while !cancel.load(Ordering::Relaxed) {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(file) = files.get(index) else {
                            break;
                        };
                        let path = Path::new(file);
                        let bytes = peak_bytes(path, rate);
                        budget.take(bytes);
                        if cancel.load(Ordering::Relaxed) {
                            budget.give(bytes);
                            break;
                        }
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let _ = tx.send(Message::Reading { index, name });
                        read.push((index, read_one(path, rate, target)));
                        budget.give(bytes);
                        let _ = tx.send(Message::Finished);
                    }
                    read
                })
            })
            .collect();
        // A reader that panicked leaves its files missing media, not an import that never ends.
        for reader in readers {
            for (index, file) in reader.join().unwrap_or_default() {
                loaded[index] = file;
            }
        }
    });
    if cancel.load(Ordering::Relaxed) {
        // Cancel dropped the import at once (`poll_session_import`), while the files being read
        // went on into the scratch folder: they go now, the folder with them.
        zonus_model::scratch_media::discard(project);
    }
    let _ = tx.send(Message::Done(loaded));
}

impl ZonusApp {
    /// The command: the unsaved-changes question, then the `.RPP` to import.
    pub(crate) fn import_reaper_command(&mut self, host: &mut dyn Host) {
        self.confirm_save_then(host, |app, host| {
            let Some(w) = app.main_window() else {
                return;
            };
            let dialog = FileDialog::new()
                .title("Import REAPER project")
                .filter("REAPER project", &["rpp", "RPP", "rpp-bak", "RPP-bak"]);
            if let Some(file) = host.pick_files(w, &dialog).into_iter().next() {
                app.import_reaper(host, &file);
            }
        });
    }

    /// The command: the unsaved-changes question, then the Logic project to import.
    pub(crate) fn import_logic_command(&mut self, host: &mut dyn Host) {
        self.confirm_save_then(host, |app, host| {
            let Some(w) = app.main_window() else {
                return;
            };
            let dialog = FileDialog::new().title("Import Logic Pro project");
            // A `.logicx` is a folder, which macOS shows and picks as a file where it knows Logic.
            let picked = if cfg!(target_os = "macos") {
                host.pick_file_or_folder(w, &dialog.filter("Logic Pro project", &["logicx"]))
            } else {
                host.pick_folder(w, &dialog)
            };
            if let Some(package) = picked {
                app.import_logic(host, &package);
            }
        });
    }

    fn import_failed(&mut self, host: &mut dyn Host, why: &str) {
        if let Some(w) = self.main_window() {
            host.alert(w, &Alert::new(AlertLevel::Warning, "Import failed", why));
        }
    }

    pub(crate) fn import_reaper(&mut self, host: &mut dyn Host, file: &Path) {
        self.import_session(host, "REAPER", reaper::read_file(file), file);
    }

    pub(crate) fn import_logic(&mut self, host: &mut dyn Host, package: &Path) {
        self.import_session(host, "Logic Pro", logic::read_file(package), package);
    }

    /// The session read from `file` built off to one side; its media read on a thread
    /// (`poll_session_import`).
    fn import_session(
        &mut self,
        host: &mut dyn Host,
        daw: &'static str,
        session: Result<ImportedSession, String>,
        file: &Path,
    ) {
        let session = match session {
            Ok(s) => s,
            Err(e) => return self.import_failed(host, &e),
        };
        self.audio.transport().stop();
        let rate = self.audio.rate();
        // The FX chains too: a plug-in this machine has is loaded, without its settings for now
        // (REAPER's state is kept on the box for a later converter); the rest, and all of Logic's
        // own, are placeholders.
        let known = &self.fx.plugins.known;
        let resolve = |fx: &ImportedFx| {
            zonus_app_core::reaper_fx::find(fx, known).map(zonus_engine::plugin_refs::stored_ref_of)
        };
        let build = to_graph_importing_fx(&session, rate, &resolve);
        let mut project = Project::new();
        // The build counts samples at this rate, and so must the project when the takes are trimmed.
        project.prepare_for_engine(rate);
        if !project.load_graph_from_value(&build.graph) {
            return self.import_failed(host, "The project was read but could not be built.");
        }
        // Never saved: its media goes to its own scratch folder, which the first save takes in.
        let dir = zonus_model::scratch_media::dir_for(project.root());
        let folders = (dir.join("media"), dir.join("peaks"));
        project.set_media_folders(&folders.0, &folders.1);
        let files: Vec<String> = build.media.iter().map(|m| m.file.clone()).collect();
        let (tx, rx) = mpsc::channel();
        let run = ThreadProgress::new(&format!("Importing {daw} project\u{2026}"));
        let stop = run.flag();
        let id = project.root();
        let spawned = std::thread::Builder::new()
            .name("zonus daw import".into())
            .spawn(move || read_media(files, rate, folders, tx, stop, id));
        if let Err(e) = spawned {
            return self.import_failed(host, &e.to_string());
        }
        self.session_import = Some(SessionImport {
            daw,
            rx,
            project,
            report: build.report.clone(),
            build,
            file: file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            started: 0,
            finished: 0,
            reading: String::new(),
            run,
        });
    }

    /// The import's progress window up now, as a slow import's comes up; which it is.
    #[cfg(test)]
    pub(crate) fn show_session_import_window(
        &mut self,
        host: &mut dyn Host,
    ) -> Option<zonus_ui::WindowKey> {
        let job = self.session_import.as_mut()?;
        job.run.show_now(host);
        job.run.window()
    }

    /// Once a frame while the media is read: its progress said, and the project adopted when it is
    /// all there. When to look again, while it runs.
    pub(crate) fn poll_session_import(
        &mut self,
        host: &mut dyn Host,
        now: Instant,
    ) -> Option<Instant> {
        let job = self.session_import.as_mut()?;
        let (daw, total) = (job.daw, job.build.media.len());
        let (mut done, mut changed) = (None, false);
        while let Ok(m) = job.rx.try_recv() {
            match m {
                Message::Reading { index, name } => {
                    job.started = job.started.max(index + 1);
                    job.reading = name;
                    changed = true;
                }
                Message::Finished => {
                    job.finished += 1;
                    changed = true;
                }
                Message::Done(loaded) => done = Some(loaded),
            }
        }
        if job.run.cancelled() {
            // Cancel ends the import now, not once the files being read are: converting a file's
            // rate cannot stop halfway, and four conversions side by side can take half a minute.
            // The readers stop before their next file and then empty the scratch folder.
            let mut job = self.session_import.take()?;
            job.run.close(host);
            zonus_model::scratch_media::discard(job.project.root());
            self.status(host.ui(), "Import cancelled");
            return None;
        }
        let said = changed.then(|| format!("{} ({}/{total})", job.reading, job.started));
        if let Some(said) = &said {
            job.run.progress.set_status(said.clone());
            job.run
                .progress
                .set_progress(job.finished as f64 / total.max(1) as f64);
        }
        if done.is_none() {
            job.run.keep(host);
        }
        if let Some(said) = said {
            self.status(host.ui(), &format!("Importing {daw} project: {said}"));
        }
        let Some(loaded) = done else {
            return Some(now + POLL);
        };
        let SessionImport {
            mut project,
            build,
            mut report,
            file,
            mut run,
            ..
        } = self.session_import.take()?;
        run.close(host);
        let media: Vec<Option<LoadedMedia>> = loaded
            .iter()
            .map(|l| l.as_ref().map(|(m, _)| m.clone()))
            .collect();
        attach_media(
            &mut project,
            &build.media,
            &media,
            &build.first_pair_downmixes,
            Some(&mut report),
        );
        // After the media, never before: a take's trims are measured against its source.
        let length_of = |take| {
            (build.media.iter().zip(&loaded))
                .find(|(r, _)| r.clip_boxes.contains(&take))
                .and_then(|(_, l)| l.as_ref().map(|(_, n)| *n))
                .unwrap_or(0)
        };
        apply_take_windows(&mut project, &build.takes, length_of);
        self.adopt(host, Session::imported(project));
        self.session.mark_dirty();
        self.show_title(host);
        if !report.is_empty()
            && let Some(w) = self.main_window()
        {
            let text = format!(
                "Some of this project could not be brought across:\n\n  {}\n\nEverything else was imported.",
                report.join("\n  ")
            );
            host.alert(
                w,
                &Alert::new(AlertLevel::Info, format!("Imported {file}"), text),
            );
        }
        None
    }
}
