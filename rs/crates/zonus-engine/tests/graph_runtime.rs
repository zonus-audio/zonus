//! The runtime follows the graph through undo and a reopen (C++ `Tests_GraphRuntime`): a track
//! deleted and brought back by undo plays its clip's audio again; a clip deleted before a save and
//! brought back after the project is reopened plays too, because the save kept the media the
//! history still names; and a set that changes nothing is no undo step. The rest of the C++ unit is
//! elsewhere: "a save is not an edit" in app-core's `tests/metering.rs`, the relinks in
//! `zonus-model/tests/media.rs` and the app's `gui_tests_missing_marks.rs`, a device's state across
//! undo in `tests/device_adapters.rs`.

use std::path::{Path, PathBuf};

use zonus_box::Uuid;
use zonus_engine::runtime::{BuildOptions, build_tracks_with_cache};
use zonus_engine::runtime_clips::MediaCache;
use zonus_model::project::{ClipInput, Project};
use zonus_wav::{SampleFormat, WavSpec};

const SR: f64 = 48000.0;
const LEN: usize = 2000;

fn scratch(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("zonus-graph-runtime-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A mono file of `v` throughout, C++'s `markedClip`.
fn marked(path: &Path, v: f32) {
    let spec = WavSpec {
        channels: 1,
        sample_rate: SR as u32,
        format: SampleFormat::Float32,
    };
    zonus_wav::write_file(path, spec, None, &[&vec![v; LEN]]).unwrap();
}

/// A project whose media folder is `dir`, with one track holding a clip of `v`.
fn project_with_clip(dir: &Path, track_name: &str, v: f32) -> (Project, Uuid, Uuid) {
    marked(&dir.join("marked.wav"), v);
    let mut p = Project::new();
    p.set_sample_rate(SR);
    p.set_media_folders(dir, &dir.join("peaks"));
    let t = p.add_track(track_name, Uuid::nil());
    let input = ClipInput {
        name: "marked".into(),
        length: LEN as i64,
        source_rate: SR,
        media: "marked.wav".into(),
        ..ClipInput::default()
    };
    let clip = p.add_clip(t, &input, "");
    assert!(!clip.is_nil(), "the clip is placed");
    (p, t, clip)
}

/// What the clip of box `clip` on the track of box `track` plays, as a build makes it: its
/// source's first sample, or None when it is not playing.
fn plays(p: &mut Project, track: Uuid, clip: Uuid) -> Option<f32> {
    let opts = BuildOptions {
        sample_rate: SR,
        block: 256,
        final_quality: false,
    };
    let tracks = build_tracks_with_cache(p, &opts, &mut MediaCache::default());
    let t = tracks.iter().find(|t| t.box_id() == track)?;
    let c = t.clips().iter().find(|c| c.box_id() == clip)?;
    Some(c.original_source().sample(0, 10))
}

#[test]
fn undo_of_a_track_deletion_brings_its_clip_back_with_its_audio() {
    let dir = scratch("track");
    let (mut p, t, clip) = project_with_clip(&dir, "Guitar", 0.25);
    assert_eq!(plays(&mut p, t, clip), Some(0.25), "it plays before");
    p.remove_track(t);
    assert_eq!(plays(&mut p, t, clip), None, "gone with its track");
    p.undo();
    assert_eq!(
        plays(&mut p, t, clip),
        Some(0.25),
        "undo of a track deletion: its clip plays its audio again"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn undo_of_a_track_deletion_brings_its_comp_back_with_every_takes_audio() {
    use zonus_model::project::RecordedTakeSpec;
    let dir = scratch("comp");
    let (mut p, t, _) = project_with_clip(&dir, "Vocal", 0.1);
    marked(&dir.join("take0.wav"), 0.3);
    marked(&dir.join("take1.wav"), 0.4);
    let group = p.add_comp_group(t, 4 * LEN as i64, LEN as i64);
    for lane in 0..2 {
        let spec = RecordedTakeSpec {
            name: format!("Take {}", lane + 1),
            media: format!("take{lane}.wav"),
            lane,
            start: 4 * LEN as i64,
            length: LEN as i64,
            media_length: LEN as i64,
            ..RecordedTakeSpec::default()
        };
        assert!(
            !p.add_recorded_take(group, &spec).is_nil(),
            "take {lane} placed"
        );
    }
    p.remove_track(t);
    p.undo();
    let opts = BuildOptions {
        sample_rate: SR,
        block: 256,
        final_quality: false,
    };
    let tracks = build_tracks_with_cache(&mut p, &opts, &mut MediaCache::default());
    let cg = (tracks.iter().find(|x| x.box_id() == t))
        .and_then(|x| x.comp_groups().iter().find(|g| g.box_id() == group));
    let take = |lane: i32| {
        cg.and_then(|g| g.lane(lane).first())
            .map(|c| c.original_source().sample(0, 10))
    };
    assert_eq!(
        (cg.is_some(), take(0), take(1)),
        (true, Some(0.3), Some(0.4)),
        "undo of a track deletion: its comp is back and its takes play their audio"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_delete_made_before_a_save_is_undone_after_a_reopen_with_its_audio() {
    let dir = scratch("reopen");
    let media = dir.join("scratch");
    std::fs::create_dir_all(&media).unwrap();
    let (mut p, t, clip) = project_with_clip(&media, "Bass", 0.6);
    p.remove_clips(&[clip], 0);
    let folder = dir.join("Song.zproj");
    zonus_model::bundle::save_folder(&mut p, SR, &folder).expect("saved");
    let kept = std::fs::read_dir(folder.join("media"))
        .map(|d| d.filter_map(Result::ok).count())
        .unwrap_or(0);
    let mut back = Project::new();
    zonus_model::bundle::load_folder(&mut back, &folder).expect("opened");
    back.undo();
    assert_eq!(
        plays(&mut back, t, clip),
        Some(0.6),
        "reopened, the delete undone: the clip plays its audio (the save kept {kept} media file(s))"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_set_that_changes_nothing_is_not_an_undo_step() {
    let dir = scratch("same");
    let (mut p, t, _) = project_with_clip(&dir, "Drums", 0.5);
    p.set_track_gain(t, 0.5);
    p.set_track_gain(t, 0.5); // a fader released where it was
    p.undo();
    assert_eq!(
        p.track_gain(t),
        1.0,
        "one undo takes back the one change: the gain is {}",
        p.track_gain(t)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
