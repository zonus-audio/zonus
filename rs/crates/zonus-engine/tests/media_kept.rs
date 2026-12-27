//! A rebuild uses again the media the last build opened (`MediaKept`): opening is what a rebuild
//! spent its time on -- 143 ms of 146 on a project of fifteen streamed files -- and a streamed source
//! kept also keeps the windows it filled. A file is opened again when it changed on disk or is
//! wanted at another rate or stream window, and what no clip names any more is let go.

use std::path::Path;
use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::runtime::{BuildOptions, build_tracks_with_cache};
use zonus_engine::runtime_clips::{MediaCache, MediaKept, StreamMedia};
use zonus_engine::track::Track;
use zonus_media::source::{AudioSourcePtr, ReadAhead};
use zonus_model::project::{ClipInput, Project};
use zonus_wav::{SampleFormat, WavSpec};

fn opts(rate: f64) -> BuildOptions {
    BuildOptions {
        sample_rate: rate,
        block: 256,
        final_quality: false,
    }
}

fn wav(path: &Path, frames: usize) {
    let spec = WavSpec {
        channels: 1,
        sample_rate: 48000,
        format: SampleFormat::Float32,
    };
    zonus_wav::write_file(path, spec, None, &[&vec![0.25; frames]]).unwrap();
}

fn project(name: &str) -> (Project, Uuid, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("zonus-media-kept-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.wav");
    wav(&file, 4800);
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    p.set_media_folders(&dir, &dir.join("peaks"));
    let t = p.add_track("T", Uuid::nil());
    let input = ClipInput {
        name: "a".into(),
        length: 4800,
        source_rate: 48000.0,
        media: "a.wav".into(),
        ..ClipInput::default()
    };
    p.add_clip(t, &input, "");
    (p, t, dir)
}

/// One build with what `kept` holds; the source its one clip plays.
fn build(p: &mut Project, rate: f64, media: MediaCache, kept: &mut MediaKept) -> AudioSourcePtr {
    let mut media = media.with_kept(std::mem::take(kept));
    let tracks: Vec<Track> = build_tracks_with_cache(p, &opts(rate), &mut media);
    *kept = media.take_kept();
    tracks[0].clips()[0].original_source()
}

#[test]
fn a_rebuild_plays_the_same_source_until_the_file_or_the_rate_changes() {
    let (mut p, _, dir) = project("ram");
    let mut kept = MediaKept::default();
    let first = build(&mut p, 48000.0, MediaCache::default(), &mut kept);
    let again = build(&mut p, 48000.0, MediaCache::default(), &mut kept);
    assert!(
        Arc::ptr_eq(&first, &again),
        "the second build uses the first one's source"
    );
    assert_eq!(kept.len(), 1);

    // Rewritten in place: another length, so another file.
    std::thread::sleep(std::time::Duration::from_millis(20));
    wav(&dir.join("a.wav"), 9600);
    let rewritten = build(&mut p, 48000.0, MediaCache::default(), &mut kept);
    assert!(
        !Arc::ptr_eq(&again, &rewritten) && rewritten.len() == 9600,
        "a file changed on disk is read again: {} frames",
        rewritten.len()
    );
    assert_eq!(
        p.media_length_of(p.clip_ids(p.tracks()[0])[0]),
        9600,
        "and the model told"
    );

    let at_96k = build(&mut p, 96000.0, MediaCache::default(), &mut kept);
    assert!(
        !Arc::ptr_eq(&rewritten, &at_96k) && at_96k.len() == 19200,
        "another rate is another source: {} frames",
        at_96k.len()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_streamed_source_is_kept_for_its_own_read_ahead_and_window_only() {
    let (mut p, _, dir) = project("stream");
    let ra = Arc::new(ReadAhead::start());
    let streamed = |ra: &Arc<ReadAhead>, window: usize| {
        MediaCache::streamed(StreamMedia {
            read_ahead: Arc::clone(ra),
            window_frames: window,
            blocking_reads: false,
        })
    };
    let mut kept = MediaKept::default();
    let first = build(&mut p, 48000.0, streamed(&ra, 2048), &mut kept);
    let again = build(&mut p, 48000.0, streamed(&ra, 2048), &mut kept);
    assert!(Arc::ptr_eq(&first, &again), "kept, its windows with it");
    let window = build(&mut p, 48000.0, streamed(&ra, 4096), &mut kept);
    assert!(
        !Arc::ptr_eq(&again, &window),
        "another window: opened again"
    );
    let other = Arc::new(ReadAhead::start());
    let moved = build(&mut p, 48000.0, streamed(&other, 4096), &mut kept);
    assert!(
        !Arc::ptr_eq(&window, &moved),
        "another read-ahead: opened again, or nothing would fill its windows"
    );
    let whole = build(&mut p, 48000.0, MediaCache::default(), &mut kept);
    assert!(!Arc::ptr_eq(&moved, &whole), "read whole: opened again");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_no_clip_names_any_more_is_let_go() {
    let (mut p, t, dir) = project("drop");
    let mut kept = MediaKept::default();
    build(&mut p, 48000.0, MediaCache::default(), &mut kept);
    assert_eq!(kept.len(), 1);
    let clip = p.clip_ids(t)[0];
    p.remove_clips(&[clip], 0);
    let mut media = MediaCache::default().with_kept(std::mem::take(&mut kept));
    build_tracks_with_cache(&mut p, &opts(48000.0), &mut media);
    kept = media.take_kept();
    assert!(kept.is_empty(), "nothing kept: {}", kept.len());
    let _ = std::fs::remove_dir_all(&dir);
}

use crate::devices_fixture;

#[test]
fn the_live_handle_keeps_its_media_across_rebuilds() {
    let (mut p, t) = devices_fixture::project("kept-live");
    let mut rig = devices_fixture::live_rig(devices_fixture::FakeFactory::default());
    assert_eq!(rig.handle.kept_media(), 0, "nothing before the first build");
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.rebuild(&mut p).unwrap();
    assert_eq!(
        rig.handle.kept_media(),
        1,
        "the one file, kept for the next edit"
    );
    let media = p
        .graph()
        .get_box(p.clip_ids(t)[0])
        .unwrap()
        .get(zonus_model::schema::key::MEDIA)
        .to_text();
    let source = rig
        .handle
        .kept_source(&p, &media)
        .expect("the source it plays");
    assert_eq!(
        source.len(),
        devices_fixture::LEN,
        "at the engine's rate, whole"
    );
    assert!(
        rig.handle.kept_source(&p, "nosuch.wav").is_none(),
        "nothing for media no clip plays"
    );
    rig.handle.transport().play();
    assert!(
        rig.play(2).iter().any(|s| s.abs() > 0.1),
        "and the rebuilt tracks play it"
    );
}

#[test]
fn a_file_there_but_not_decodable_is_noted_missing_once() {
    let (mut p, _, dir) = project("undecodable");
    std::fs::write(dir.join("a.wav"), b"not a wave file at all").unwrap();
    p.recount_missing_media();
    assert!(
        p.missing_media().is_empty(),
        "the file is in the folder, so the load's count passes it: {:?}",
        p.missing_media()
    );
    for media in [MediaCache::default(), MediaCache::default()] {
        let mut media = media;
        let tracks: Vec<Track> = build_tracks_with_cache(&mut p, &opts(48000.0), &mut media);
        assert!(
            tracks[0].clips().is_empty(),
            "no clip plays what did not decode"
        );
    }
    assert_eq!(
        p.missing_media(),
        ["a.wav".to_string()],
        "noted by the build that could not read it, once over two builds"
    );
    assert!(p.is_clip_media_missing(p.clip_ids(p.tracks()[0])[0]));
    let _ = std::fs::remove_dir_all(&dir);
}
