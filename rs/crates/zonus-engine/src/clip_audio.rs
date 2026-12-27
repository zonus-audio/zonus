//! What the clip verbs need of a clip's AUDIO, asked on the message thread (C++ reads the runtime
//! clip `runtimeClipForBox` finds): its window's peak (`normalizeClip`), its file's channel count
//! (`canExplodeClip`), and a run of clips rendered as one buffer (`glueClips`; Flatten Comps renders
//! the same way). The tracks themselves belong to the audio thread, so the clip is built again from
//! its box, by the build that made the playing one -- the same media, stretch and window -- and
//! dropped after.
//!
//! Each verb's model half takes the answer (`Project::normalize_clip`, `explode_clips_to_tracks`,
//! `glue_clips`), so the model never reads audio.

use std::path::Path;

use zonus_box::Uuid;
use zonus_media::peaks::WaveformPeaks;
use zonus_model::project::{ImportedFile, Project};
use zonus_model::schema::key;
use zonus_wav::{SampleFormat, WavSpec};

use crate::audio_clip::AudioClip;
use crate::buffer::AudioBuffer;
use crate::runtime::BuildOptions;
use crate::runtime_clips::MediaCache;
use crate::track::Track;
use crate::types::SampleCount;

/// The track box holding `clip` as a clip or as a take of one of its comp groups.
fn holder(project: &Project, clip: Uuid) -> Option<Uuid> {
    project.tracks().into_iter().find(|t| {
        project.clip_ids(*t).contains(&clip)
            || project
                .comp_group_ids(*t)
                .into_iter()
                .any(|cg| project.take_ids(cg).contains(&clip))
    })
}

/// The audio of the track holding `clip`, as the runtime builds it: its clips and its comps.
fn build_holder(
    project: &mut Project,
    clip: Uuid,
    opts: &BuildOptions,
    media: &mut MediaCache,
) -> Option<Track> {
    let track = holder(project, clip)?;
    build_track(project, track, opts, media)
}

/// The audio of `track`, as the runtime builds it: its clips and its comps.
fn build_track(
    project: &mut Project,
    track: Uuid,
    opts: &BuildOptions,
    media: &mut MediaCache,
) -> Option<Track> {
    let tb = project.track_box(track)?.clone();
    project.prepare_for_engine(opts.sample_rate);
    let mut t = Track::new(0, tb.get(key::NAME).to_text());
    t.set_box_id(tb.id());
    t.prepare(opts.sample_rate, opts.block);
    crate::runtime_clips::build_clips(&mut t, project, &tb, opts, media);
    crate::runtime_clips::build_comps(&mut t, project, &tb, opts, media);
    Some(t)
}

/// The runtime clip of a clip or take box (C++ `runtimeClipForBox`: a track's clips first, then
/// its takes), built from the box; none when its media cannot be read.
pub fn runtime_clip(
    project: &mut Project,
    clip: Uuid,
    opts: &BuildOptions,
    media: &mut MediaCache,
) -> Option<AudioClip> {
    let mut t = build_holder(project, clip, opts, media)?;
    if let Some(i) = t.clips().iter().position(|c| c.box_id() == clip) {
        return Some(t.clips_mut().swap_remove(i));
    }
    t.comp_groups_mut().iter_mut().find_map(|g| {
        g.lanes_mut().iter_mut().find_map(|lane| {
            let i = lane.iter().position(|c| c.box_id() == clip)?;
            Some(lane.swap_remove(i))
        })
    })
}

/// The peak of what the clip plays over its window (`AudioClip::window_peak`); none when there is
/// no runtime clip. Normalising sets the gain to its inverse.
pub fn clip_window_peak(
    project: &mut Project,
    clip: Uuid,
    opts: &BuildOptions,
    media: &mut MediaCache,
) -> Option<f32> {
    runtime_clip(project, clip, opts, media).map(|c| c.window_peak())
}

/// How many channels the clip's ORIGINAL source has (a stretch renders as wide), which is what
/// Explode to Tracks splits; none when there is no runtime clip.
pub fn clip_source_channels(
    project: &mut Project,
    clip: Uuid,
    opts: &BuildOptions,
    media: &mut MediaCache,
) -> Option<usize> {
    runtime_clip(project, clip, opts, media).map(|c| c.original_source().channels())
}

/// A run of clips rendered as one buffer, and where its first sample sits on the timeline.
pub struct ClipRender {
    pub audio: AudioBuffer,
    pub start: SampleCount,
}

/// The clips among `clips` that `track` holds, rendered over their whole span from the leftmost
/// start (C++ `glueClips`' render): each clip's gain, fades and mute baked in, the gaps silent, as
/// wide as the widest clip PLAYS (two clips playing one channel of a six-channel file render one
/// channel). Rendered block by block as the engine plays it, so a real-time stretch renders as it
/// sounds. None for fewer than two clips with audio: nothing to consolidate.
pub fn render_clips(
    project: &mut Project,
    track: Uuid,
    clips: &[Uuid],
    opts: &BuildOptions,
    media: &mut MediaCache,
) -> Option<ClipRender> {
    let first = *project.clip_ids(track).iter().find(|c| clips.contains(c))?;
    let mut t = build_holder(project, first, opts, media)?;
    let mut picked: Vec<AudioClip> = t
        .clips_mut()
        .drain(..)
        .filter(|c| clips.contains(&c.box_id()))
        .collect();
    if picked.len() < 2 {
        return None;
    }
    let start = picked.iter().map(AudioClip::start_sample).min()?;
    let end = picked.iter().map(AudioClip::end_sample).max()?;
    let span = usize::try_from(end - start).ok()?;
    let channels = picked
        .iter()
        .map(|c| c.output_channels().max(1) as usize)
        .max()?;
    let mut audio = AudioBuffer::new(channels, span);
    let step = opts.block.max(1);
    let mut block = AudioBuffer::new(channels, step);
    let mut at = 0usize;
    while at < span {
        let n = step.min(span - at);
        block.clear();
        for c in &mut picked {
            c.render_into(&mut block, start + at as SampleCount, n);
        }
        for ch in 0..channels {
            audio.channel_mut(ch)[at..at + n].copy_from_slice(&block.channel(ch)[..n]);
        }
        at += n;
    }
    Some(ClipRender { audio, start })
}

/// Each comp group of `track` rendered over its region, as it plays -- the result's gain, fades and
/// mute included -- block by block as the engine plays it (C++ `flattenCompGroups`' render): one per
/// comp with a region, in the track's order, starting at its region. As wide as its widest take
/// plays, and never narrower than two. Rendered while the takes still exist, for
/// `Project::flatten_comp_groups`.
pub fn render_comp_groups(
    project: &mut Project,
    track: Uuid,
    opts: &BuildOptions,
    media: &mut MediaCache,
) -> Vec<ClipRender> {
    let Some(mut t) = build_track(project, track, opts, media) else {
        return Vec::new();
    };
    let step = opts.block.max(1);
    let mut out = Vec::new();
    for g in t.comp_groups_mut() {
        let Ok(span) = usize::try_from(g.region_length()) else {
            continue;
        };
        if span == 0 {
            continue;
        }
        let channels = g
            .lanes()
            .iter()
            .flatten()
            .map(|c| c.output_channels().max(1) as usize)
            .fold(2, usize::max);
        let start = g.region_start();
        let mut audio = AudioBuffer::new(channels, span);
        let mut block = AudioBuffer::new(channels, step);
        let mut scratch = AudioBuffer::new(channels, step);
        let mut at = 0usize;
        while at < span {
            let n = step.min(span - at);
            block.clear();
            g.render_into(&mut block, start + at as SampleCount, n, Some(&mut scratch));
            for ch in 0..channels {
                audio.channel_mut(ch)[at..at + n].copy_from_slice(&block.channel(ch)[..n]);
            }
            at += n;
        }
        out.push(ClipRender { audio, start });
    }
    out
}

/// A render written into the media folder `dir`, under the name C++ gives audio held in memory
/// (`ram_<12 hex>.wav`), and what a clip box needs to name it. `name` is the clip's. Its peak
/// summary goes into `peaks_dir` beside it (`<stem>.wfc`, C++ `writeWfcSidecar` at save), built
/// from the audio in hand: the arrangement draws a clip's waveform only from that summary.
/// Best-effort, as in C++: a summary not written fails nothing.
///
/// 32-bit float, not the 24 bits of imported media (`writeMediaWav`): a glue bakes every clip's
/// gain in, so it can sit above 0 dBFS -- C++ plays it from memory at full precision, and a
/// quantised file would clip exactly what the clip gain was going to bring down.
pub fn write_media(
    dir: &Path,
    peaks_dir: &Path,
    audio: &AudioBuffer,
    sample_rate: f64,
    name: &str,
) -> Result<ImportedFile, String> {
    if audio.num_samples() == 0 || sample_rate <= 0.0 {
        return Err("There is no audio to write.".into());
    }
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Zonus cannot create {}: {e}", dir.display()))?;
    let media = loop {
        let hex = Uuid::new_v4().simple().to_string();
        let n = format!("ram_{}.wav", &hex[..12]);
        if !dir.join(&n).exists() {
            break n;
        }
    };
    let path = dir.join(&media);
    let spec = WavSpec {
        channels: audio.num_channels().max(1) as u16,
        sample_rate: sample_rate as u32,
        format: SampleFormat::Float32,
    };
    let channels: Vec<&[f32]> = audio.channels().iter().map(Vec::as_slice).collect();
    zonus_wav::write_file(&path, spec, None, &channels).map_err(|_| {
        let _ = std::fs::remove_file(&path);
        format!("Zonus cannot write the audio to {}", dir.display())
    })?;
    let mut peaks = WaveformPeaks::default();
    peaks.build(audio.channels());
    if std::fs::create_dir_all(peaks_dir).is_ok() {
        let wfc = peaks_dir.join(&media).with_extension("wfc");
        let _ = std::fs::write(wfc, peaks.to_bytes());
    }
    Ok(ImportedFile {
        name: name.to_string(),
        length: audio.num_samples() as i64,
        source_file: String::new(),
        source_rate: sample_rate,
        media,
    })
}

impl crate::live_callback::EngineHandle {
    /// What the clip verbs build with: the playing build's rate and block, its stretch renders
    /// (so a clip measured or rendered is the clip heard), and media read whole.
    fn verb_build(&self) -> Option<(BuildOptions, MediaCache)> {
        let opts = BuildOptions {
            sample_rate: self.shape().sample_rate(),
            block: self.shape().max_frames(),
            final_quality: false,
        };
        (opts.sample_rate > 0.0 && opts.block > 0).then(|| {
            let media =
                MediaCache::default().with_stretch_cache(std::rc::Rc::clone(&self.stretches.cache));
            (opts, media)
        })
    }

    /// [`runtime_clip`] at the engine's rate, for an analysis of what it plays (lane I's Detect
    /// Tempo and Detect Bars). Message thread; reads the clip's media afresh (an unstreamed clip
    /// decoded whole), so once per analysis, never per frame.
    pub fn runtime_clip(&self, project: &mut Project, clip: Uuid) -> Option<AudioClip> {
        let (opts, mut media) = self.verb_build()?;
        runtime_clip(project, clip, &opts, &mut media)
    }

    /// [`clip_window_peak`] at the engine's rate. Message thread; reads the clip's media.
    pub fn clip_window_peak(&self, project: &mut Project, clip: Uuid) -> Option<f32> {
        let (opts, mut media) = self.verb_build()?;
        clip_window_peak(project, clip, &opts, &mut media)
    }

    /// [`clip_source_channels`] at the engine's rate. Message thread.
    pub fn clip_source_channels(&self, project: &mut Project, clip: Uuid) -> Option<usize> {
        let (opts, mut media) = self.verb_build()?;
        clip_source_channels(project, clip, &opts, &mut media)
    }

    /// [`render_clips`] at the engine's rate. Message thread; reads and renders the clips.
    pub fn render_clips(
        &self,
        project: &mut Project,
        track: Uuid,
        clips: &[Uuid],
    ) -> Option<ClipRender> {
        let (opts, mut media) = self.verb_build()?;
        render_clips(project, track, clips, &opts, &mut media)
    }

    /// [`render_comp_groups`] at the engine's rate. Message thread; reads and renders the takes.
    pub fn render_comp_groups(&self, project: &mut Project, track: Uuid) -> Vec<ClipRender> {
        let Some((opts, mut media)) = self.verb_build() else {
            return Vec::new();
        };
        render_comp_groups(project, track, &opts, &mut media)
    }
}
