//! What the arrangement colours its waveforms from (the C++ `ArrangementView` side of
//! the spectral waveforms): the project's [`SpectralLibrary`], what a paint found
//! missing in it, and the palettes made so far.
//!
//! A paint never computes and never opens audio: a clip whose analysis is not here yet is drawn
//! plain and noted as [`Wanted`]; the app takes those ([`SpectralView::take_wanted`]), finds the
//! source the engine plays for each media file and queues it in the library, and redraws when
//! [`SpectralView::poll`] says something arrived.

use std::collections::HashMap;
use std::rc::Rc;

use zonus_model::project::{ColourHues, HueBrightness, SpectrogramRange};
use zonus_model::spectral_library::SpectralLibrary;

use crate::spectral_colours::Palette;

/// Which analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Analysis {
    Bands,
    Spectrogram,
}

/// An analysis a paint (priority 1, on screen) or a change of mode (0) found missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub media: String,
    pub fingerprint: u64,
    pub analysis: Analysis,
    pub priority: i32,
}

/// The frequencies a spectrogram range shows (C++ `Project::spectrogramRangeHz`).
pub fn spectrogram_range_hz(r: SpectrogramRange) -> (f64, f64) {
    match r {
        SpectrogramRange::Full => (30.0, 16_000.0),
        SpectrogramRange::Low => (30.0, 2_000.0),
        SpectrogramRange::Speech => (80.0, 8_000.0),
    }
}

#[derive(Default)]
pub struct SpectralView {
    library: Option<SpectralLibrary>,
    wanted: Vec<Wanted>,
    palettes: HashMap<u64, Rc<Palette>>,
    /// The library had work at the last look.
    busy: bool,
}

impl std::fmt::Debug for SpectralView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpectralView")
            .field("library", &self.library.is_some())
            .field("wanted", &self.wanted.len())
            .finish()
    }
}

impl SpectralView {
    /// The library the views read from; none draws every clip plain.
    pub fn set_library(&mut self, library: Option<SpectralLibrary>) {
        self.library = library;
        self.wanted.clear();
    }

    pub fn library(&self) -> Option<&SpectralLibrary> {
        self.library.as_ref()
    }

    pub fn library_mut(&mut self) -> Option<&mut SpectralLibrary> {
        self.library.as_mut()
    }

    /// What arrived since the last call, kept: how many (redraw when any).
    pub fn poll(&mut self) -> usize {
        self.library.as_mut().map_or(0, SpectralLibrary::poll)
    }

    /// `media` (fingerprint `fp`) lacks `analysis`: noted once per paint, the higher priority kept.
    pub(crate) fn want(&mut self, media: &str, fp: u64, analysis: Analysis, priority: i32) {
        if self.library.is_none() || fp == 0 {
            return;
        }
        match self
            .wanted
            .iter_mut()
            .find(|w| w.fingerprint == fp && w.analysis == analysis)
        {
            Some(w) => w.priority = w.priority.max(priority),
            None => self.wanted.push(Wanted {
                media: media.to_string(),
                fingerprint: fp,
                analysis,
                priority,
            }),
        }
    }

    /// Whether to look for results again soon: while the library has work, and once after, since
    /// its last result is sent just after its count of work reaches zero.
    pub fn awaiting(&mut self) -> bool {
        let busy = self.library.as_ref().is_some_and(|l| l.pending_count() > 0);
        let again = busy || self.busy;
        self.busy = busy;
        again
    }

    /// What the paints since the last call found missing.
    pub fn take_wanted(&mut self) -> Vec<Wanted> {
        std::mem::take(&mut self.wanted)
    }

    /// The palette of `h`, made once. Hues are kept to a tenth of a degree, so a tenth is the key;
    /// a paint holds its own reference, so emptying the map never pulls one from under it.
    pub(crate) fn palette(&mut self, h: &ColourHues) -> Rc<Palette> {
        let key = ((h.low_hue * 10.0).round() as u64) << 20
            | ((h.high_hue * 10.0).round() as u64) << 2
            | u64::from(h.brightness == HueBrightness::Rising);
        if self.palettes.len() >= 64 && !self.palettes.contains_key(&key) {
            self.palettes.clear();
        }
        Rc::clone(
            self.palettes
                .entry(key)
                .or_insert_with(|| Rc::new(Palette::of(h))),
        )
    }
}

impl crate::arrangement::Arrangement {
    /// The display mode changed (C++ `requestSpectralAnalysis`): every media whose summary is at
    /// hand, at the back of the queue, in the analysis the project's mode needs. Clips on screen
    /// are asked for at the front when they are drawn, those with a mode of their own among them;
    /// nothing is read here for a media without a summary.
    pub fn request_spectral_all(&mut self, project: &zonus_model::project::Project) {
        use zonus_model::project::WaveformDisplay;
        let analysis = match project.view_waveform_display() {
            WaveformDisplay::Plain => return,
            WaveformDisplay::Coloured => Analysis::Bands,
            WaveformDisplay::Spectrogram => Analysis::Spectrogram,
        };
        for (media, fp) in self.peaks.known_fingerprints() {
            self.spectral.want(&media, fp, analysis, 0);
        }
    }
}
