//! The Browser's audition, wired (C++ `MainComponent`'s `onAudition`, `PreviewPlayer`): the
//! selected file of the Files or the Project Media tab -- a source the project imported heard as
//! its media, so one whose original is gone still plays and draws -- read on a thread at the
//! engine's rate, its
//! mono peaks computed there, then played monitor-only through the engine's preview; the bar's
//! playhead follows while it plays, and a press on the waveform seeks.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use zonus_app_core::audition::{mono_peaks, seek_to, summary_peaks};
use zonus_app_ui::audition_bar::{AuditionAction, AuditionBar};
use zonus_app_ui::browser_view::MEDIA_TAB;
use zonus_media::source::AudioSourcePtr;
use zonus_ui::Ui;

use super::super::ZonusApp;

/// How often the playhead follows while the audition plays (the readouts' rate).
const FOLLOW: Duration = Duration::from_millis(33);
const BUCKETS: usize = 512;

type Loaded = Result<(AudioSourcePtr, Vec<f32>), String>;

#[derive(Default)]
pub struct AuditionState {
    loading: Option<Receiver<Loaded>>,
    playing: bool,
    /// The file the engine's preview holds: ▶ on it again resumes rather than reads it again.
    loaded: Option<PathBuf>,
    /// A seek asked while it loaded (0..1), done once it plays.
    pending_seek: Option<f64>,
    /// The preview already plays the file (a source the project held), its peaks still coming.
    started: bool,
    /// The file whose waveform the bar shows now; its playhead is drawn only while that file plays.
    shown: Option<PathBuf>,
    /// A chosen Project Media row's waveform, worked out on a thread when it has no summary.
    picture: Option<(PathBuf, Receiver<Vec<f32>>)>,
}

impl AuditionState {
    #[cfg(test)]
    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }
}

impl ZonusApp {
    fn audition_bar(&self) -> Option<&AuditionBar> {
        self.views[..]
            .get(self.main_view().unwrap_or(usize::MAX))
            .and_then(|(_, v)| v.browser.as_ref())
            .map(|b| &b.audition)
    }

    /// The selected file of the tab in view.
    fn audition_path(&self, ui: &mut Ui) -> Option<PathBuf> {
        let tab = self.views[..]
            .get(self.main_view()?)
            .and_then(|(_, v)| v.browser.as_ref())
            .map(|b| b.tab(ui))?;
        if tab == MEDIA_TAB {
            self.fx.browser.media_audition_path()
        } else {
            self.fx.browser.files_audition_path()
        }
    }

    pub(crate) fn audition_event(&mut self, ui: &mut Ui, a: AuditionAction) {
        let preview = std::sync::Arc::clone(self.audio.handle.preview_state());
        match a {
            AuditionAction::Play => {
                let Some(path) = self.audition_path(ui) else {
                    self.status(ui, "Select a file to hear it");
                    return;
                };
                // Notes have no sound of their own to hear: a MIDI file stops the audition.
                if zonus_model::smf::is_midi_file(&path) {
                    preview.stop();
                    self.fx.audition.playing = false;
                    self.fx.audition.loaded = None;
                    return;
                }
                // The same file: on from where it stopped, or from the start once it reached
                // the end (C++ `onAudition`).
                if self.fx.audition.loaded.as_ref() == Some(&path) && preview.length() > 0 {
                    if preview.position() >= preview.length() {
                        preview.seek(0);
                    }
                    preview.resume();
                    self.fx.audition.playing = true;
                    return;
                }
                // A new file stops the old one at once.
                preview.stop();
                self.fx.audition.loaded = None;
                self.fx.audition.pending_seek = None;
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                // A waveform already shown for it (the row was chosen) stays while it loads.
                if self.fx.audition.shown.as_ref() != Some(&path)
                    && let Some(bar) = self.audition_bar()
                {
                    bar.loading(ui, &name);
                }
                self.fx.audition.shown = Some(path.clone());
                let rate = self.audio.rate();
                let path_for_state = path.clone();
                // A source the project imported is its media (C++ `bufferForSource`): heard from
                // the source the engine already plays, else read from the project's media file --
                // all there is once the original is gone. Any other file is read where it is; the
                // waveform is worked out on the thread.
                let p = &self.session.project;
                let media = p.media_for_source(&path.to_string_lossy());
                let kept = (media.as_deref())
                    .and_then(|m| self.audio.handle.kept_source(p, m))
                    .or_else(|| self.audio.handle.kept_source(p, &path.to_string_lossy()));
                let path = match (&media, p.media_dir()) {
                    (Some(m), Some(dir)) if !path.is_file() && dir.join(m).is_file() => dir.join(m),
                    _ => path,
                };
                self.fx.audition.started = false;
                // A disk file streams at once (lane A2's `preview_file`); its peaks are only the
                // picture, read on the thread, and never gate the playback (C++ `startPreviewFile`).
                let begun = match &kept {
                    Some(src) => self.audio.handle.preview(Some(src.clone())).is_ok(),
                    None => self.audio.handle.preview_file(&path).is_ok(),
                };
                if begun {
                    self.fx.audition.started = true;
                    self.fx.audition.playing = true;
                }
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let source = match kept {
                        Some(s) => Ok(s),
                        None => zonus_media::import::import_file(&path, rate, None, &mut |_| {})
                            .map(|imported| imported.source)
                            .map_err(|e| format!("{name}: {e}")),
                    };
                    let r = source.map(|s| {
                        let peaks = mono_peaks(s.len(), s.channels(), BUCKETS, &|c, at, n| {
                            s.magnitude(c, at, n)
                        });
                        (s, peaks)
                    });
                    let _ = tx.send(r);
                });
                self.fx.audition.loading = Some(rx);
                self.fx.audition.loaded = Some(path_for_state);
            }
            // Stop goes back to the start: the playhead there, and ▶ plays from it (the person's
            // ask; C++ left both where they stopped).
            AuditionAction::Stop => {
                preview.stop();
                preview.seek(0);
                self.fx.audition.playing = false;
                if let Some(bar) = self.audition_bar() {
                    bar.set_progress(ui, Some(0.0));
                }
            }
            AuditionAction::Seek(f) => {
                // A press on a chosen row's waveform that is not the one playing: that row plays,
                // from where it was pressed, once it is read.
                if self.fx.audition.shown.is_some()
                    && self.fx.audition.shown != self.fx.audition.loaded
                {
                    self.audition_event(ui, AuditionAction::Play);
                    self.fx.audition.pending_seek = Some(f);
                    return;
                }
                if self.fx.audition.loading.is_some() && !self.fx.audition.started {
                    self.fx.audition.pending_seek = Some(f);
                    return;
                }
                preview.seek(seek_to(preview.length(), f));
                preview.resume();
                self.fx.audition.playing = true;
            }
        }
    }

    /// A file chosen in the Files or the Project Media tab: its waveform in the bar at once -- a
    /// source the project has from its media's stored summary (`.wfc`), nothing read; any other
    /// file summarised on a thread, block by block, the sweep meanwhile. Playing it then keeps the
    /// picture. Not in C++, which drew the waveform only once the file played (the person's ask,
    /// 2026-10-27). A MIDI file or a folder shows nothing new.
    pub(crate) fn show_chosen_file(&mut self, ui: &mut Ui, source: Option<PathBuf>) {
        let Some(source) = source else {
            return;
        };
        if self.fx.audition.shown.as_ref() == Some(&source)
            || !source.is_file()
                && self
                    .session
                    .project
                    .media_for_source(&source.to_string_lossy())
                    .is_none()
            || zonus_model::smf::is_midi_file(&source)
        {
            return;
        }
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let p = &self.session.project;
        let media = p.media_for_source(&source.to_string_lossy());
        let file = match (&media, p.media_dir()) {
            (Some(m), Some(dir)) if dir.join(m).is_file() => dir.join(m),
            _ => source.clone(),
        };
        self.fx.audition.shown = Some(source.clone());
        self.fx.audition.picture = None;
        let frames = zonus_media::import::probe_file(&file)
            .ok()
            .and_then(|f| f.frames)
            .unwrap_or(0) as usize;
        let summary = (media.as_ref().zip(p.peaks_dir()))
            .map(|(m, dir)| dir.join(m).with_extension("wfc"))
            .and_then(|wfc| std::fs::read(wfc).ok())
            .and_then(|b| zonus_media::peaks::WaveformPeaks::from_bytes(&b));
        if let Some(peaks) = summary {
            let drawn = summary_peaks(&peaks, frames, BUCKETS);
            if let Some(bar) = self.audition_bar() {
                bar.show_file(ui, &name, drawn);
            }
            return;
        }
        // No summary: the sweep while the file is summarised on a thread, block by block (no
        // whole file in memory).
        if let Some(bar) = self.audition_bar() {
            bar.loading(ui, &name);
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let peaks = zonus_media::peaks::build_peaks_for_file(&file, &mut |_| {})
                .map(|p| summary_peaks(&p, frames, BUCKETS))
                .unwrap_or_default();
            let _ = tx.send(peaks);
        });
        self.fx.audition.picture = Some((source, rx));
    }

    /// Whether the file being auditioned is still read on its thread.
    #[cfg(test)]
    pub(crate) fn is_audition_loading(&self) -> bool {
        self.fx.audition.loading.is_some()
    }

    /// A file read, handed to the engine; the playhead followed while it plays.
    pub(crate) fn poll_audition(&mut self, ui: &mut Ui, now: Instant) -> Option<Instant> {
        if let Some((path, rx)) = &self.fx.audition.picture {
            match rx.try_recv() {
                Ok(peaks) => {
                    // Only for the row still shown: a newer choice has its own.
                    if self.fx.audition.shown.as_ref() == Some(path)
                        && self.fx.audition.loading.is_none()
                        && let Some(bar) = self.audition_bar()
                    {
                        bar.set_waveform(ui, peaks);
                    }
                    self.fx.audition.picture = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    if self.fx.audition.loading.is_none() && !self.fx.audition.playing {
                        return Some(now + FOLLOW);
                    }
                }
                Err(_) => self.fx.audition.picture = None,
            }
        }
        if let Some(rx) = &self.fx.audition.loading {
            match rx.try_recv() {
                Ok(Ok((source, peaks))) => {
                    self.fx.audition.loading = None;
                    if let Some(bar) = self.audition_bar() {
                        bar.set_waveform(ui, peaks);
                    }
                    let length = source.len() as i64;
                    let started = std::mem::take(&mut self.fx.audition.started);
                    let begun = if started {
                        Ok(())
                    } else {
                        self.audio.handle.preview(Some(source))
                    };
                    match begun {
                        Ok(()) => {
                            self.fx.audition.playing = true;
                            if let Some(f) = self.fx.audition.pending_seek.take() {
                                let preview = self.audio.handle.preview_state();
                                preview.seek(seek_to(length, f));
                            }
                        }
                        Err(e) => {
                            self.fx.audition.loaded = None;
                            self.status(ui, &e);
                        }
                    }
                }
                Ok(Err(e)) => {
                    self.fx.audition.loading = None;
                    self.fx.audition.loaded = None;
                    if let Some(bar) = self.audition_bar() {
                        bar.set_waveform(ui, Vec::new());
                    }
                    self.status(ui, &e);
                }
                Err(_) => return Some(now + FOLLOW),
            }
        }
        if !self.fx.audition.playing {
            return None;
        }
        let p = std::sync::Arc::clone(self.audio.handle.preview_state());
        let progress = (p.length() > 0).then(|| p.position() as f64 / p.length() as f64);
        let playing = p.is_playing();
        // The playhead belongs to the file playing: another row's waveform keeps it at its start.
        let on_shown = self.fx.audition.shown == self.fx.audition.loaded;
        if let Some(bar) = self.audition_bar() {
            let at = if on_shown {
                progress.filter(|_| playing)
            } else {
                Some(0.0)
            };
            bar.set_progress(ui, at);
        }
        if !playing {
            self.fx.audition.playing = false;
            return None;
        }
        Some(now + FOLLOW)
    }
}
