//! The Project Media pool (`Tests_MediaPool.cpp`), the registry and relink edits, and which media a
//! file already is (the matcher half of `Tests_MediaDedup.cpp` that reads no audio).

use std::path::{Path, PathBuf};

use zonus_box::Uuid;
use zonus_model::media_identity::{self, By, Fnv1a64, Matcher};
use zonus_model::media_index::{self, Entry};
use zonus_model::project::{ClipInput, Project};
use zonus_model::schema::key;

fn clip(p: &mut Project, track: Uuid, media: &str, length: i64, path: &str, rate: f64) -> Uuid {
    let c = p.add_clip(
        track,
        &ClipInput {
            name: media.into(),
            length,
            source_rate: rate,
            media: media.into(),
            ..ClipInput::default()
        },
        path,
    );
    p.note_media_length(media, Some(length));
    p.note_media_channels(media, Some(1));
    c
}

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("zonus-rs-{tag}-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn write(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let f = self.0.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, bytes).unwrap();
        f
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A probe that answers every file: 44.1 kHz stereo.
fn probe() -> media_identity::Probe {
    Box::new(|_: &Path| Some((44100.0, 2)))
}

// --- the pool ----------------------------------------------------------------------------------

#[test]
fn one_row_per_source_sorted_with_registry_rate_and_loaded_length() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    clip(&mut p, t, "snare.wav", 500, "/media/snare.wav", 44100.0);
    clip(&mut p, t, "kick.wav", 1000, "/media/kick.wav", 48000.0);
    let pool = p.media_pool();
    let names: Vec<_> = pool.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["kick.wav", "snare.wav"], "sorted by file name");
    assert_eq!(pool[0].source_file, "/media/kick.wav");
    assert_eq!(
        (pool[0].sample_rate, pool[1].sample_rate),
        (48000.0, 44100.0)
    );
    assert_eq!((pool[0].length_samples, pool[0].channels), (1000, 1));
    assert!(
        pool.iter().all(|r| r.usage_count == 1 && !r.missing),
        "{pool:?}"
    );
}

#[test]
fn clips_sharing_a_source_collapse_to_one_row() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    clip(&mut p, t, "a.wav", 1000, "/m/loop.wav", 44100.0);
    clip(&mut p, t, "b.wav", 800, "/m/loop.wav", 44100.0);
    let pool = p.media_pool();
    assert_eq!(pool.len(), 1);
    assert_eq!(pool[0].usage_count, 2);
    assert_eq!(pool[0].length_samples, 1000, "the first clip's media");
    assert_eq!(p.clips_using_source("/m/loop.wav").len(), 2);
    assert!(p.clips_using_source("/m/nope.wav").is_empty());
}

#[test]
fn takes_count_as_usage() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let cg = p.add_comp_group(t, 0, 0);
    let t1 = p.add_take(cg, "/m/t1.wav", 0, 1000, "t1", -1);
    p.add_take(cg, "/m/t2.wav", 0, 500, "t2", -1);
    let pool = p.media_pool();
    assert_eq!(pool.len(), 2);
    assert!(pool.iter().all(|r| r.usage_count == 1), "{pool:?}");
    assert_eq!(p.clips_using_source("/m/t1.wav"), [t1]);
    assert!(
        pool.iter().all(|r| r.missing),
        "no media loaded for either take: {pool:?}"
    );
}

#[test]
fn names_sort_ignoring_case() {
    // Upper-cased, '_' (0x5F) sorts AFTER the letters ('A' is 0x41); lower-cased it would sort
    // before them ('a' is 0x61).
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    clip(&mut p, t, "1.wav", 10, "/m/beta.wav", 48000.0);
    clip(&mut p, t, "2.wav", 10, "/m/_x.wav", 48000.0);
    clip(&mut p, t, "3.wav", 10, "/m/Alpha.wav", 48000.0);
    let names: Vec<_> = p.media_pool().into_iter().map(|r| r.name).collect();
    assert_eq!(names, ["Alpha.wav", "beta.wav", "_x.wav"]);
}

#[test]
fn a_registered_orphan_is_listed_and_removable_but_a_used_source_is_kept() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    clip(&mut p, t, "a.wav", 10, "/m/used.wav", 48000.0);
    p.register_media_source("/m/orphan.wav", 44100.0);
    let pool = p.media_pool();
    assert_eq!(pool.len(), 2);
    let orphan = pool.iter().find(|r| r.name == "orphan.wav").unwrap();
    assert!(orphan.usage_count == 0 && !orphan.missing, "{orphan:?}");

    p.remove_media_source("/m/used.wav");
    p.remove_media_source("/m/orphan.wav");
    assert_eq!(
        p.media_source_rate("/m/used.wav"),
        48000.0,
        "still referenced: kept"
    );
    assert_eq!(p.media_source_rate("/m/orphan.wav"), 0.0, "an orphan goes");
}

// --- missing media and relink ------------------------------------------------------------------

#[test]
fn a_relink_renames_where_the_audio_came_from_in_one_step() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let named = clip(&mut p, t, "gone.wav", 10, "/old/Vox.wav", 48000.0);
    let cg = p.add_comp_group(t, 0, 0);
    let legacy = p.add_take(cg, "gone.wav", 0, 10, "take", -1); // no `media`: matched by sourceFile
    let other = clip(&mut p, t, "kept.wav", 10, "/old/Bass.wav", 48000.0);
    p.note_missing_media("gone.wav");
    assert!(p.is_clip_media_missing(named) && p.is_clip_media_missing(legacy));
    assert!(!p.is_clip_media_missing(other));

    assert_eq!(p.relink_media("gone.wav", "Vox take 2.wav", 44100.0), 2);
    let get = |p: &Project, b: Uuid, k: &str| p.graph().get_box(b).unwrap().get(k).to_text();
    for b in [named, legacy] {
        assert_eq!(get(&p, b, key::SOURCE_FILE), "Vox take 2.wav");
        assert_eq!(
            get(&p, b, key::MEDIA),
            "gone.wav",
            "the boxes keep naming the media"
        );
    }
    assert_eq!(get(&p, other, key::SOURCE_FILE), "/old/Bass.wav");
    assert_eq!(p.media_source_rate("Vox take 2.wav"), 44100.0);
    assert!(p.missing_media().is_empty() && !p.is_clip_media_missing(named));

    p.undo();
    assert_eq!(
        get(&p, named, key::SOURCE_FILE),
        "/old/Vox.wav",
        "one undo step"
    );
    assert_eq!(
        get(&p, legacy, key::MEDIA),
        "",
        "undone: the take names no media again"
    );
    assert_eq!(p.relink_media("", "x.wav", 48000.0), 0);
}

// --- the index ---------------------------------------------------------------------------------

#[test]
fn a_file_read_into_ram_is_matched_by_its_path_until_it_changes() {
    let d = Dir::new("media-seen");
    let loop_file = d.write("Session loop.wav", b"RIFF-one");
    let mut p = Project::new();
    p.record_media_seen("ram_1.wav", &loop_file, 48000.0);
    p.record_media_seen("ram_1.wav", &d.0.join("not there.wav"), 48000.0);
    let index = media_index::read_index(&p.view_property(key::MEDIA_INDEX));
    assert_eq!(index.len(), 1);
    assert!(index[0].converted && index[0].seen.len() == 1, "{index:?}");

    let m = p.media_matcher(vec!["ram_1.wav".into()], probe());
    let hit = m.quick(&loop_file);
    assert_eq!(
        (hit.name.as_str(), hit.by, hit.source_rate),
        ("ram_1.wav", By::Seen, 48000.0)
    );

    let gone = p.media_matcher(Vec::new(), probe());
    assert!(
        !gone.quick(&loop_file).found(),
        "not held and no file: not available"
    );

    // Rewritten in place: a newer modification time, so no longer what was seen.
    std::fs::write(&loop_file, b"RIFF-two").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&loop_file)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert!(!m.quick(&loop_file).found());
}

#[test]
fn merging_an_import_batch_skips_entries_never_seen() {
    let mut p = Project::new();
    let seen = Entry {
        name: "a.wav".into(),
        seen: vec![media_identity::seen_now(Path::new("/nowhere/a.wav"))],
        ..Entry::default()
    };
    let unseen = Entry {
        name: "b.wav".into(),
        ..Entry::default()
    };
    p.merge_media_index(std::slice::from_ref(&unseen));
    assert!(
        p.view_property(key::MEDIA_INDEX).is_void(),
        "nothing learnt, nothing written"
    );
    p.merge_media_index(&[seen, unseen]);
    let index = media_index::read_index(&p.view_property(key::MEDIA_INDEX));
    assert_eq!(
        index.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        ["a.wav"]
    );
}

// --- the matcher -------------------------------------------------------------------------------

#[test]
fn project_media_and_a_byte_identical_copy_are_that_media() {
    let d = Dir::new("media-bytes");
    let media = d.0.join("media");
    let own = d.write("media/Snare.wav", b"snare bytes");
    d.write("media/peaks.json", b"snare bytes"); // a sidecar, never media
    let copy = d.write("Pack B/Snare (copy).wav", b"snare bytes");
    let mut m = Matcher::new(Some(media), Vec::new(), None, probe());

    let hit = m.quick(&own);
    assert_eq!(
        (hit.name.as_str(), hit.by, hit.source_rate),
        ("Snare.wav", By::ProjectMedia, 44100.0)
    );
    assert!(!m.quick(&copy).found(), "a copy needs its contents read");
    let hit = m.find(&copy);
    assert_eq!((hit.name.as_str(), hit.by), ("Snare.wav", By::Bytes));
}

#[test]
fn files_of_one_size_that_differ_at_the_end_stay_apart() {
    let d = Dir::new("media-last");
    let mut a = vec![7u8; 9000];
    let b = d.write("media/Loop 1.wav", &a);
    *a.last_mut().unwrap() = 8;
    let c = d.write("Loop 2.wav", &a);
    assert!(!media_identity::same_bytes(&b, &c));
    assert!(media_identity::same_bytes(&b, &b));
    let mut m = Matcher::new(Some(d.0.join("media")), Vec::new(), None, probe());
    assert!(!m.find(&c).found());
}

#[test]
fn a_conversion_is_known_by_its_source_hash_size_rate_and_channels() {
    let d = Dir::new("media-hash");
    let src = d.write("Pad 44k.wav", b"the original pad");
    let again = d.write("Pad 44k again.wav", b"the original pad");
    let entry = |rate: f64, channels: i32| Entry {
        name: "pad.wav".into(),
        converted: true,
        source_rate: rate,
        source_size: 16,
        source_hash: media_identity::hash_file(&src),
        source_channels: channels,
        seen: vec![media_identity::seen_now(&src)],
    };
    let mut m = Matcher::new(
        Some(d.0.join("media")),
        vec![entry(44100.0, 2)],
        None,
        probe(),
    );
    let hit = m.find(&again);
    assert_eq!((hit.name.as_str(), hit.by), ("pad.wav", By::Hash));
    assert_eq!(m.quick(&src).by, By::Seen);

    let mut wrong_rate = Matcher::new(None, vec![entry(48000.0, 2)], None, probe());
    assert!(!wrong_rate.find(&again).found(), "the rate has to agree");
    let mut wrong_ch = Matcher::new(None, vec![entry(44100.0, 1)], None, probe());
    assert!(
        !wrong_ch.find(&again).found(),
        "the channel count has to agree"
    );
    let mut unreadable = Matcher::new(
        None,
        vec![entry(44100.0, 2)],
        None,
        Box::new(|_: &Path| None),
    );
    assert!(!unreadable.find(&again).found(), "not audio: no match");
}

#[test]
fn what_a_batch_adds_matches_the_files_after_it() {
    let d = Dir::new("media-add");
    let made = d.write("media/hat.wav", b"hat");
    let twin = d.write("Hat twin.wav", b"hat");
    let mut m = Matcher::new(Some(d.0.join("media")), Vec::new(), None, probe());
    assert!(m.find(&d.0.join("missing.wav")).by == By::None);
    m.add(&Entry {
        name: "hat.wav".into(),
        ..Entry::default()
    });
    assert_eq!(m.find(&twin).name, "hat.wav");
    assert_eq!(m.index().len(), 1);
    assert!(made.is_file());
}

#[test]
fn fnv1a_is_cpps_with_its_short_offset_basis_and_a_file_hash_is_never_zero() {
    let mut h = Fnv1a64::default();
    h.add(b"a");
    // NOT the standard FNV-1a (0xaf63dc4c8601ec8c): C++'s offset basis is a digit short, and
    // hashes already in saved indexes depend on it.
    assert_eq!(h.value, 0x44bd_8ad4_73cd_9906);
    let d = Dir::new("media-fnv");
    assert_eq!(
        media_identity::hash_file(&d.write("x", b"a")),
        0x44bd_8ad4_73cd_9906
    );
    assert_eq!(
        media_identity::hash_file(&d.0.join("none")),
        0,
        "unreadable is unknown"
    );
}

/// A clip whose box names no media and whose audio came from a path -- an imported session's file
/// that was not there -- is missing by that file's NAME, as an import reports it, and a relink by
/// that name finds it: a POSIX path and a Windows one.
#[test]
fn a_clip_without_media_is_missing_and_relinked_by_its_files_name() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let posix = clip(&mut p, t, "", 10, "/sessions/audio/gone.wav", 48000.0);
    let windows = clip(&mut p, t, "", 10, "C:\\Sessions\\Audio\\gone.wav", 48000.0);
    let other = clip(&mut p, t, "", 10, "/sessions/audio/gone2.wav", 48000.0);
    p.note_missing_media("gone.wav");
    let missing = [posix, windows, other].map(|c| p.is_clip_media_missing(c));
    assert_eq!(
        missing,
        [true, true, false],
        "by the file's name, not a prefix of it"
    );

    assert_eq!(p.relink_media("gone.wav", "found.wav", 48000.0), 2);
    assert!(!p.is_clip_media_missing(posix) && p.missing_media().is_empty());
}
