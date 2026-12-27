//! A device rate change re-presents the media (what C++ `repointMediaForRate` exists for): the
//! runtime is built from the boxes at the engine's rate, so a clip of a 44.1 kHz file plays at the
//! right speed and its full length at 48 kHz after a rebuild, streamed or read whole, and a frozen
//! capture comes back at the new rate too.

use zonus_box::Uuid;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::freeze_store;
use zonus_engine::runtime::{BuildOptions, build_tracks};
use zonus_model::freeze_files;
use zonus_model::project::{ClipInput, Project};
use zonus_wav::{SampleFormat, WavSpec};

fn opts(rate: f64) -> BuildOptions {
    BuildOptions {
        sample_rate: rate,
        block: 512,
        final_quality: false,
    }
}

#[test]
fn a_rebuild_at_another_rate_plays_the_media_at_the_right_speed_and_length() {
    let dir = std::env::temp_dir().join(format!("zonus-media-rate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("tone.wav");
    let spec = WavSpec {
        channels: 1,
        sample_rate: 44100,
        format: SampleFormat::Float32,
    };
    let ch = vec![0.5f32; 44100];
    zonus_wav::write_file(&file, spec, None, &[&ch]).unwrap();

    let mut p = Project::new();
    p.set_sample_rate(44100.0);
    let t = p.add_track("T", Uuid::nil());
    let input = ClipInput {
        name: "tone".into(),
        length: 44100,
        source_rate: 44100.0,
        media: file.to_string_lossy().into_owned(),
        ..ClipInput::default()
    };
    p.add_clip(t, &input, "");
    p.set_track_frozen(t, true);
    let capture = freeze_files::file_for(p.project_id(), t, None);
    freeze_store::write(
        &capture,
        &AudioBuffer::from_channels(vec![vec![0.25; 44100]]),
        44100.0,
        4410,
    )
    .unwrap();

    for (rate, frames) in [(44100.0, 44100usize), (48000.0, 48000), (44100.0, 44100)] {
        let tracks = build_tracks(&mut p, &opts(rate));
        let track = tracks.iter().find(|x| x.box_id() == t).unwrap();
        let clip = &track.clips()[0];
        let got = (clip.original_source().len(), clip.length_samples());
        assert!(
            got.0.abs_diff(frames) <= 1 && (got.1 as usize).abs_diff(frames) <= 1,
            "at {rate} Hz: media {} and clip {} samples, want {frames}",
            got.0,
            got.1
        );
        let want_start = (4410.0 / (44100.0 / rate)) as i64;
        assert!(
            (track.frozen_length() as usize).abs_diff(frames) <= 1,
            "the capture at {rate} Hz: {} samples",
            track.frozen_length()
        );
        assert_eq!(
            track.params().frozen_start(),
            want_start,
            "its place at {rate} Hz"
        );
    }
    freeze_files::clear_project(p.project_id());
    let _ = std::fs::remove_dir_all(&dir);
}
