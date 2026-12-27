//! A clip's offline stretch, decided and kept (the C++ `Project::ensureClipStretch`, its
//! `stretchCache` and `pendingStretches`, and `renderClipStretch`).
//!
//! A runtime that is built anew on every edit cannot afford a vocoder pass per clip per edit, so a
//! render is kept by clip box under its **key** -- ratio, transpose, formants, draft, the warp's
//! shape and the rate -- and served while the key holds, through every unrelated edit. A live
//! runtime **defers** a render it would otherwise block on: the clip streams through the real-time
//! stretcher meanwhile (pending), and the render arrives from the worker (`stretch_worker.rs`) clip
//! by clip, nearest the playhead first. An offline render (export, bounce, the oracle) renders at
//! once, at final quality.

use std::collections::{BTreeMap, HashMap};

use zonus_box::{BoxData, Uuid};
use zonus_media::source::{AudioSource, AudioSourcePtr, make_ram_source};
use zonus_media::stretch::{Engine as StretchEngine, Mode, TimeStretch};
use zonus_model::boxtime;
use zonus_model::project::{
    Project, WarpMarker, box_formants, box_stretch_ratio, box_transpose, markers_bend,
    read_warp_markers,
};

/// What a render answers: two renders with the same key are the same audio. The rate is part of it
/// -- a render restored from a bundle can come from another rate, and a vocoder pass cannot be
/// transposed after the fact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StretchKey {
    pub ratio: f64,
    pub semitones: f64,
    pub formants: bool,
    pub draft: bool,
    pub warp_key: i64,
    pub rate: f64,
}

impl StretchKey {
    /// The C++ `matches` and the rate test of `ensureClipStretch`.
    pub fn matches(&self, other: &StretchKey) -> bool {
        (self.ratio - other.ratio).abs() <= 1.0e-9
            && (self.semitones - other.semitones).abs() <= 1.0e-9
            && self.formants == other.formants
            && self.draft == other.draft
            && self.warp_key == other.warp_key
            && (self.rate - other.rate).abs() <= 1.0e-6
    }
}

/// C++ `warpKeyOf`: the markers folded into one number (wrapping, as the C++ arithmetic does).
pub fn warp_key_of(markers: &[WarpMarker]) -> i64 {
    markers.iter().fold(0i64, |k, m| {
        k.wrapping_mul(1_000_003)
            .wrapping_add(m.src.wrapping_mul(31))
            .wrapping_add(m.dst)
    })
}

/// One render's parameters (C++ `StretchJob`).
#[derive(Clone, Debug, PartialEq)]
pub struct StretchJob {
    pub key: StretchKey,
    pub warped: bool,
    pub markers: Vec<WarpMarker>,
}

/// C++ `renderClipStretch`: the original through Rubber Band offline, time and pitch in one pass,
/// the warp as key frames. Shared by the worker and the inline path, so exactly one piece of code
/// renders a stretch. Empty when it produced nothing or was abandoned.
pub fn render_clip_stretch(
    src: &dyn AudioSource,
    job: &StretchJob,
    should_abort: Option<&dyn Fn() -> bool>,
) -> Vec<Vec<f32>> {
    let mut ts = TimeStretch::default();
    let rate = if job.key.rate > 0.0 {
        job.key.rate
    } else {
        48000.0
    };
    let engine = if job.key.draft {
        StretchEngine::Faster
    } else {
        StretchEngine::Finer
    };
    ts.prepare(rate, src.channels(), Mode::Offline, engine);
    ts.set_time_ratio(job.key.ratio);
    ts.set_pitch_scale(2.0f64.powf(job.key.semitones / 12.0));
    ts.set_formant_preserved(job.key.formants);
    if job.warped {
        // Not the markers at the first and last sample: Rubber Band handles its ends from the ratio,
        // and a key frame at sample 0 makes it compute a ratio from a zero-length span (a NaN).
        let last = src.len() as i64 - 1;
        let frames: BTreeMap<i64, i64> = job
            .markers
            .iter()
            .filter(|m| m.src > 0 && m.src < last)
            .map(|m| (m.src, m.dst))
            .collect();
        if !frames.is_empty() {
            ts.set_key_frame_map(&frames);
        }
    }
    ts.process_offline(src, should_abort)
}

/// One kept render: its key, and its audio -- in memory when it was rendered this session, or the
/// file a bundle keeps it in, which a build opens like media (streamed when the build streams).
/// Neither: the clip needs no stretch, or rendered nothing.
#[derive(Clone)]
pub struct StretchEntry {
    pub key: StretchKey,
    pub buffer: Option<AudioSourcePtr>,
    pub file: Option<std::path::PathBuf>,
}

impl StretchEntry {
    /// A render held in memory.
    pub fn in_memory(key: StretchKey, buffer: Option<AudioSourcePtr>) -> Self {
        Self {
            key,
            buffer,
            file: None,
        }
    }

    /// A render read from `file` as a build plays it, nothing read until then.
    pub fn on_file(key: StretchKey, file: std::path::PathBuf) -> Self {
        Self {
            key,
            buffer: None,
            file: Some(file),
        }
    }

    /// Whether there is audio: a buffer or a file.
    pub fn has_audio(&self) -> bool {
        self.buffer.is_some() || self.file.is_some()
    }
}

/// A render the bundle keeps at another rate than the engine's was when the project opened: the
/// answer to a question the build is not asking, so it waits until a build asks exactly that (the
/// device switched to its rate) and is then played from its file like any other kept render. Kept for a save meanwhile, so opening a project at another rate does not throw away a
/// render that took seconds to make.
#[derive(Clone, Debug)]
pub struct StretchOnDisk {
    pub key: StretchKey,
    pub path: std::path::PathBuf,
}

/// A clip waiting for its render: what to render it from.
#[derive(Clone)]
pub(crate) struct Pending {
    pub(crate) source: AudioSourcePtr,
    pub(crate) job: StretchJob,
}

/// What the build plays a clip with.
pub(crate) enum Decision {
    /// No stretch: the original.
    None,
    /// Through the real-time stretcher (the standing preference, or waiting for its render).
    Stream,
    /// The rendered audio, at the ratio it was rendered at.
    Rendered(AudioSourcePtr, f64),
    /// The rendered audio in a bundle's file, for the build to open like media.
    RenderedFile(std::path::PathBuf, f64),
}

/// The kept renders and the waiting clips, held across rebuilds by whoever builds the runtime.
#[derive(Default)]
pub struct StretchCache {
    entries: HashMap<Uuid, StretchEntry>,
    /// Renders left in the bundle, by clip (`StretchOnDisk`); only for a clip with no entry.
    on_disk: HashMap<Uuid, StretchOnDisk>,
    pending: HashMap<Uuid, Pending>,
    /// Defer a render rather than block on it, when the clip can stream meanwhile.
    defer: bool,
    /// The deferred renders landed since the queue was last empty (C++ `stretchesRenderedInBatch`):
    /// with what is left, how far the batch has come.
    rendered_in_batch: usize,
    /// Every build renders at final quality and renders it now, whatever the project's draft
    /// setting and whatever the build's own quality (C++ `forcingFinalQuality`): set for exactly
    /// one live rebuild by `ZonusApp::upgrade_stretches_to_final_quality` through
    /// `EngineHandle::force_final_stretches`, never left on.
    pub(crate) force_final: bool,
}

/// C++ `clipStreamableStretch`: something to stretch, forwards and unlooped. What may stream by
/// the real-time preference.
pub(crate) fn streamable(project: &Project, b: &BoxData) -> bool {
    use zonus_model::schema::key;
    !b.get(key::REVERSED).to_bool() && !b.get(key::LOOP_ENABLED).to_bool() && bridgeable(project, b)
}

/// Something to stretch, looped or not, either way round: what may stream while its render waits.
/// A reversed clip streams with the source read back to front (`ReversedSource`), the stretcher
/// still running forwards; a looped one with the position wrapped into its cycle, each wrap a
/// locate (a prime's silence, until the render lands). Not in C++, which renders either on the spot
/// (17 s for each on a 14.7 M-sample clip); the final render is C++'s either way, as a
/// final-quality build never defers.
pub(crate) fn bridgeable(project: &Project, b: &BoxData) -> bool {
    let tc = project.time_conv();
    let ratio = box_stretch_ratio(b);
    changes_length(ratio, boxtime::length(b, &tc))
        || box_transpose(b).abs() > 1.0e-9
        || markers_bend(&read_warp_markers(b, &tc), ratio)
}

/// Does the ratio move the clip's length by a sample?
pub(crate) fn changes_length(ratio: f64, length: i64) -> bool {
    (ratio - 1.0).abs() * length.max(1) as f64 >= 1.0
}

impl StretchCache {
    /// The renders held in memory, and their samples' bytes (one played from its file is the
    /// media's to count).
    pub fn memory(&self) -> (usize, u64) {
        self.entries
            .values()
            .filter_map(|e| e.buffer.as_ref())
            .fold((0, 0), |(n, b), s| {
                (n + 1, b + s.len() as u64 * s.channels() as u64 * 4)
            })
    }

    /// A cache that defers renders (a live runtime).
    pub fn deferring() -> Self {
        Self {
            defer: true,
            ..Self::default()
        }
    }

    pub fn is_pending(&self, clip: Uuid) -> bool {
        self.pending.contains_key(&clip)
    }
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
    /// How far the batch of deferred renders has come, 0 to 1: the renders landed since the queue
    /// was empty against those plus the ones still waiting (C++ `stretchRenderProgress`); 1 with
    /// none waiting.
    pub fn batch_progress(&self) -> f64 {
        let left = self.pending.len();
        if left == 0 {
            return 1.0;
        }
        self.rendered_in_batch as f64 / (self.rendered_in_batch + left) as f64
    }
    /// `n` deferred renders landed (the pump's and the export's drain alike, or the bar lies); the
    /// batch is over once nothing waits, and the next one starts from nothing.
    pub(crate) fn count_batch(&mut self, n: usize) {
        self.rendered_in_batch += n;
        if self.pending.is_empty() {
            self.rendered_in_batch = 0;
        }
    }
    pub fn entry(&self, clip: Uuid) -> Option<&StretchEntry> {
        self.entries.get(&clip)
    }
    /// Every kept render with audio, for a save (C++ `stretchRendersForSave`).
    pub fn renders(&self) -> impl Iterator<Item = (Uuid, &StretchEntry)> {
        self.entries
            .iter()
            .filter(|(_, e)| e.has_audio())
            .map(|(id, e)| (*id, e))
    }
    /// One put back, as read from a bundle; a live entry already answering for the clip wins
    /// (C++ `restoreStretchRender`).
    pub fn restore(&mut self, clip: Uuid, entry: StretchEntry) {
        self.entries.entry(clip).or_insert(entry);
    }
    /// One left on disk, as found in a bundle at another rate; nothing is read. An entry already
    /// answering for the clip wins.
    pub fn restore_on_disk(&mut self, clip: Uuid, render: StretchOnDisk) {
        if !self.entries.contains_key(&clip) {
            self.on_disk.insert(clip, render);
        }
    }
    /// The renders left on disk for clips with no entry, for a save to keep.
    pub fn on_disk(&self) -> impl Iterator<Item = (Uuid, &StretchOnDisk)> {
        self.on_disk
            .iter()
            .filter(|(id, _)| !self.entries.contains_key(id))
            .map(|(id, d)| (*id, d))
    }
    /// A finished render in place of its clip's pending state.
    pub(crate) fn install(&mut self, clip: Uuid, key: StretchKey, rendered: Vec<Vec<f32>>) {
        self.pending.remove(&clip);
        self.on_disk.remove(&clip);
        let buffer =
            (!rendered.first().is_none_or(Vec::is_empty)).then(|| make_ram_source(rendered));
        self.entries
            .insert(clip, StretchEntry::in_memory(key, buffer));
    }
    pub(crate) fn pending_jobs(&self) -> impl Iterator<Item = (Uuid, &Pending)> {
        self.pending.iter().map(|(id, p)| (*id, p))
    }
    /// The entries whose clip box is gone (C++ `pruneStretchCache`).
    pub fn prune(&mut self, project: &Project) {
        self.entries.retain(|id, _| project.graph().contains(*id));
        self.on_disk.retain(|id, _| project.graph().contains(*id));
        self.pending.retain(|id, _| project.graph().contains(*id));
    }
    /// The waiting clips, nearest the playhead first: by distance to the clip's nearest edge, zero
    /// inside it (C++ `pendingInPlayheadOrder`).
    pub fn pending_in_playhead_order(&self, project: &Project, around: i64) -> Vec<Uuid> {
        let tc = project.time_conv();
        let mut order: Vec<(i64, Uuid)> = self
            .pending
            .keys()
            .filter_map(|id| {
                let b = project.graph().get_box(*id)?;
                let (start, len) = (boxtime::start(b, &tc), boxtime::length(b, &tc));
                let d = if around < start {
                    start - around
                } else if around > start + len {
                    around - (start + len)
                } else {
                    0
                };
                Some((d, *id))
            })
            .collect();
        order.sort_by_key(|(d, _)| *d);
        order.into_iter().map(|(_, id)| id).collect()
    }
    /// Renders the waiting clips now, nearest `around` first, at most `limit` (all with None): the
    /// synchronous drain before an export, or a test. Returns how many; rebuild after.
    pub fn render_pending(
        &mut self,
        project: &Project,
        around: i64,
        limit: Option<usize>,
    ) -> usize {
        let order = self.pending_in_playhead_order(project, around);
        let mut done = 0;
        for id in order.into_iter().take(limit.unwrap_or(usize::MAX)) {
            let Some(p) = self.pending.get(&id).cloned() else {
                continue;
            };
            let rendered = render_clip_stretch(p.source.as_ref(), &p.job, None);
            self.install(id, p.job.key, rendered);
            done += 1;
        }
        self.count_batch(done);
        done
    }

    /// `ensureClipStretch` for an offline (committed) stretch, the real-time cases decided by the
    /// caller: the kept render when its key holds, else -- deferred when it may and the clip can
    /// stream meanwhile -- a render now from the ORIGINAL (never from the last render, which would
    /// compound the artefacts of every ratio tried on the way).
    pub(crate) fn decide(
        &mut self,
        project: &Project,
        b: &BoxData,
        original: &AudioSourcePtr,
        rate: f64,
        final_quality: bool,
    ) -> Decision {
        let tc = project.time_conv();
        let id = b.id();
        let ratio = box_stretch_ratio(b);
        let semitones = box_transpose(b);
        let formants = box_formants(b);
        let markers = read_warp_markers(b, &tc);
        let warped = markers_bend(&markers, ratio);
        // Draft only while working, when asked: off by default, so what is heard is what a bounce
        // makes.
        let draft = project.is_draft_stretch_while_editing() && !final_quality && !self.force_final;
        let key = StretchKey {
            ratio,
            semitones,
            formants,
            draft,
            warp_key: warp_key_of(&markers),
            rate,
        };
        let neutral = StretchKey {
            ratio: 1.0,
            semitones: 0.0,
            formants,
            draft,
            warp_key: 0,
            rate,
        };
        // Left on disk at this very key (the device is at its rate now): played from its file, not
        // rendered again.
        if let Some(d) = (self.on_disk.get(&id)).filter(|d| d.key.matches(&key)) {
            let entry = StretchEntry::on_file(key, d.path.clone());
            self.on_disk.remove(&id);
            self.entries.insert(id, entry);
        }
        if let Some(e) = self.entries.get(&id).filter(|e| e.key.matches(&key)) {
            return match (&e.buffer, &e.file) {
                (Some(src), _) => Decision::Rendered(src.clone(), ratio),
                (None, Some(file)) => Decision::RenderedFile(file.clone(), ratio),
                (None, None) => Decision::None,
            };
        }
        // Nothing to do only when ALL of them are neutral: a transpose at ratio 1, or a warp whose
        // overall ratio is 1, still renders.
        if !changes_length(ratio, boxtime::length(b, &tc)) && semitones.abs() <= 1.0e-9 && !warped {
            self.entries
                .insert(id, StretchEntry::in_memory(neutral, None));
            return Decision::None;
        }
        if original.is_empty() || original.channels() == 0 {
            self.entries
                .insert(id, StretchEntry::in_memory(neutral, None));
            return Decision::None;
        }
        let job = StretchJob {
            key,
            warped,
            markers,
        };
        if self.defer && !final_quality && !self.force_final && bridgeable(project, b) {
            self.entries.remove(&id);
            self.pending.insert(
                id,
                Pending {
                    source: original.clone(),
                    job,
                },
            );
            return Decision::Stream;
        }
        self.pending.remove(&id);
        let rendered = render_clip_stretch(original.as_ref(), &job, None);
        self.install(id, key, rendered);
        match &self.entries[&id].buffer {
            Some(src) => Decision::Rendered(src.clone(), ratio),
            // A render that produced nothing plays dry rather than silent.
            None => Decision::None,
        }
    }
}
