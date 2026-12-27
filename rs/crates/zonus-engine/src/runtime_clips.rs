//! A track's audio clips and comps built from their boxes (the C++ `reconcileClips`,
//! `applyClipBox`, `ensureClipStretch` as a render sees it, and `reconcileComps` with
//! `applyTakeWindow`), on media read through `zonus-media` at the engine's rate.
//!
//! The stretch is decided as C++ decides it: a clip that follows the tempo or is warped by hand
//! streams through the real-time player (unless the project turned real time off); any other
//! stretch or transpose is rendered offline, at final quality where asked (an export, the oracle).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use std::sync::Arc;
use zonus_box::{BoxData, Uuid};

use zonus_media::source::{AudioSourcePtr, ReadAhead, StreamAudioSource};
use zonus_model::boxtime;
use zonus_model::project::{
    Project, box_formants, box_stretch_ratio, box_transpose, markers_bend, read_warp_markers,
};
use zonus_model::schema::{self, key};
use zonus_model::time::TimeConv;
use zonus_model::timeline::FadeCurve;
use zonus_model::warp_schedule::WarpSchedule;

use crate::audio_clip::{AudioClip, ChannelMode};
use crate::comp_group::{CompGroup, apply_take_edit};
use crate::runtime::BuildOptions;
use crate::stretch_cache::{Decision, StretchCache};
use crate::track::Track;

/// Where media streams from instead of being read whole: the thread that fills the windows, the
/// window's length in frames (C++ `ProjectBundle::StreamOptions`), and whether the sources read
/// blocking (`StreamAudioSource::set_blocking_reads`): an offline render's, never the live
/// engine's -- a source the audio thread plays must not wait on the disk.
#[derive(Clone)]
pub struct StreamMedia {
    pub read_ahead: Arc<ReadAhead>,
    pub window_frames: usize,
    pub blocking_reads: bool,
}

/// Where a clip reads a streamed source: what a locate has to have in memory before the transport
/// plays from there (`EngineHandle::prime`).
#[derive(Clone)]
pub struct StreamUse {
    pub source: Arc<StreamAudioSource>,
    pub start: i64,
    pub offset: i64,
    pub length: i64,
    pub looped: bool,
    /// A looped clip's cycle (`AudioClip::loop_cycle`).
    pub cycle: zonus_model::clip_loop::LoopCycle,
    pub reversed: bool,
}

impl StreamUse {
    /// Fills the windows the clip reads at timeline sample `pos` -- or its head, when it starts
    /// within `ahead` samples -- now. A stretched clip reads near, not at, the index this gives;
    /// two windows from it cover that.
    pub fn prime(&self, pos: i64, ahead: i64) {
        if let Some(index) = self.index_at(pos, ahead) {
            self.source.prefetch(index);
        }
    }

    /// The same windows asked for without waiting (`StreamAudioSource::request`): what the audio
    /// thread asks ahead of a loop's wrap. No locks waited on, no allocation.
    pub fn request(&self, pos: i64, ahead: i64) {
        if let Some(index) = self.index_at(pos, ahead) {
            self.source.request(index);
        }
    }

    /// The source frame the clip reads at timeline sample `pos`, or its head when it starts within
    /// `ahead` samples; None when it does not play there.
    fn index_at(&self, pos: i64, ahead: i64) -> Option<i64> {
        let end = self.start + self.length;
        if pos >= end || pos + ahead < self.start || self.length <= 0 {
            return None;
        }
        let rel = (pos - self.start).max(0);
        if self.looped {
            let c = &self.cycle;
            return Some(if self.reversed {
                c.head + c.unit - 1 - c.position(rel)
            } else {
                c.source_at(rel)
            });
        }
        Some(if self.reversed {
            self.offset + (self.length - 1 - rel).max(0)
        } else {
            self.offset + rel
        })
    }
}

/// A prime of every streamed source the clips read at `pos` (`EngineHandle::prime_task`): one
/// thread per source at most as many as the machine has cores, as the files are read and
/// converted independently. Message thread or a thread of its own; never the audio thread.
pub struct PrimeTask {
    pub(crate) uses: Vec<StreamUse>,
    pub(crate) pos: i64,
    pub(crate) ahead: i64,
}

impl PrimeTask {
    pub fn run(self) {
        // Grouped by source: one source's windows are filled under its own lock, one at a time.
        let mut by_source: Vec<Vec<&StreamUse>> = Vec::new();
        for u in &self.uses {
            match by_source
                .iter_mut()
                .find(|g| Arc::ptr_eq(&g[0].source, &u.source))
            {
                Some(g) => g.push(u),
                None => by_source.push(vec![u]),
            }
        }
        let threads = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(by_source.len())
            .max(1);
        let (pos, ahead) = (self.pos, self.ahead);
        std::thread::scope(|scope| {
            for chunk in by_source.chunks(by_source.len().div_ceil(threads).max(1)) {
                scope.spawn(move || {
                    for group in chunk {
                        for u in group {
                            u.prime(pos, ahead);
                        }
                    }
                });
            }
        });
    }
}

/// Who reads a streamed file: a track, a take lane of a comp group, or a frozen track, with the lane
/// (0 but for a comp's). A source keeps four windows, which is what ONE reader needs toward a
/// loop's end -- the one it plays, the next, and the loop's start. Two readers of one file took
/// each other's, and the sound stuttered for the last half second of every pass (the person's
/// report, 2026-12-14), so each reader streams through a source of its own.
pub(crate) type Reader = (Uuid, i32);

/// The reader a file read whole is kept under: it has no windows to compete for, so all share it.
const EVERYONE: Reader = (Uuid::nil(), 0);

/// A source one build opened, for the next to use again: what it was opened as (the rate, the
/// stream window or read whole) and the file as it was then (its length and modification time).
#[derive(Clone)]
struct Kept {
    source: AudioSourcePtr,
    streamed: Option<Arc<StreamAudioSource>>,
    rate: u64,
    /// The read-ahead that services it, its window and its blocking reads; none read whole.
    stream: Option<(usize, usize, bool)>,
    stamp: (u64, std::time::SystemTime),
}

/// The media a build opened, by file and (streamed) its reader, for the next build (C++ `MediaLibrary` holds its sources for
/// the project's life). Opening a source is not cheap -- a streamed one reads its header and fills
/// its first window, one read whole reads and converts the file -- and a rebuild follows every
/// edit: on a project of fifteen files that was 143 ms of a 146 ms rebuild, every time. Kept, a
/// streamed source also keeps the windows it has filled. A file is opened again when it changed on
/// disk, or is wanted at another rate or stream window; what a build no longer names is let go.
#[derive(Clone, Default)]
pub struct MediaKept {
    by_path: HashMap<(std::path::PathBuf, Reader), Kept>,
}

/// Where the media a box names lives: the project's media folder, or the name itself as a path when
/// there is none. The one join, so a build and a lookup cannot disagree about which file it is.
pub(crate) fn media_path(project: &Project, name: &str) -> std::path::PathBuf {
    match project.media_dir() {
        Some(dir) => dir.join(name),
        None => std::path::PathBuf::from(name),
    }
}

/// What a build's media holds in memory (the performance panel, Perf-3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaMemory {
    /// Files read whole, and their samples' bytes.
    pub ram_files: usize,
    pub ram_bytes: u64,
    /// Files streamed, and their windows' bytes (zonus-media keeps `NUM_WINDOWS`, 4, a source,
    /// allocated when it opens; a file has a source for each of its readers).
    pub streamed_files: usize,
    pub streamed_bytes: u64,
}

/// A stream's windows a source (zonus-media's `source::windows::NUM_WINDOWS`).
const STREAM_WINDOWS: u64 = 4;

impl MediaKept {
    /// What its sources hold: the bytes of the samples of those read whole, the windows of those
    /// streamed.
    pub fn memory(&self) -> MediaMemory {
        let mut m = MediaMemory::default();
        let mut streamed = std::collections::HashSet::new();
        for ((path, _), k) in &self.by_path {
            let channels = k.source.channels() as u64;
            match k.stream {
                Some((_, window, _)) if k.streamed.is_some() => {
                    streamed.insert(path);
                    m.streamed_bytes += STREAM_WINDOWS * window as u64 * channels * 4;
                }
                _ => {
                    m.ram_files += 1;
                    m.ram_bytes += k.source.len() as u64 * channels * 4;
                }
            }
        }
        m.streamed_files = streamed.len();
        m
    }

    /// The source a build opened for the media `name` of `project`, as the clips play it (at the
    /// engine's rate; streamed or read whole). None when no clip of that build names it.
    pub fn source(&self, project: &Project, name: &str) -> Option<AudioSourcePtr> {
        let path = media_path(project, name);
        self.by_path
            .iter()
            .find(|((p, _), _)| *p == path)
            .map(|(_, k)| k.source.clone())
    }

    pub fn len(&self) -> usize {
        self.by_path.len()
    }
    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }
}

fn file_stamp(path: &std::path::Path) -> Option<(u64, std::time::SystemTime)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Media opened once per name and reader: a file read whole is shared by every clip that names it, a
/// streamed one by the clips of one [`Reader`].
#[derive(Default)]
pub struct MediaCache {
    by_name: HashMap<(String, Reader), AudioSourcePtr>,
    stream: Option<StreamMedia>,
    /// The streamed ones, by name and reader, and every clip that reads one.
    streamed: HashMap<(String, Reader), Arc<StreamAudioSource>>,
    /// The streams this build opened itself: they hold their file's first window only.
    fresh: Vec<Arc<StreamAudioSource>>,
    pub(crate) uses: Vec<StreamUse>,
    /// The renders kept across builds (`stretch_cache.rs`); none renders every stretch anew.
    pub(crate) stretches: Option<Rc<RefCell<StretchCache>>>,
    /// What the last build opened, and what this one has.
    kept: MediaKept,
    opened: MediaKept,
}

impl MediaCache {
    /// This cache's builds keep their stretch renders in `stretches`, and defer them when it does.
    pub fn with_stretch_cache(mut self, stretches: Rc<RefCell<StretchCache>>) -> Self {
        self.stretches = Some(stretches);
        self
    }

    /// This cache uses again what an earlier build opened ([`take_kept`](Self::take_kept)).
    pub fn with_kept(mut self, kept: MediaKept) -> Self {
        self.kept = kept;
        self
    }

    /// What this build opened or used again, for the next one.
    pub fn take_kept(&mut self) -> MediaKept {
        std::mem::take(&mut self.opened)
    }

    /// A cache that streams what it can (C++ `MediaLibrary::resolve` with a reader).
    pub fn streamed(stream: StreamMedia) -> Self {
        Self {
            stream: Some(stream),
            ..Self::default()
        }
    }

    /// `clip` reads the media `name`, or the streamed render `st` plays it from: noted when what
    /// it reads streams, so a locate primes it.
    fn note_use(&mut self, name: &str, reader: Reader, clip: &AudioClip, st: &Stretch) {
        let source = match st {
            Stretch::Rendered(_, _, Some(render)) => Some(Arc::clone(render)),
            Stretch::Rendered(_, _, None) => None, // in memory: nothing to prime
            _ => self.streamed.get(&(name.to_string(), reader)).cloned(),
        };
        if let Some(source) = source {
            self.uses.push(StreamUse {
                source,
                start: clip.start_sample(),
                offset: clip.source_offset(),
                length: clip.length_samples(),
                looped: clip.is_looped(),
                cycle: clip.loop_cycle(),
                reversed: clip.is_reversed(),
            });
        }
    }

    /// The media a box names, from the project's media folder at `rate`: streamed when the cache
    /// streams and the file can be (an uncompressed WAV whose rate converts to `rate`), else read
    /// whole into RAM. Its length is told to the model, which measures warps and takes against
    /// it; a file that cannot be read -- absent, or there but not decodable -- is noted missing.
    pub(crate) fn resolve(
        &mut self,
        project: &mut Project,
        name: &str,
        reader: Reader,
        rate: f64,
    ) -> Option<AudioSourcePtr> {
        if name.is_empty() {
            return None;
        }
        let named = (name.to_string(), reader);
        if let Some(s) = self.by_name.get(&named) {
            return Some(s.clone());
        }
        let path = media_path(project, name);
        let Some((source, streamed)) = self.open_file(path, reader, rate) else {
            // Absent or not decodable alike: noted once, the box keeps its place (C++
            // `Project::resolveMedia`).
            project.note_missing_media(name);
            project.note_media_channels(name, None);
            return None;
        };
        if let Some(s) = streamed {
            self.streamed.insert(named.clone(), s);
        }
        project.note_media_length(name, Some(source.len() as i64));
        // The width too, streamed or read whole: the Inspector's Channels row offers a channel
        // only for a file that has it.
        project.note_media_channels(name, Some(source.channels() as i32));
        self.by_name.insert(named, source.clone());
        Some(source)
    }

    /// The audio file at `path` at `rate`, as this build plays it: what the last build opened when
    /// the file, the rate and the stream are all as they were, else opened again -- streamed when
    /// the cache streams and the file can be, else read whole into RAM (converted with the same
    /// sinc either way). Also the stream, when it is one. None when it cannot be read.
    ///
    /// A stream is `reader`'s own; a file read whole is everyone's.
    ///
    /// Shared by the media a box names and a frozen track's capture, so neither is read again on
    /// every rebuild and both convert a file at another rate the one way.
    pub(crate) fn open_file(
        &mut self,
        path: std::path::PathBuf,
        reader: Reader,
        rate: f64,
    ) -> Option<(AudioSourcePtr, Option<Arc<StreamAudioSource>>)> {
        let stream = self.stream.as_ref().map(|s| {
            (
                Arc::as_ptr(&s.read_ahead) as usize,
                s.window_frames,
                s.blocking_reads,
            )
        });
        let stamp = file_stamp(&path);
        for who in [reader, EVERYONE] {
            let at = (path.clone(), who);
            // This build's own first (another clip opened it), then the last build's.
            if let Some(k) = self.opened.by_path.get(&at) {
                return Some((k.source.clone(), k.streamed.clone()));
            }
            let again = self.kept.by_path.remove(&at).filter(|k| {
                k.rate == rate.to_bits() && k.stream == stream && Some(k.stamp) == stamp
            });
            if let Some(k) = again {
                let found = (k.source.clone(), k.streamed.clone());
                self.opened.by_path.insert(at, k);
                return Some(found);
            }
        }
        let streamed = self.stream.as_ref().and_then(|s| {
            let source = StreamAudioSource::open(&path, s.window_frames, rate).ok()?;
            source.set_blocking_reads(s.blocking_reads);
            s.read_ahead.attach(&source);
            self.fresh.push(Arc::clone(&source));
            Some(source)
        });
        let source: AudioSourcePtr = match &streamed {
            Some(s) => Arc::clone(s) as AudioSourcePtr,
            None => {
                zonus_media::import::import_file(&path, rate, None, &mut |_| {})
                    .ok()?
                    .source
            }
        };
        if let Some(stamp) = stamp {
            let kept = Kept {
                source: source.clone(),
                streamed: streamed.clone(),
                rate: rate.to_bits(),
                stream,
                stamp,
            };
            let who = if streamed.is_some() { reader } else { EVERYONE };
            self.opened.by_path.insert((path, who), kept);
        }
        Some((source, streamed))
    }

    /// The uses of the streams this build opened: what a rebuild under a playing transport fills at
    /// the playhead, as a new stream holds its file's first window only.
    pub(crate) fn fresh_uses(&self) -> Vec<StreamUse> {
        self.uses
            .iter()
            .filter(|u| self.fresh.iter().any(|f| Arc::ptr_eq(f, &u.source)))
            .cloned()
            .collect()
    }

    /// A frozen track's capture is read as it plays: a locate primes it like a clip's media.
    pub(crate) fn note_frozen_use(&mut self, source: &Arc<StreamAudioSource>, start: i64) {
        let length = zonus_media::source::AudioSource::len(source.as_ref()) as i64;
        self.uses.push(StreamUse {
            source: Arc::clone(source),
            start,
            offset: 0,
            length,
            looped: false,
            cycle: zonus_model::clip_loop::LoopCycle::of(None, 0, length),
            reversed: false,
        });
    }
}

fn fade_curve(v: i32) -> FadeCurve {
    match v {
        0 => FadeCurve::Linear,
        2 => FadeCurve::SCurve,
        3 => FadeCurve::Exponential,
        4 => FadeCurve::Logarithmic,
        _ => FadeCurve::EqualPower,
    }
}

/// A curve key, equal power when absent.
fn curve_or_default(b: &BoxData, k: &str) -> FadeCurve {
    if b.has(k) {
        fade_curve(b.get(k).to_int())
    } else {
        FadeCurve::EqualPower
    }
}

/// How a clip plays its stretch.
enum Stretch {
    None,
    /// The render, its ratio, and the stream it is when it plays from a file that streams.
    Rendered(AudioSourcePtr, f64, Option<Arc<StreamAudioSource>>),
    Realtime {
        schedule: WarpSchedule,
        semitones: f64,
        formants: bool,
        finer: bool,
    },
}

fn stretch_for(
    project: &Project,
    b: &BoxData,
    original: &AudioSourcePtr,
    reader: Reader,
    opts: &BuildOptions,
    media: &mut MediaCache,
) -> Stretch {
    let ratio = box_stretch_ratio(b);
    let markers = read_warp_markers(b, &project.time_conv());
    let warped = markers_bend(&markers, ratio);
    let streamable = crate::stretch_cache::streamable(project, b);
    let rt_pref = project.view_property(key::FOLLOW_TEMPO_REALTIME);
    // A clip WAITING for its render streams whatever the preference says: a bridge until the
    // render lands, the alternative to which is a frozen application. A reversed one too, read
    // back to front (`bridgeable`); only a forward one streams by preference.
    let pending = media
        .stretches
        .as_ref()
        .is_some_and(|c| c.borrow().is_pending(b.id()));
    let realtime = (pending && crate::stretch_cache::bridgeable(project, b))
        || (streamable
            && (rt_pref.is_void() || rt_pref.to_bool())
            && (b.get(key::FOLLOW_TEMPO).to_bool() || warped));
    if realtime {
        return realtime_stretch(project, b, original.len() as i64);
    }
    let decision = match &media.stretches {
        Some(c) => {
            c.borrow_mut()
                .decide(project, b, original, opts.sample_rate, opts.final_quality)
        }
        None => crate::stretch_cache::StretchCache::default().decide(
            project,
            b,
            original,
            opts.sample_rate,
            opts.final_quality,
        ),
    };
    match decision {
        Decision::None => Stretch::None,
        Decision::Stream => realtime_stretch(project, b, original.len() as i64),
        Decision::Rendered(src, ratio) => Stretch::Rendered(src, ratio, None),
        // A kept render, opened as the build opens media; gone from disk, the clip plays real
        // time this build.
        Decision::RenderedFile(file, ratio) => {
            match media.open_file(file, reader, opts.sample_rate) {
                Some((src, streamed)) => Stretch::Rendered(src, ratio, streamed),
                None => realtime_stretch(project, b, original.len() as i64),
            }
        }
    }
}

/// The real-time stretcher's settings for a clip: its schedule against the media it plays, so a
/// bent clip's tail lands where the offline render's does (media x ratio, or its end marker),
/// transpose and formants. (C++ built it with no media length -- `clipMediaLength` finds no clip
/// off its track during the reconcile -- and the tail ran on at the ratio; fixed in both apps.)
fn realtime_stretch(project: &Project, b: &BoxData, media_len: i64) -> Stretch {
    Stretch::Realtime {
        schedule: project.warp_schedule_with_length(b.id(), media_len),
        semitones: box_transpose(b),
        formants: box_formants(b),
        finer: project.view_property(key::REALTIME_STRETCH_FINER).to_bool(),
    }
}

/// The stretch onto the clip, before anything measures the window.
fn apply_stretch(clip: &mut AudioClip, st: &Stretch) {
    match st {
        Stretch::Rendered(src, ratio, _) => clip.set_stretched_source(Some(src.clone()), *ratio),
        _ => clip.set_stretched_source(None, 1.0),
    }
}

fn apply_realtime(clip: &mut AudioClip, st: &Stretch, opts: &BuildOptions) {
    match st {
        Stretch::Realtime {
            schedule,
            semitones,
            formants,
            finer,
        } => clip.set_realtime_stretch(
            schedule,
            *semitones,
            *formants,
            opts.sample_rate,
            opts.block,
            *finer,
        ),
        _ => clip.clear_realtime_stretch(),
    }
}

fn apply_channel_mode(clip: &mut AudioClip, b: &BoxData) {
    let mode = if b.has(key::CHANNEL_MODE) {
        b.get(key::CHANNEL_MODE).to_int()
    } else {
        0
    };
    let first = if b.has(key::CHANNEL_INDEX) {
        b.get(key::CHANNEL_INDEX).to_int()
    } else {
        0
    };
    clip.set_channel_mode(ChannelMode::from_i32(mode), first);
}

/// A clip box onto its runtime clip, in C++'s order: the stretch, then the window, then the fades.
fn apply_clip_box(
    clip: &mut AudioClip,
    b: &BoxData,
    tc: &TimeConv,
    st: &Stretch,
    opts: &BuildOptions,
) {
    apply_stretch(clip, st);
    clip.set_name(b.get(key::NAME).to_text());
    clip.set_start_sample(boxtime::start(b, tc));
    clip.set_looped(b.get(key::LOOP_ENABLED).to_bool());
    clip.set_loop_region(boxtime::loop_region(b, tc));
    apply_realtime(clip, st, opts);
    clip.set_source_offset(boxtime::offset(b, tc));
    clip.set_visible_length(boxtime::length(b, tc));
    clip.set_gain(b.get(key::GAIN).to_double() as f32);
    clip.set_fade_in(
        boxtime::fade_in(b, tc),
        fade_curve(b.get(key::FADE_IN_CURVE).to_int()),
    );
    clip.set_fade_out(
        boxtime::fade_out(b, tc),
        fade_curve(b.get(key::FADE_OUT_CURVE).to_int()),
    );
    clip.set_fade_in_xfade(b.get(key::FADE_IN_XFADE).to_bool());
    clip.set_fade_out_xfade(b.get(key::FADE_OUT_XFADE).to_bool());
    clip.set_reversed(b.get(key::REVERSED).to_bool());
    clip.set_phase_invert(b.get(key::PHASE_INVERT).to_bool());
    clip.set_muted(b.get(key::MUTED).to_bool());
    clip.set_colour_argb(zonus_model::schema::colour_argb(&b.get(key::COLOUR)));
    apply_channel_mode(clip, b);
}

/// Every clip the track box lists, built on the media it names. A clip whose media cannot be read
/// is left out, as C++ builds no runtime clip for it.
pub(crate) fn build_clips(
    t: &mut Track,
    project: &mut Project,
    track_box: &BoxData,
    opts: &BuildOptions,
    media: &mut MediaCache,
) {
    let tc = project.time_conv();
    let reader = (track_box.id(), 0);
    for cid in schema::child_ids(track_box, key::CLIPS) {
        let Some(cb) = project.graph().get_box(cid).cloned() else {
            continue;
        };
        let Some(src) = media.resolve(
            project,
            &cb.get(key::MEDIA).to_text(),
            reader,
            opts.sample_rate,
        ) else {
            continue;
        };
        let mut clip = AudioClip::new(cb.get(key::NAME).to_text(), src.clone(), 0);
        clip.set_box_id(cid);
        let st = stretch_for(project, &cb, &src, reader, opts, media);
        apply_clip_box(&mut clip, &cb, &tc, &st, opts);
        media.note_use(&cb.get(key::MEDIA).to_text(), reader, &clip, &st);
        t.add_clip(clip);
    }
}

/// Every comp group the track box lists: the region, the result's fades and gain, the comps, and
/// each take in its lane with its window (`applyTakeWindow`) and fades.
pub(crate) fn build_comps(
    t: &mut Track,
    project: &mut Project,
    track_box: &BoxData,
    opts: &BuildOptions,
    media: &mut MediaCache,
) {
    let tc = project.time_conv();
    for cg_id in schema::child_ids(track_box, key::COMP_GROUPS) {
        let Some(cgb) = project.graph().get_box(cg_id).cloned() else {
            continue;
        };
        let region_start = boxtime::start(&cgb, &tc);
        let mut g = CompGroup::new();
        g.set_box_id(cg_id);
        g.set_region(region_start, boxtime::loop_length(&cgb, &tc));
        g.set_fade_in(
            boxtime::fade_in(&cgb, &tc),
            curve_or_default(&cgb, key::FADE_IN_CURVE),
        );
        g.set_fade_out(
            boxtime::fade_out(&cgb, &tc),
            curve_or_default(&cgb, key::FADE_OUT_CURVE),
        );
        g.set_gain(if cgb.has(key::GAIN) {
            cgb.get(key::GAIN).to_double() as f32
        } else {
            1.0
        });
        g.set_muted(cgb.get(key::MUTED).to_bool());
        g.set_colour_argb(if cgb.has(key::COLOUR) {
            zonus_model::schema::colour_argb(&cgb.get(key::COLOUR))
        } else {
            0
        });
        g.set_take_row_height(if cgb.has(key::TAKE_ROW_H) {
            cgb.get(key::TAKE_ROW_H).to_int()
        } else {
            0
        });
        g.set_xfade_curve(fade_curve(project.comp_xfade_curve()));
        g.set_comps(project.comps(cg_id), project.active_comp(cg_id));
        g.set_active_lane(cgb.get(key::ACTIVE_TAKE).to_int());
        g.set_expanded(cgb.get(key::COMP_EXPANDED).to_bool());

        for (index, id) in schema::child_ids(&cgb, key::TAKES).into_iter().enumerate() {
            let Some(cb) = project.graph().get_box(id).cloned() else {
                continue;
            };
            let lane = if cb.has(key::TAKE_LANE) {
                cb.get(key::TAKE_LANE).to_int()
            } else {
                index as i32
            };
            // The takes of a loop recording share its one file, each at a place of its own.
            let reader = (cg_id, lane);
            let Some(src) = media.resolve(
                project,
                &cb.get(key::MEDIA).to_text(),
                reader,
                opts.sample_rate,
            ) else {
                continue;
            };
            let mut c = AudioClip::new(cb.get(key::NAME).to_text(), src.clone(), region_start);
            c.set_box_id(id);
            c.set_muted(cb.get(key::MUTED).to_bool());
            c.set_phase_invert(cb.get(key::PHASE_INVERT).to_bool());
            c.set_reversed(cb.get(key::REVERSED).to_bool());
            apply_channel_mode(&mut c, &cb);
            c.set_gain(cb.get(key::GAIN).to_double() as f32);
            let st = stretch_for(project, &cb, &src, reader, opts, media);
            apply_stretch(&mut c, &st);
            apply_realtime(&mut c, &st, opts);
            c.set_looped(cb.get(key::LOOP_ENABLED).to_bool());
            c.set_loop_region(boxtime::loop_region(&cb, &tc));
            // A following take is windowed like a clip; any other by its slide and trims.
            if cb.get(key::FOLLOW_TEMPO).to_bool() && boxtime::has_length(&cb) {
                c.set_start_sample(boxtime::start(&cb, &tc));
                c.set_source_offset(boxtime::offset(&cb, &tc));
                c.set_visible_length(boxtime::length(&cb, &tc));
            } else {
                apply_take_edit(
                    &mut c,
                    region_start,
                    boxtime::slide(&cb, &tc),
                    boxtime::trim_l(&cb, &tc),
                    boxtime::trim_r(&cb, &tc),
                );
            }
            c.set_fade_in(
                boxtime::fade_in(&cb, &tc),
                curve_or_default(&cb, key::FADE_IN_CURVE),
            );
            c.set_fade_out(
                boxtime::fade_out(&cb, &tc),
                curve_or_default(&cb, key::FADE_OUT_CURVE),
            );
            g.ensure_lanes(lane + 1);
            media.note_use(&cb.get(key::MEDIA).to_text(), reader, &c, &st);
            g.add_clip_to_lane(lane, c);
        }
        t.add_comp_group(g);
    }
}
