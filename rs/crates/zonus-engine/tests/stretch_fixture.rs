//! What the stretch-bridge tests share: a tone rising from quiet to loud -- reversed it falls,
//! looped it saws -- on one clip stretched by `RATIO`, built with a stretch cache, played block by
//! block as the engine plays it, and measured as loudness per chunk.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use zonus_box::Uuid;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::runtime::{BuildOptions, build_tracks_with_cache};
use zonus_engine::runtime_clips::MediaCache;
use zonus_engine::stretch_cache::StretchCache;
use zonus_engine::track::Track;
use zonus_model::project::{ClipInput, Project};
use zonus_wav::{SampleFormat, WavSpec};

pub const SR: f64 = 48000.0;
pub const BLOCK: usize = 512;
pub const LEN: usize = 2 * 48000;
pub const RATIO: f64 = 1.5;
/// The stretched clip's length.
pub const OUT: usize = (LEN as f64 * RATIO) as usize;
/// The chunk the loudness is measured over.
pub const CHUNK: usize = 4096;

/// A 440 Hz tone rising from quiet to loud: reversed, it falls.
pub fn rising_tone(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zonus-stretch-tone-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.wav"));
    let ch: Vec<f32> = (0..LEN)
        .map(|i| {
            let t = i as f64 / LEN as f64;
            ((0.05 + 0.85 * t) * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / SR).sin()) as f32
        })
        .collect();
    let spec = WavSpec {
        channels: 1,
        sample_rate: SR as u32,
        format: SampleFormat::Float32,
    };
    zonus_wav::write_file(&path, spec, None, &[&ch]).unwrap();
    path
}

/// A track with one clip of the rising tone, stretched by `RATIO`.
pub fn project(name: &str) -> (Project, Uuid, Uuid) {
    let mut p = Project::new();
    p.set_sample_rate(SR);
    let t = p.add_track("T", Uuid::nil());
    let input = ClipInput {
        name: "tone".into(),
        length: LEN as i64,
        source_rate: SR,
        media: rising_tone(name).to_string_lossy().into_owned(),
        ..ClipInput::default()
    };
    let c = p.add_clip(t, &input, "");
    p.set_clip_stretch_ratio(c, RATIO);
    (p, t, c)
}

pub fn opts(final_quality: bool) -> BuildOptions {
    BuildOptions {
        sample_rate: SR,
        block: BLOCK,
        final_quality,
    }
}

pub fn build(
    p: &mut Project,
    cache: &Rc<RefCell<StretchCache>>,
    final_quality: bool,
) -> Vec<Track> {
    let mut media = MediaCache::default().with_stretch_cache(Rc::clone(cache));
    build_tracks_with_cache(p, &opts(final_quality), &mut media)
}

/// The clip played from its start to its end, block by block as the engine plays it.
pub fn play(track: &mut Track) -> Vec<f32> {
    let c = &mut track.clips_mut()[0];
    let (start, len) = (c.start_sample(), c.length_samples() as usize);
    let mut out = Vec::with_capacity(len);
    let mut block = AudioBuffer::new(1, BLOCK);
    let mut at = 0;
    while at < len {
        block.clear();
        c.render_into(&mut block, start + at as i64, BLOCK);
        let n = BLOCK.min(len - at);
        out.extend_from_slice(&block.channel(0)[..n]);
        at += n;
    }
    out
}

/// RMS per chunk.
pub fn loudness(audio: &[f32]) -> Vec<f32> {
    audio
        .chunks(CHUNK)
        .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt())
        .collect()
}
