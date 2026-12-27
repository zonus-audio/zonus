//! Bundle I/O at the document level: the undo history survives closing, in its own file beside the
//! manifest; what the file holds; which files are refused and in what words; and a position three
//! hours in names its own sample.

use std::path::{Path, PathBuf};

use zonus_box::{Uuid, Value, json};
use zonus_model::boxtime;
use zonus_model::bundle::{self, BundleError, FORMAT_VERSION};
use zonus_model::project::Project;
use zonus_model::schema::{self, ClipSpec, key, types};

const SAVE_RATE: f64 = 48000.0;

/// A sample count at 48 kHz that does NOT land on a whole 44.1 kHz sample (only multiples of 160
/// do), so the rounding rule is exercised.
fn off_grid(n: i64) -> i64 {
    if n % 160 == 0 { n + 1 } else { n }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("zonus-rs-{tag}-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read_json(p: &Path) -> Value {
    json::parse(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn write_json(p: &Path, v: &Value) {
    std::fs::write(p, json::to_string(v, json::Spacing::Pretty)).unwrap();
}

fn project_at(rate: f64) -> Project {
    let mut p = Project::new();
    p.prepare_for_engine(rate);
    p
}

fn add_track(p: &mut Project, name: &str) -> Uuid {
    let root = p.root();
    schema::add_track(p.graph_mut(), root, name, Uuid::nil())
}

fn add_clip(p: &mut Project, track: Uuid, start: i64, length: i64) -> Uuid {
    let tc = p.time_conv();
    schema::add_clip(
        p.graph_mut(),
        track,
        &tc,
        &ClipSpec {
            name: "c".into(),
            start,
            length,
            ..ClipSpec::default()
        },
    )
}

fn only_clip(p: &Project) -> Option<Uuid> {
    let clips: Vec<Uuid> = p
        .graph()
        .boxes_of_type(types::AUDIO_CLIP)
        .map(|b| b.id())
        .collect();
    (clips.len() == 1).then(|| clips[0])
}

#[test]
fn the_undo_history_survives_closing_the_project() {
    let dir = TempDir::new("history");
    let folder = dir.path().join("p.zproj");
    let track;
    {
        let mut p = project_at(SAVE_RATE);
        track = add_track(&mut p, "Drums");
        p.graph_mut().set(track, key::NAME, "Drums 1");
        p.graph_mut().set(track, key::NAME, "Drums 2");
        p.graph_mut().set(track, key::GAIN, 0.25);
        assert!(p.graph().can_undo());
        bundle::save_folder(&mut p, SAVE_RATE, &folder).expect("the project saves");
    }

    let mut p2 = Project::new();
    bundle::load_folder(&mut p2, &folder).expect("and loads back");
    // THE claim, and the test that catches the quiet failure mode: anything in the load path that
    // edits a box after the graph is restored makes the fingerprint stop matching.
    assert!(p2.graph().can_undo(), "and the history came with it");
    let g = p2.graph_mut();
    assert_eq!(g.get_box(track).unwrap().get(key::GAIN).to_double(), 0.25);
    g.undo();
    assert_eq!(
        g.get_box(track).unwrap().get(key::GAIN).to_double(),
        1.0,
        "one undo takes back the gain"
    );
    g.undo();
    assert_eq!(
        g.get_box(track).unwrap().get(key::NAME).to_text(),
        "Drums 1",
        "the next the rename"
    );
    g.redo();
    assert_eq!(
        g.get_box(track).unwrap().get(key::NAME).to_text(),
        "Drums 2",
        "redo works too"
    );

    // A file edited behind our back keeps its data and loses its history.
    let manifest = folder.join("project.json");
    let text = std::fs::read_to_string(&manifest)
        .unwrap()
        .replace("\"Drums 2\"", "\"Tampered\"");
    std::fs::write(&manifest, text).unwrap();
    let mut p3 = Project::new();
    bundle::load_folder(&mut p3, &folder).expect("it still opens");
    assert_eq!(
        p3.graph().get_box(track).unwrap().get(key::NAME).to_text(),
        "Tampered"
    );
    assert!(
        !p3.graph().can_undo(),
        "but with NO history: the log no longer describes this document"
    );
}

#[test]
fn the_history_has_its_own_file_beside_the_manifest() {
    let dir = TempDir::new("sidecar");
    let folder = dir.path().join("p.zproj");
    let mut p = project_at(SAVE_RATE);
    let t = add_track(&mut p, "A");
    p.graph_mut().set(t, key::NAME, "renamed once");
    p.graph_mut().set(t, key::NAME, "renamed twice");
    bundle::save_folder(&mut p, SAVE_RATE, &folder).unwrap();

    let manifest = folder.join("project.json");
    let sidecar = folder.join("project.history.json");
    assert!(
        manifest.is_file() && sidecar.is_file(),
        "two files, not one"
    );
    assert!(
        !read_json(&manifest).has_property("history"),
        "the manifest does not carry the log"
    );

    let mut q = Project::new();
    bundle::load_folder(&mut q, &folder).unwrap();
    q.graph_mut().undo();
    assert_eq!(
        q.graph().get_box(t).unwrap().get(key::NAME).to_text(),
        "renamed once"
    );

    // The sidecar exists exactly when there is a history.
    let mut fresh = project_at(SAVE_RATE);
    let has = fresh.graph().can_undo() || fresh.graph().can_redo();
    bundle::save_folder(&mut fresh, SAVE_RATE, &folder).unwrap();
    assert_eq!(
        sidecar.is_file(),
        has,
        "history={has}, file={}",
        sidecar.is_file()
    );
    while fresh.graph().can_undo() {
        fresh.graph_mut().undo();
    }
    while fresh.graph().can_redo() {
        fresh.graph_mut().redo();
    }
    while fresh.graph().can_undo() {
        fresh.graph_mut().undo();
    }
    bundle::save_folder(&mut fresh, SAVE_RATE, &folder).unwrap();
}

#[test]
fn the_file_holds_seconds_and_a_same_rate_round_trip_is_exact() {
    let dir = TempDir::new("on-disk");
    let folder = dir.path().join("p.zproj");
    let (start_at, len_of) = (off_grid(81600), off_grid(96000));
    let mut p = project_at(SAVE_RATE);
    let t = add_track(&mut p, "A");
    add_clip(&mut p, t, start_at, len_of);
    bundle::save_folder(&mut p, SAVE_RATE, &folder).unwrap();

    let manifest = read_json(&folder.join("project.json"));
    assert_eq!(
        manifest.get("formatVersion").to_int(),
        FORMAT_VERSION,
        "the file says which format it is"
    );
    let names: Vec<&str> = manifest
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(
        names,
        [
            "format",
            "formatVersion",
            "writtenBy",
            "sampleRate",
            "graph"
        ]
    );
    assert_eq!(manifest.get("format").as_str(), Some("zonus-project"));
    let clip = manifest
        .get("graph")
        .get("boxes")
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b.get("type").as_str() == Some(types::AUDIO_CLIP))
        .expect("the clip is in the file")
        .get("props");
    let start_sec = clip.get(key::START_SEC).to_double();
    assert!(
        (start_sec - start_at as f64 / SAVE_RATE).abs() < 1e-9,
        "the number is the moment: {start_sec}"
    );

    let mut q = project_at(SAVE_RATE);
    bundle::load_folder(&mut q, &folder).unwrap();
    let tc = q.time_conv();
    let b = q
        .graph()
        .get_box(only_clip(&q).expect("the clip comes back"))
        .unwrap();
    assert_eq!(
        (boxtime::start(b, &tc), boxtime::length(b, &tc)),
        (start_at, len_of),
        "a round trip at one rate is EXACT"
    );
}

/// `folder`'s manifest with its head replaced by `head` (a JSON object), the graph kept.
fn with_head(folder: &Path, head: &str) {
    let manifest = folder.join("project.json");
    let graph = read_json(&manifest).get("graph").clone();
    let head = json::parse(head).unwrap();
    write_json(
        &manifest,
        &head
            .as_object()
            .unwrap()
            .clone()
            .with("graph", graph)
            .into(),
    );
}

#[test]
fn an_older_project_is_refused_with_the_name_of_the_last_version_that_opens_it() {
    let dir = TempDir::new("older");
    let folder = dir.path().join("p.zproj");
    let mut p = project_at(SAVE_RATE);
    add_track(&mut p, "A");
    bundle::save_folder(&mut p, SAVE_RATE, &folder).unwrap();
    for head in [
        r#"{"format": "zonus-project-1"}"#,
        r#"{"format": "zonus-project-2", "formatVersion": 2}"#,
        r#"{"format": "zonus-project-2", "formatVersion": 3}"#,
        // Not its name before version 4, nor the number it has since.
        r#"{"format": "zonus-project-2", "formatVersion": 4}"#,
        r#"{"format": "zonus-project", "formatVersion": 3}"#,
    ] {
        with_head(&folder, head);
        let mut into = Project::new();
        let before = into.graph().to_value();
        let err = bundle::load_folder(&mut into, &folder).unwrap_err();
        assert!(
            matches!(err, BundleError::OlderFormat { .. }),
            "{head}: {err:?}"
        );
        let said = err.to_string();
        assert!(said.contains(bundle::LAST_READER_OF_OLDER), "{said}");
        assert!(
            into.graph().to_value() == before,
            "{head}: nothing is loaded"
        );
    }
    with_head(
        &folder,
        r#"{"format": "something-else", "formatVersion": 4}"#,
    );
    let err = bundle::load_folder(&mut Project::new(), &folder).unwrap_err();
    assert!(matches!(err, BundleError::BadJson), "{err:?}");

    let daw = dir.path().join("old.daw");
    std::fs::write(&daw, "{}").unwrap();
    let err = bundle::load_any(&mut Project::new(), &daw).unwrap_err();
    assert!(matches!(err, BundleError::OlderFormat { file: None }));
    let other = dir.path().join("notes.txt");
    std::fs::write(&other, "{}").unwrap();
    let err = bundle::load_any(&mut Project::new(), &other).unwrap_err();
    assert!(matches!(err, BundleError::NotAProject(_)), "{err:?}");
}

#[test]
fn a_file_from_a_newer_version_is_refused() {
    let dir = TempDir::new("future");
    let folder = dir.path().join("p.zproj");
    let mut p = project_at(SAVE_RATE);
    add_track(&mut p, "A");
    bundle::save_folder(&mut p, SAVE_RATE, &folder).unwrap();
    let manifest = folder.join("project.json");
    let root = read_json(&manifest)
        .as_object()
        .unwrap()
        .clone()
        .with("formatVersion", 99);
    write_json(&manifest, &root.into());
    let err = bundle::load_folder(&mut Project::new(), &folder).unwrap_err();
    println!("refused: {err}");
    assert!(
        err.to_string().contains("format 99"),
        "the message names the numbers: {err}"
    );
}

#[test]
fn a_position_three_hours_in_names_its_own_sample() {
    let dir = TempDir::new("precision");
    let folder = dir.path().join("p.zproj");
    let three_hours = (3.0 * 3600.0 * SAVE_RATE) as i64 + 1; // 518 400 001
    let mut p = project_at(SAVE_RATE);
    let t = add_track(&mut p, "A");
    add_clip(&mut p, t, three_hours, 4800);
    bundle::save_folder(&mut p, SAVE_RATE, &folder).unwrap();
    let mut q = project_at(SAVE_RATE);
    bundle::load_folder(&mut q, &folder).unwrap();
    let tc = q.time_conv();
    let got = boxtime::start(q.graph().get_box(only_clip(&q).unwrap()).unwrap(), &tc);
    assert_eq!(
        got, three_hours,
        "the clip comes back on the SAME SAMPLE three hours in"
    );
}

#[test]
fn an_archive_round_trips_and_leaves_the_render_cache_out() {
    let dir = TempDir::new("archive");
    let archive = dir.path().join("p.zonus");
    let work = bundle::create_temp_working_dir().unwrap();
    let mut p = project_at(SAVE_RATE);
    let t = add_track(&mut p, "A");
    std::fs::create_dir_all(work.join("renders")).unwrap();
    std::fs::write(work.join("renders/x.wav"), b"cache").unwrap();
    bundle::save_archive(&mut p, SAVE_RATE, &archive, &work).expect("the archive saves");
    let mut q = Project::new();
    let opened = bundle::load_archive(&mut q, &archive).expect("and opens");
    assert!(q.graph().get_box(t).is_some(), "with its track");
    assert!(q.graph().can_undo(), "and its history");
    assert!(
        !opened.join("renders/x.wav").exists(),
        "the render cache is not archived"
    );
    // Unpacked where this app's startup sweep looks, never into C++'s folder, which C++ clears
    // wholesale as it starts (`bundle::app_temp_dir`).
    let cpp = std::env::temp_dir().join("Zonus").join("OpenProjects");
    assert!(
        opened.starts_with(bundle::working_dirs_root()) && !opened.starts_with(&cpp),
        "unpacked into {}",
        opened.display()
    );
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&opened);
}

#[test]
fn a_save_sweeps_unreferenced_media_unless_the_project_is_incomplete() {
    let dir = TempDir::new("sweep");
    let folder = dir.path().join("p.zproj");
    let media = folder.join("media");
    let mut p = project_at(SAVE_RATE);
    let t = add_track(&mut p, "A");
    let tc = p.time_conv();
    schema::add_clip(
        p.graph_mut(),
        t,
        &tc,
        &ClipSpec {
            media: "kept.wav".into(),
            length: 10,
            ..ClipSpec::default()
        },
    );
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("kept.wav"), b"RIFF").unwrap();
    std::fs::write(media.join("stale.wav"), b"RIFF").unwrap();
    bundle::save_folder(&mut p, SAVE_RATE, &folder).unwrap();
    assert!(
        media.join("kept.wav").is_file(),
        "what the graph names is kept"
    );
    assert!(
        !media.join("stale.wav").exists(),
        "what nothing names is swept"
    );

    // A clip whose media is missing everywhere makes the project incomplete: nothing is swept.
    schema::add_clip(
        p.graph_mut(),
        t,
        &tc,
        &ClipSpec {
            media: "gone.wav".into(),
            length: 10,
            ..ClipSpec::default()
        },
    );
    std::fs::write(media.join("stale.wav"), b"RIFF").unwrap();
    let mut q = Project::new();
    bundle::save_folder(&mut p, SAVE_RATE, &folder).unwrap();
    bundle::load_folder(&mut q, &folder).unwrap();
    assert_eq!(
        q.missing_media(),
        ["gone.wav"],
        "the load says what it could not find"
    );
    std::fs::write(media.join("stale.wav"), b"RIFF").unwrap();
    bundle::save_folder(&mut q, SAVE_RATE, &folder).unwrap();
    assert!(
        media.join("stale.wav").is_file(),
        "an incomplete project sweeps nothing"
    );
}

#[test]
fn any_kind_of_project_opens_by_what_it_is() {
    let dir = TempDir::new("any");
    let mut p = project_at(SAVE_RATE);
    let t = add_track(&mut p, "A");
    let folder = dir.path().join("p.zproj");
    let archive = dir.path().join("p.zonus");
    let work = bundle::create_temp_working_dir().unwrap();
    bundle::save_folder(&mut p, SAVE_RATE, &folder).unwrap();
    bundle::save_archive(&mut p, SAVE_RATE, &archive, &work).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    for path in [&folder, &archive] {
        let mut q = Project::new();
        let working =
            bundle::load_any(&mut q, path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(
            q.graph().get_box(t).is_some(),
            "{}: has its track",
            path.display()
        );
        assert_eq!(
            working.is_some(),
            path == &archive,
            "{}: only an archive unpacks into a working folder",
            path.display()
        );
        if let Some(w) = working {
            let _ = std::fs::remove_dir_all(w);
        }
    }
    let mut q = Project::new();
    let missing = bundle::load_any(&mut q, &dir.path().join("none.zonus"));
    assert!(
        missing.is_err(),
        "a missing archive is an error: {missing:?}"
    );
}
