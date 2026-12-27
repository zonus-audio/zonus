//! A frozen track's audio on disk (`Tests_Freeze`'s "the cache lives in the project's own bundle",
//! the store half of `Tests_MultichannelFreeze`): written where the project keeps it, moved into
//! the bundle by the first save, found by a load and played by the track, every channel and its
//! place on the timeline kept, resampled for an engine at another rate -- by the sinc every clip is
//! converted with, so nothing above the new Nyquist folds back -- and opened like a clip's media:
//! streamed when the build streams, and not read again by a rebuild that changed nothing about it.

use std::sync::Arc;
use zonus_box::Uuid;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::freeze_store;

use zonus_engine::runtime::{BuildOptions, build_tracks, build_tracks_with_cache};
use zonus_engine::runtime_clips::{MediaCache, MediaKept, StreamMedia};
use zonus_media::resample::converted_len;
use zonus_media::source::{AudioSourcePtr, ReadAhead};
use zonus_model::bundle;
use zonus_model::freeze_files;
use zonus_model::project::Project;

const SR: f64 = 48000.0;

/// Channel c holds `0.1 * (c + 1)`: which channel a sample came from.
fn tagged(channels: usize, frames: usize) -> AudioBuffer {
    AudioBuffer::from_channels(
        (0..channels)
            .map(|c| vec![0.1 * (c + 1) as f32; frames])
            .collect(),
    )
}

fn temp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("zonus-freeze-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// What a build at `rate` plays for track `t` -- the path the app takes (`apply_frozen` through the
/// build's media) -- read whole: the capture's channels and its start. None when it plays live.
fn played(p: &mut Project, t: Uuid, rate: f64) -> Option<(Vec<Vec<f32>>, i64)> {
    let opts = BuildOptions {
        sample_rate: rate,
        block: 512,
        final_quality: false,
    };
    let tracks = build_tracks(p, &opts);
    let track = tracks.iter().find(|x| x.box_id() == t)?;
    let source = track.frozen_audio()?;
    let mut channels = vec![vec![0.0f32; source.len()]; source.channels()];
    let mut dest: Vec<&mut [f32]> = channels.iter_mut().map(Vec::as_mut_slice).collect();
    source.read_offline(0, &mut dest);
    Some((channels, track.params().frozen_start()))
}

#[test]
fn a_capture_keeps_every_channel_and_its_place_and_is_resampled_for_another_rate() {
    let (mut p, t) = frozen_project("store", &tagged(6, 4000), 1000);
    let (back, start) = played(&mut p, t, SR).expect("plays its capture");
    assert_eq!((back.len(), back[0].len(), start), (6, 4000, 1000));
    assert!(
        (0..6).all(|c| back[c].iter().all(|v| *v == 0.1 * (c + 1) as f32)),
        "bit for bit"
    );

    let (at44, start44) = played(&mut p, t, 44100.0).expect("resampled");
    // The place through TimeConv, rounded: 1000 samples at 48 kHz are 918.75 at 44.1 kHz.
    assert_eq!(
        (at44.len(), at44[0].len(), start44),
        (6, converted_len(4000, SR, 44100.0), 919),
        "six channels, its length and its place counted at the new rate"
    );
    for (c, ch) in at44.iter().enumerate() {
        let v = ch[1800];
        assert!((v - 0.1 * (c + 1) as f32).abs() < 1e-3, "channel {c}: {v}");
    }
    let file = freeze_files::file_for(p.project_id(), t, p.freeze_dir());
    assert!(freeze_store::write(&file, &AudioBuffer::default(), SR, 0).is_err());
    std::fs::remove_file(&file).unwrap();
    assert!(
        played(&mut p, t, SR).is_none(),
        "a missing freeze plays live"
    );
    freeze_files::clear_project(p.project_id());
}

#[test]
fn the_cache_lives_in_the_projects_own_bundle() {
    let dir = temp("bundle");
    let mut p = Project::new();
    p.set_sample_rate(SR);
    let t = p.add_track("A", Uuid::nil());

    // Before a save the project has nowhere to live: the fallback answers.
    assert!(p.freeze_dir().is_none());
    let fallback = freeze_files::file_for(p.project_id(), t, p.freeze_dir());
    assert!(
        fallback.to_string_lossy().contains("Zonus"),
        "{}",
        fallback.display()
    );
    freeze_store::write(&fallback, &tagged(2, 4096), SR, 0).unwrap();
    p.set_track_frozen(t, true);

    // Saving adopts it, moved and not copied.
    bundle::save_folder(&mut p, SR, &dir).expect("saves");
    let in_bundle = dir.join("freeze").join(format!("{}.wav", t.hyphenated()));
    assert!(in_bundle.is_file(), "the freeze is in the bundle now");
    assert!(!fallback.exists(), "moved, not copied");
    assert_eq!(p.freeze_dir(), Some(dir.join("freeze").as_path()));
    assert_eq!(
        freeze_files::file_for(p.project_id(), t, p.freeze_dir()),
        in_bundle
    );

    // A load finds it, keeps the flag and plays the capture.
    let mut q = Project::new();
    bundle::load_folder(&mut q, &dir).expect("loads");
    assert_eq!(q.freeze_dir(), Some(dir.join("freeze").as_path()));
    assert_eq!(freeze_store::restore_frozen_tracks(&mut q), 1);
    assert!(q.is_track_edit_locked(t), "frozen, with its render");
    let opts = BuildOptions {
        sample_rate: SR,
        block: 512,
        final_quality: false,
    };
    let tracks = build_tracks(&mut q, &opts);
    let track = tracks.iter().find(|x| x.box_id() == t).unwrap();
    assert!(
        track.is_frozen() && track.frozen_length() == 4096,
        "the track plays its capture: {} samples",
        track.frozen_length()
    );

    // Its render gone, the flag is cleared rather than claiming a freeze.
    std::fs::remove_file(&in_bundle).unwrap();
    let mut r = Project::new();
    bundle::load_folder(&mut r, &dir).unwrap();
    assert_eq!(freeze_store::restore_frozen_tracks(&mut r), 0);
    assert!(!r.is_track_edit_locked(t));
    freeze_files::clear_project(p.project_id());
    let _ = std::fs::remove_dir_all(&dir);
}

/// RMS of `x` in dB against a full-scale sine's (0 dB = a sine of amplitude 1).
fn rms_db(x: &[f32]) -> f64 {
    let rms = (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    20.0 * (rms * std::f64::consts::SQRT_2).log10()
}

fn sine(hz: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| (0.5 * (2.0 * std::f64::consts::PI * hz * i as f64 / SR).sin()) as f32)
        .collect()
}

#[test]
fn a_capture_at_another_rate_keeps_its_band_and_folds_nothing_back() {
    // 48 kHz -> 44.1 kHz: 23 kHz is above the new Nyquist and must go, not come back at 21.1 kHz
    // (the 5-point Lagrange C++ used gave it back at -9.4 dB, measured on the same signal, against
    // -6.0 in); 1 kHz must pass as it was. Here: -161 dB and -6.02.
    let frames = 48000;
    for (hz, what) in [(23000.0, "above Nyquist"), (1000.0, "in band")] {
        let capture = AudioBuffer::from_channels(vec![sine(hz, frames)]);
        let (mut p, t) = frozen_project("alias", &capture, 0);
        let (back, _) = played(&mut p, t, 44100.0).expect("converted");
        freeze_files::clear_project(p.project_id());
        let body = &back[0][2000..back[0].len() - 2000];
        let db = rms_db(body);
        println!("{hz} Hz ({what}) at 44.1 kHz: {db:.2} dB against a full-scale sine, input -6.02");
        if hz > 22050.0 {
            assert!(db < -100.0, "{hz} Hz folded back at {db:.1} dB");
        } else {
            assert!((db + 6.02).abs() < 0.01, "{hz} Hz came out at {db:.3} dB");
        }
    }
}

/// A frozen track's project: its capture `capture` at 48 kHz, starting at `start`.
fn frozen_project(tag: &str, capture: &AudioBuffer, start: i64) -> (Project, Uuid) {
    let mut p = Project::new();
    p.set_sample_rate(SR);
    let t = p.add_track(tag, Uuid::nil());
    let file = freeze_files::file_for(p.project_id(), t, p.freeze_dir());
    freeze_store::write(&file, capture, SR, start).unwrap();
    p.set_track_frozen(t, true);
    (p, t)
}

/// One build at `rate` through `media` with what `kept` holds: the frozen track's capture.
fn frozen_source(
    p: &mut Project,
    t: Uuid,
    rate: f64,
    media: MediaCache,
    kept: &mut MediaKept,
) -> AudioSourcePtr {
    let opts = BuildOptions {
        sample_rate: rate,
        block: 512,
        final_quality: false,
    };
    let mut media = media.with_kept(std::mem::take(kept));
    let tracks = build_tracks_with_cache(p, &opts, &mut media);
    *kept = media.take_kept();
    let track = tracks.iter().find(|x| x.box_id() == t).unwrap();
    track.frozen_audio().expect("frozen").clone()
}

#[test]
fn a_rebuild_keeps_the_capture_until_its_file_or_the_rate_changes() {
    let (mut p, t) = frozen_project("kept", &tagged(2, 4800), 0);
    let mut kept = MediaKept::default();
    let first = frozen_source(&mut p, t, SR, MediaCache::default(), &mut kept);
    let again = frozen_source(&mut p, t, SR, MediaCache::default(), &mut kept);
    assert!(Arc::ptr_eq(&first, &again), "not read again by a rebuild");
    let at_44k = frozen_source(&mut p, t, 44100.0, MediaCache::default(), &mut kept);
    assert!(
        !Arc::ptr_eq(&again, &at_44k) && at_44k.len() == converted_len(4800, SR, 44100.0),
        "another rate is another source: {} frames",
        at_44k.len()
    );
    freeze_files::clear_project(p.project_id());
}

#[test]
fn a_frozen_track_streams_its_capture_and_plays_it() {
    let start = 1000;
    let (mut p, t) = frozen_project("stream", &tagged(2, 8192), start);
    let media = MediaCache::streamed(StreamMedia {
        read_ahead: Arc::new(ReadAhead::start()),
        window_frames: 1024,
        blocking_reads: true, // an offline build's: every block is there when it is asked for
    });
    let opts = BuildOptions {
        sample_rate: SR,
        block: 512,
        final_quality: false,
    };
    let mut media = media;
    let mut tracks = build_tracks_with_cache(&mut p, &opts, &mut media);
    let track = tracks.iter_mut().find(|x| x.box_id() == t).unwrap();
    assert!(
        track.frozen_audio().unwrap().ram().is_none(),
        "streamed, not read whole into RAM"
    );
    // A block that straddles the capture's start, then one deep inside it.
    for (at, want_from) in [(start - 100, 100usize), (start + 6000, 0)] {
        let mut buffer = AudioBuffer::new(2, 512);
        let mut midi = zonus_plugin_api::EventList::with_capacity(0);
        track.process_pre_fader(&mut buffer, 512, &mut midi, at, true, false);
        for c in 0..2 {
            let want = 0.1 * (c + 1) as f32;
            let ch = buffer.channel(c);
            let silent = ch[..want_from].iter().filter(|v| **v != 0.0).count();
            let wrong = ch[want_from..].iter().filter(|v| **v != want).count();
            assert!(
                silent == 0 && wrong == 0,
                "block at {at}, channel {c}: {silent} sounding before the capture, {wrong} of {} not {want}",
                512 - want_from
            );
        }
    }
    freeze_files::clear_project(p.project_id());
}
