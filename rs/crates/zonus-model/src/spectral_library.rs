//! A project's spectral analysis (the C++ `SpectralLibrary`):
//! the store it lives in, the job that fills it (lane F's `SpectralAnalysisJob`) and the
//! results the views draw from.
//!
//! The app says where the project lives -- `set_store_dir` when it is opened or begun, `relocate`
//! when it is saved somewhere new -- and asks for media by fingerprint. Results are keyed by the
//! fingerprint, so one arriving late for a project already replaced is either unused or, the same
//! audio in the new project, exactly right. The job delivers on its own thread; [`poll`] hands what
//! arrived to the message thread (C++ posted it with `callAsync`). Nothing here deletes a file.
//!
//! [`poll`]: SpectralLibrary::poll

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use zonus_media::peaks::{BandPeaks, SpectrogramPeaks};
use zonus_media::source::AudioSourcePtr;
use zonus_media::spectral::{Done, Kind, Request, SpectralAnalysisJob, store};

/// How far ahead of band work a spectrogram goes in the queue: somebody just asked to see it.
pub const SPECTROGRAM_PRIORITY_BOOST: i32 = 10;

pub struct SpectralLibrary {
    bands: HashMap<u64, Arc<BandPeaks>>,
    spectrograms: HashMap<u64, Arc<SpectrogramPeaks>>,
    arrived: Receiver<Done>,
    // Last: dropped (stopped) after the receiver goes, so a late result just finds no one.
    job: SpectralAnalysisJob,
}

impl SpectralLibrary {
    /// `may_compute` answers whether analysis may run now (the app: "the transport is stopped").
    pub fn new(may_compute: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        let (tx, rx): (Sender<Done>, Receiver<Done>) = channel();
        let tx = Mutex::new(tx);
        let job = SpectralAnalysisJob::new(may_compute, move |done| {
            if let Ok(tx) = tx.lock() {
                let _ = tx.send(done);
            }
        });
        Self {
            bands: HashMap::new(),
            spectrograms: HashMap::new(),
            arrived: rx,
            job,
        }
    }

    /// The project is now at a place with a store of its own (opened, begun, an archive unpacked).
    pub fn set_store_dir(&self, dir: Option<&Path>) {
        self.job.set_store_dir(dir.map(Path::to_path_buf));
    }

    /// The project was saved somewhere new: every analysis file comes along, then the new store is
    /// used. The old files stay where they were.
    pub fn relocate(&self, dir: &Path) {
        if let Some(from) = self.job.store_dir() {
            store::copy_all(&from, dir);
        }
        self.job.set_store_dir(Some(dir.to_path_buf()));
    }

    pub fn store_dir(&self) -> Option<PathBuf> {
        self.job.store_dir()
    }

    /// Another project: what is queued and what was found are forgotten. Files are untouched.
    pub fn reset(&mut self) {
        self.job.reset();
        self.bands.clear();
        self.spectrograms.clear();
        while self.arrived.try_recv().is_ok() {}
    }

    /// A media's band levels: nothing when they are here already, else loaded or computed.
    pub fn request_bands(
        &self,
        fingerprint: u64,
        source: AudioSourcePtr,
        ram_rate: f64,
        priority: i32,
    ) {
        if fingerprint == 0 || self.bands.contains_key(&fingerprint) {
            return;
        }
        self.job.request(Request {
            key: fingerprint,
            source,
            ram_rate,
            priority,
            kind: Kind::Bands,
        });
    }

    /// A media's spectrogram, ahead of any band work.
    pub fn request_spectrogram(
        &self,
        fingerprint: u64,
        source: AudioSourcePtr,
        ram_rate: f64,
        priority: i32,
    ) {
        if fingerprint == 0 || self.spectrograms.contains_key(&fingerprint) {
            return;
        }
        self.job.request(Request {
            key: fingerprint,
            source,
            ram_rate,
            priority: priority + SPECTROGRAM_PRIORITY_BOOST,
            kind: Kind::Spectrogram,
        });
    }

    /// What arrived since the last call, kept: how many (the views redraw what they colour).
    /// Message thread.
    pub fn poll(&mut self) -> usize {
        let mut n = 0;
        while let Ok(done) = self.arrived.try_recv() {
            match done {
                Done::Bands(key, b) => {
                    self.bands.insert(key, b);
                }
                Done::Spectrogram(key, s) => {
                    self.spectrograms.insert(key, s);
                }
            }
            n += 1;
        }
        n
    }

    pub fn bands_for(&self, fingerprint: u64) -> Option<&Arc<BandPeaks>> {
        self.bands.get(&fingerprint)
    }

    pub fn spectrogram_for(&self, fingerprint: u64) -> Option<&Arc<SpectrogramPeaks>> {
        self.spectrograms.get(&fingerprint)
    }

    // --- the footer ---------------------------------------------------------------------------

    pub fn pending_count(&self) -> usize {
        self.job.pending_count()
    }
    pub fn current_fraction(&self) -> f64 {
        self.job.current_fraction()
    }
    pub fn is_paused(&self) -> bool {
        self.job.is_paused()
    }
}
