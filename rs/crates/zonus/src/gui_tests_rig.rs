//! Shared by the tests that play audio through the fake device and read what came out: a DC clip
//! imported the way a person imports a file, and the program's output captured while it plays.

use super::*;
use std::path::PathBuf;

/// The fake device the fixture runs on.
pub(super) fn speakers() -> zonus_io_api::DeviceId {
    zonus_io_api::DeviceId("speakers".into())
}

/// A scratch folder of this test's own.
pub(super) fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zonus-rig-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A stereo WAV of `seconds` at the device's rate holding `level` throughout, imported through
/// File > Import Audio; the track it landed on.
pub(super) fn import_dc(f: &mut Fixture, dir: &Path, level: f32, seconds: f64) -> zonus_box::Uuid {
    let rate = f.app.audio.rate();
    let n = (seconds * rate) as usize;
    let x = vec![level; n];
    let spec = zonus_wav::WavSpec {
        channels: 2,
        sample_rate: rate as u32,
        format: zonus_wav::SampleFormat::Float32,
    };
    let wav = dir.join("dc.wav");
    zonus_wav::write_file(&wav, spec, None, &[&x, &x]).expect("a WAV written");
    f.s.files.push_back(vec![wav]);
    f.command(commands::IMPORT_AUDIO);
    super::import::finish_import(f);
    let p = &f.app.session.project;
    *p.tracks()
        .iter()
        .find(|t| !p.clip_ids(**t).is_empty())
        .expect("the import made a track with a clip")
}

/// The block size the fake device runs at.
pub(super) fn block(f: &Fixture) -> usize {
    f.app.audio.config.as_ref().unwrap().max_frames as usize
}

/// From the start, Play for `blocks` device blocks (the output cleared first); what channel
/// `channel` of the device produced meanwhile. The transport is stopped and rewound after.
pub(super) fn play_capture(f: &mut Fixture, blocks: usize, channel: usize) -> Vec<f32> {
    f.app.audio.transport().set_position(0);
    f.backend.take_output(&speakers(), channel);
    f.command(commands::TRANSPORT_PLAY_STOP);
    f.backend.pump(&speakers(), blocks);
    let out = f.backend.take_output(&speakers(), channel);
    f.command(commands::TRANSPORT_STOP);
    f.backend.pump(&speakers(), 2);
    f.backend.take_output(&speakers(), channel);
    f.app.audio.transport().set_position(0);
    out
}

pub(super) fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}
