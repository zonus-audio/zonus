//! The spectral analysis behind coloured and spectrogram waveforms, in the app (the C++
//! `MainComponent`'s `SpectralLibrary` wiring): the library
//! the arrangement reads from, kept in the project's `peaks/` folder; what its paints found missing
//! queued with the source the engine plays; and what arrived drawn.
//!
//! The analysis runs only while the transport is stopped, on the library's own thread. A media the
//! engine has not opened (its track frozen, say) is opened here for the analysis alone, streamed
//! or else decoded, as the engine would open it: C++ always had the clip's own buffer to analyse.

use std::sync::Arc;
use std::time::{Duration, Instant};

use zonus_app_core::spectral_view::Analysis;
use zonus_model::spectral_library::SpectralLibrary;
use zonus_ui::Ui;

use super::ZonusApp;

/// How often what the analysis delivered is looked for while it has work.
const SPECTRAL_POLL: Duration = Duration::from_millis(60);

impl ZonusApp {
    /// A library for the arrangement, its store the project's `peaks/` folder; it computes while
    /// the transport is stopped.
    pub(crate) fn start_spectral(&mut self) {
        let transport = Arc::clone(self.audio.transport());
        let library = SpectralLibrary::new(move || !transport.is_playing());
        library.set_store_dir(self.session.project.peaks_dir());
        self.arrangement.spectral.set_library(Some(library));
    }

    /// Another project is open: what was queued or found is forgotten, and its own store used.
    pub(crate) fn spectral_project_changed(&mut self) {
        let dir = self
            .session
            .project
            .peaks_dir()
            .map(std::path::Path::to_path_buf);
        if let Some(l) = self.arrangement.spectral.library_mut() {
            l.reset();
            l.set_store_dir(dir.as_deref());
        }
    }

    /// The project was saved, maybe somewhere new: the analysis files come along.
    pub(crate) fn spectral_saved(&mut self) {
        let Some(dir) = self
            .session
            .project
            .peaks_dir()
            .map(std::path::Path::to_path_buf)
        else {
            return;
        };
        if let Some(l) = self.arrangement.spectral.library()
            && l.store_dir().as_deref() != Some(dir.as_path())
        {
            l.relocate(&dir);
        }
    }

    /// What the arrangement's paints found missing, queued with the source the engine opened for
    /// each media file.
    pub(crate) fn queue_spectral(&mut self) {
        let wanted = self.arrangement.spectral.take_wanted();
        if wanted.is_empty() {
            return;
        }
        let rate = self.audio.rate();
        let Some(library) = self.arrangement.spectral.library() else {
            return;
        };
        for w in wanted {
            // At the engine's rate, as the clips play it.
            let Some(source) = self
                .audio
                .handle
                .kept_source(&self.session.project, &w.media)
                .or_else(|| analysis_source(&self.session.project, &w.media, rate))
            else {
                continue;
            };
            match w.analysis {
                Analysis::Bands => library.request_bands(w.fingerprint, source, rate, w.priority),
                Analysis::Spectrogram => {
                    library.request_spectrogram(w.fingerprint, source, rate, w.priority)
                }
            }
        }
    }

    /// Once a frame: what the analysis delivered, drawn. When to look again: soon while it has work.
    pub(crate) fn poll_spectral(&mut self, ui: &mut Ui, now: Instant) -> Option<Instant> {
        if self.arrangement.spectral.poll() > 0 {
            self.show_arrangement(ui);
        }
        self.arrangement
            .spectral
            .awaiting()
            .then_some(now + SPECTRAL_POLL)
    }
}

/// The media `name` opened for an analysis the engine has no source for: streamed from the media
/// folder at `rate`, else decoded whole (a format the stream does not read); None when it is gone.
pub(super) fn analysis_source(
    project: &zonus_model::project::Project,
    name: &str,
    rate: f64,
) -> Option<zonus_media::source::AudioSourcePtr> {
    /// The stream's window: the analysis reads offline, straight off the file, so any will do.
    const WINDOW: usize = 1 << 16;
    let path = project.media_dir()?.join(name);
    if let Ok(s) = zonus_media::source::StreamAudioSource::open(&path, WINDOW, rate) {
        return Some(s);
    }
    zonus_media::import::import_file(&path, rate, None, &mut |_| {})
        .ok()
        .map(|i| i.source)
}
