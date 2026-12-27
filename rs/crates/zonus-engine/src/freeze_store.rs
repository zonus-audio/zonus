//! A frozen track's audio on disk (the audio half of the C++ `FreezeStore`; where the file lives is
//! the model's `freeze_files`): written as a 32-bit float WAV with its place on the timeline in the
//! broadcast time reference, read back -- converted when the engine runs at another rate -- and put
//! back on the tracks whose `frozen` flag it answers when a project opens.
//!
//! **A capture is media like any other once it is written.** A build opens it through the same
//! `MediaCache` as a clip's file: streamed when the build streams, kept across rebuilds while the
//! file and the rate hold, and converted at another rate by the same sinc as every clip. Until
//! 2026-11-14 it was read whole into RAM on every rebuild and converted with a 5-point Lagrange
//! interpolator, which has no anti-alias filter: a 48 kHz capture
//! played at 44.1 kHz gave a 23 kHz tone back at 21.1 kHz, 3.4 dB under the tone -- on exactly the
//! material (a whole track through its FX) that has some.

use std::collections::HashMap;
use std::path::Path;

use zonus_box::Uuid;

use zonus_model::freeze_files;
use zonus_model::project::Project;
use zonus_model::schema::key;
use zonus_model::time::TimeConv;
use zonus_wav::{Bext, SampleFormat, WavSpec};

use crate::buffer::AudioBuffer;
use crate::runtime_clips::MediaCache;
use crate::track::Track;
use crate::types::SampleCount;

/// Writes a frozen capture. `start` is where its sample 0 sits on the timeline -- a freeze begins
/// at the track's first sound, so it is not zero -- kept as the WAV's broadcast time reference, a
/// standard field meaning "position in samples", so any tool reading the file sees the truth.
///
/// 32-bit float, not out of thoroughness: a freeze is the track's signal on its way to the fader,
/// so it can sit above 0 dBFS and be brought down by the fader afterwards; 24 bits would clip
/// exactly the material that was going to be turned down.
pub fn write(
    path: &Path,
    audio: &AudioBuffer,
    sample_rate: f64,
    start: SampleCount,
) -> Result<(), String> {
    if audio.num_samples() == 0 || sample_rate <= 0.0 {
        return Err("There is nothing to freeze.".into());
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::remove_file(path);
    let spec = WavSpec {
        channels: audio.num_channels().max(1) as u16,
        sample_rate: sample_rate as u32,
        format: SampleFormat::Float32,
    };
    let bext = Bext {
        time_reference: start.max(0) as u64,
        ..Bext::default()
    };
    let channels: Vec<&[f32]> = audio.channels().iter().map(Vec::as_slice).collect();
    zonus_wav::write_file(path, spec, Some(&bext), &channels).map_err(|_| {
        let _ = std::fs::remove_file(path);
        format!("Zonus cannot write the frozen audio to {}", dir.display())
    })
}

/// What a capture's header says, as the file counts it: its length, rate and where it starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Header {
    pub frames: usize,
    pub rate: f64,
    pub start: SampleCount,
}

/// The header of the capture at `path`, nothing else read. None when it is missing or unreadable.
pub fn header(path: &Path) -> Option<Header> {
    let info = zonus_wav::read_info(path).ok()?;
    Some(Header {
        frames: info.frames as usize,
        rate: f64::from(info.spec.sample_rate),
        start: info
            .bext
            .as_ref()
            .map_or(0, |b| b.time_reference as SampleCount),
    })
}

/// Where a capture's sample 0 sits at `sample_rate`: its broadcast time reference, counted at the
/// rate the file was written at (a position in samples means nothing without that rate), through
/// `TimeConv` like every other position. None when the file is missing or unreadable.
pub fn start_at(path: &Path, sample_rate: f64) -> Option<SampleCount> {
    let h = header(path)?;
    Some(start_at_rate(h.start, h.rate, sample_rate))
}

/// A capture's `start`, counted at `file_rate`, at `sample_rate` (`start_at` without the file).
pub fn start_at_rate(start: SampleCount, file_rate: f64, sample_rate: f64) -> SampleCount {
    if sample_rate <= 0.0 || file_rate <= 0.0 || (file_rate - sample_rate).abs() < 1.0e-6 {
        return start;
    }
    TimeConv::new(sample_rate).to_samples(TimeConv::new(file_rate).to_seconds(start))
}

/// After opening (C++ `restoreFrozenTracks`): every track whose `frozen` flag has its render on
/// disk keeps it; a flag with nothing behind it is cleared (a view property). The audio itself goes
/// onto the tracks as they are built (`apply_frozen`). Returns how many were restored.
pub fn restore_frozen_tracks(project: &mut Project) -> i32 {
    let (id, dir) = (
        project.project_id(),
        project.freeze_dir().map(Path::to_path_buf),
    );
    project.restore_frozen_tracks(|t| {
        zonus_wav::read_info(freeze_files::file_for(id, t, dir.as_deref()))
            .is_ok_and(|i| i.frames > 0)
    })
}

/// A frozen track's capture onto its runtime track, when its box says it is frozen and the store
/// has its audio: opened through `media` like a clip's file, so it streams when the build streams
/// and a rebuild that changed nothing about it does not read it again.
pub(crate) fn apply_frozen(
    t: &mut Track,
    project: &Project,
    track: Uuid,
    sample_rate: f64,
    media: &mut MediaCache,
) {
    let frozen = project
        .track_box(track)
        .is_some_and(|b| b.get(key::FROZEN).to_bool());
    if !frozen {
        return;
    }
    let path = freeze_files::file_for(project.project_id(), track, project.freeze_dir());
    let Some(start) = start_at(&path, sample_rate) else {
        return;
    };
    let Some((source, streamed)) = media.open_file(path, (track, 0), sample_rate) else {
        return;
    };
    if source.is_empty() {
        return;
    }
    if let Some(s) = &streamed {
        media.note_frozen_use(s, start);
    }
    t.set_frozen_audio(Some(source), start);
}

/// A capture held in memory while its track is unfrozen.
struct Parked {
    audio: AudioBuffer,
    rate: f64,
    start: SampleCount,
}

/// The captures of tracks that were unfrozen (C++ keeps the audio cached on the track, "so an
/// accidental unfreeze is one click back rather than another render").
///
/// **The file goes with the flag, the audio stays in memory.** A project that no longer claims to
/// be frozen leaves no file in its bundle saying otherwise, so Unfreeze deletes the capture; what
/// it read first waits here, and [`Self::reconcile`], run after every Undo and Redo, puts the file
/// back for a track whose flag came back up and removes it again for one that went down. A save
/// can only come between two such steps, so the bundle always matches the flag it is saved with.
///
/// This is not in the track as in C++: a build here reads the capture from its file (streamed,
/// kept across rebuilds), so the file is what a freeze plays from.
#[derive(Default)]
pub struct ParkedFreezes {
    by_track: HashMap<Uuid, Parked>,
}

impl ParkedFreezes {
    /// Reads the capture of `track` into memory, before its file is deleted. False when there is
    /// none to read, in which case a later Undo cannot bring the sound back.
    pub fn park(&mut self, project: &Project, track: Uuid) -> bool {
        let path = freeze_files::file_for(project.project_id(), track, project.freeze_dir());
        let Ok(wav) = zonus_wav::read_file(&path) else {
            self.by_track.remove(&track);
            return false;
        };
        let start = wav
            .info
            .bext
            .as_ref()
            .map_or(0, |b| b.time_reference as SampleCount);
        self.by_track.insert(
            track,
            Parked {
                audio: AudioBuffer::from_channels(wav.channels),
                rate: f64::from(wav.info.spec.sample_rate),
                start,
            },
        );
        true
    }

    /// A new capture of `track` replaces whatever was parked.
    pub fn forget(&mut self, track: Uuid) {
        self.by_track.remove(&track);
    }

    /// Everything dropped: another project is open.
    pub fn clear(&mut self) {
        self.by_track.clear();
    }

    /// After an Undo or Redo: for each parked track, its file written back when its flag is up and
    /// removed when it is down. Returns the tracks whose file could not be written (their flag
    /// is up and nothing is behind it). A track that is gone drops its capture.
    pub fn reconcile(&mut self, project: &Project) -> Vec<Uuid> {
        self.by_track.retain(|t, _| project.track_box(*t).is_some());
        let mut failed = Vec::new();
        for (track, parked) in &self.by_track {
            let frozen = project
                .track_box(*track)
                .is_some_and(|b| b.get(key::FROZEN).to_bool());
            let path = freeze_files::file_for(project.project_id(), *track, project.freeze_dir());
            if !frozen {
                let _ = std::fs::remove_file(&path);
            } else if !path.is_file()
                && write(&path, &parked.audio, parked.rate, parked.start).is_err()
            {
                failed.push(*track);
            }
        }
        failed
    }
}
