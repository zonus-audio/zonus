//! States kept for recovery after a crash: what one holds opens again with its history and media,
//! which ones an entry keeps, whose entries are offered, and what they protect -- the temp folders
//! the startup clears and the media a save sweeps.

use std::path::{Path, PathBuf};

use zonus_box::{Uuid, Value};
use zonus_model::project::Project;
use zonus_model::recovery::{self, Entry, StateInfo};
use zonus_model::schema::{self, ClipSpec};
use zonus_model::{bundle, scratch_media};

const RATE: f64 = 48000.0;
const MINUTE: i64 = 60_000;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("zonus-recovery-{tag}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A project with one track and a clip playing `media`.
fn project_with(media: &str) -> (Project, Uuid) {
    let mut p = Project::new();
    p.prepare_for_engine(RATE);
    let t = p.add_track("Vox", Uuid::nil());
    let tc = p.time_conv();
    schema::add_clip(
        p.graph_mut(),
        t,
        &tc,
        &ClipSpec {
            name: "take".into(),
            length: 48000,
            media: media.into(),
            ..Default::default()
        },
    );
    (p, t)
}

fn info_in(folder: &Path) -> StateInfo {
    StateInfo {
        name: "Song".into(),
        path: Some(folder.to_path_buf()),
        kind: "folder".into(),
        media_dir: Some(folder.join("media")),
        peaks_dir: Some(folder.join("peaks")),
        ..Default::default()
    }
}

#[test]
fn a_state_opens_again_with_its_history_and_its_media_where_it_was() {
    let dir = TempDir::new("round");
    let folder = dir.0.join("Song.zproj");
    std::fs::create_dir_all(folder.join("media")).unwrap();
    std::fs::write(folder.join("media/a.wav"), b"RIFF").unwrap();
    let (p, t) = project_with("a.wav");
    let root = recovery::root_in(&dir.0);
    let entry = Entry::create(&root.join("e")).unwrap();
    entry
        .write(&info_in(&folder), &p.graph().snapshot(), RATE, 1000)
        .unwrap();
    assert!(
        recovery::recoverable(&root).is_empty(),
        "a running app's own work is not offered"
    );
    drop(entry);

    let states = recovery::recoverable(&root);
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].info, info_in(&folder));
    let mut q = Project::new();
    states[0].load(&mut q, &states[0].info).unwrap();
    assert_eq!(q.graph().fingerprint(), p.graph().fingerprint());
    assert!(q.missing_media().is_empty(), "{:?}", q.missing_media());
    assert!(q.graph().can_undo(), "its undo history too");
    while q.graph().can_undo() {
        q.undo();
    }
    assert!(q.graph().get_box(t).is_none(), "undone to the start");
}

#[test]
fn a_snapshot_is_what_the_graph_itself_writes() {
    let (p, _) = project_with("a.wav");
    let text =
        |v: &zonus_box::Value| zonus_box::json::to_string(v, zonus_box::json::Spacing::Compact);
    let s = p.graph().snapshot();
    assert_eq!(text(s.graph()), text(&p.graph().to_value()));
    assert_eq!(
        text(&s.history_to_value().unwrap()),
        text(&p.graph().history_to_value())
    );
    let mut fresh = Project::new();
    fresh.graph_mut().clear_history();
    assert!(fresh.graph().snapshot().history_to_value().is_none());
}

#[test]
fn an_entry_keeps_the_last_state_and_a_few_spaced_ones_before_it() {
    let dir = TempDir::new("spacing");
    let root = recovery::root_in(&dir.0);
    let (p, _) = project_with("a.wav");
    let entry = Entry::create(&root.join("e")).unwrap();
    // A state every minute for an hour.
    for m in 1..=60 {
        entry
            .write(&info_in(&dir.0), &p.graph().snapshot(), RATE, m * MINUTE)
            .unwrap();
    }
    drop(entry);
    let at: Vec<i64> = (recovery::recoverable(&root).iter())
        .map(|s| s.written_ms / MINUTE)
        .collect();
    assert_eq!(at.len(), 5, "{at:?}");
    assert_eq!(at[0], 60, "the last one always");
    assert!(
        at[1..].windows(2).all(|w| w[0] - w[1] >= 5),
        "spaced: {at:?}"
    );
}

#[test]
fn saving_a_recovered_state_leaves_the_later_ones() {
    let dir = TempDir::new("up-to");
    let root = recovery::root_in(&dir.0);
    let (p, _) = project_with("a.wav");
    let entry = Entry::create(&root.join("e")).unwrap();
    for m in [1, 10, 20] {
        entry
            .write(&info_in(&dir.0), &p.graph().snapshot(), RATE, m * MINUTE)
            .unwrap();
    }
    drop(entry);
    let states = recovery::recoverable(&root);
    recovery::remove_up_to(&states[1]);
    let left = recovery::recoverable(&root);
    assert_eq!(left, states[..1], "work the save does not hold stays");
    recovery::remove_up_to(&left[0]);
    assert!(!root.join("e").exists(), "nothing left: the entry goes");
}

#[test]
fn a_half_written_or_foreign_state_is_not_offered() {
    let dir = TempDir::new("half");
    let root = recovery::root_in(&dir.0);
    let (p, _) = project_with("a.wav");
    let entry = Entry::create(&root.join("e")).unwrap();
    entry
        .write(&info_in(&dir.0), &p.graph().snapshot(), RATE, MINUTE)
        .unwrap();
    // The app dies while the next one is put together.
    std::fs::create_dir_all(root.join("e/writing")).unwrap();
    std::fs::write(root.join("e/writing/project.json"), b"{\"gra").unwrap();
    std::fs::create_dir_all(root.join("e/000000000999999")).unwrap();
    std::fs::write(root.join("e/000000000999999/state.json"), b"{}").unwrap();
    drop(entry);
    let states = recovery::recoverable(&root);
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].written_ms, MINUTE);
}

#[test]
fn the_startup_cleanup_spares_the_audio_a_state_plays() {
    let dir = TempDir::new("cleanup");
    let root = recovery::root_in(&dir.0);
    // Named by fresh ids, beside whatever else is in the shared temp folder; everything else there
    // is spared too, so this test takes nothing from another.
    let (kept, orphan) = (Uuid::new_v4(), Uuid::new_v4());
    for id in [kept, orphan] {
        let media = scratch_media::dir_for(id).join("media");
        std::fs::create_dir_all(&media).unwrap();
        std::fs::write(media.join("rec.wav"), b"RIFF").unwrap();
    }
    let (p, _) = project_with("rec.wav");
    let entry = Entry::create(&root.join("e")).unwrap();
    let info = StateInfo {
        media_dir: Some(scratch_media::dir_for(kept).join("media")),
        peaks_dir: Some(scratch_media::dir_for(kept).join("peaks")),
        ..Default::default()
    };
    entry.write(&info, &p.graph().snapshot(), RATE, 1).unwrap();
    let mut keep = recovery::folders_in_use(&root, None);
    for parent in [bundle::working_dirs_root(), scratch_media::root()] {
        let others = std::fs::read_dir(parent).into_iter().flatten().flatten();
        keep.extend(others.map(|e| e.path()).filter(|p| {
            *p != scratch_media::dir_for(kept) && *p != scratch_media::dir_for(orphan)
        }));
    }
    bundle::cleanup_stale_working_dirs(&keep);
    assert!(
        scratch_media::dir_for(kept).join("media/rec.wav").is_file(),
        "the recording a crash left"
    );
    assert!(!scratch_media::dir_for(orphan).exists(), "an orphan goes");
    scratch_media::discard(kept);
}

#[test]
fn a_save_sweeps_no_media_while_a_state_needs_it() {
    let dir = TempDir::new("sweep");
    let folder = dir.0.join("p.zproj");
    std::fs::create_dir_all(folder.join("media")).unwrap();
    std::fs::write(folder.join("media/a.wav"), b"RIFF").unwrap();
    std::fs::write(folder.join("media/lost-take.wav"), b"RIFF").unwrap();
    let (mut p, _) = project_with("a.wav");
    p.set_media_folders(&folder.join("media"), &folder.join("peaks"));
    p.keep_unreferenced_media(true);
    bundle::save_folder(&mut p, RATE, &folder).unwrap();
    assert!(folder.join("media/lost-take.wav").is_file());
    p.keep_unreferenced_media(false);
    bundle::save_folder(&mut p, RATE, &folder).unwrap();
    assert!(!folder.join("media/lost-take.wav").exists());
    assert!(folder.join("media/a.wav").is_file());
}

/// A log that was refused named files this project no longer knows of.
#[test]
fn a_refused_history_costs_no_recording() {
    let dir = TempDir::new("refused");
    let folder = dir.0.join("p.zproj");
    std::fs::create_dir_all(folder.join("media")).unwrap();
    std::fs::write(folder.join("media/a.wav"), b"RIFF").unwrap();
    let (mut p, _) = project_with("a.wav");
    p.set_media_folders(&folder.join("media"), &folder.join("peaks"));
    bundle::save_folder(&mut p, RATE, &folder).unwrap();
    std::fs::write(folder.join("media/undone-take.wav"), b"RIFF").unwrap();
    let history = folder.join("project.history.json");

    std::fs::write(&history, "{ damaged").unwrap();
    let mut q = Project::new();
    bundle::load_folder(&mut q, &folder).unwrap();
    bundle::save_folder(&mut q, RATE, &folder).unwrap();
    bundle::save_folder(&mut q, RATE, &folder).unwrap();
    assert!(folder.join("media/undone-take.wav").is_file());

    // Without a history there is nothing that could still name it.
    let _ = std::fs::remove_file(&history);
    let mut r = Project::new();
    bundle::load_folder(&mut r, &folder).unwrap();
    bundle::save_folder(&mut r, RATE, &folder).unwrap();
    assert!(!folder.join("media/undone-take.wav").exists());
    assert!(folder.join("media/a.wav").is_file());
}

#[test]
fn a_document_too_deep_to_store_is_refused_before_any_file_changes() {
    let dir = TempDir::new("deep");
    let folder = dir.0.join("p.zproj");
    let (mut p, _) = project_with("a.wav");
    p.set_media_folders(&folder.join("media"), &folder.join("peaks"));
    bundle::save_folder(&mut p, RATE, &folder).unwrap();
    let before = std::fs::read(folder.join("project.json")).unwrap();
    let nested = |n: usize| (0..n).fold(Value::from(1), |v, _| vec![v].into());
    let root = p.root();

    p.graph_mut()
        .set(root, "deep", nested(zonus_box::json::MAX_DEPTH));
    let e = bundle::save_folder(&mut p, RATE, &folder).unwrap_err();
    assert!(matches!(e, bundle::BundleError::TooDeep), "{e}");
    assert_eq!(std::fs::read(folder.join("project.json")).unwrap(), before);

    // The deepest value the document takes is saved whole.
    p.graph_mut()
        .set(root, "deep", nested(zonus_box::json::MAX_DEPTH - 5));
    bundle::save_folder(&mut p, RATE, &folder).unwrap();
    let mut q = Project::new();
    bundle::load_folder(&mut q, &folder).unwrap();
    let kept = |p: &Project| p.graph().get_box(p.root()).unwrap().get("deep").clone();
    assert!(kept(&q) == kept(&p));
}
