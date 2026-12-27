//! The resave half of the P1 step 3 oracle: every corpus project, opened here and saved into a new
//! folder (a Save As), holds the same document as the file it came from, value for value, types and
//! order included; carries its media and peak sidecars across; saves the same bytes again; and keeps
//! a history of what is done to it from then on. The corpus's own histories are of an older format
//! and are ignored. (The open half is `oracle`'s `every_dump_equals_the_cpp_one`.)

use std::path::{Path, PathBuf};

use zonus_box::{Uuid, Value, json};
use zonus_model::bundle;
use zonus_model::project::Project;

fn corpus_dir() -> Option<PathBuf> {
    let dir = match std::env::var_os("ZONUS_ORACLE_CORPUS") {
        Some(d) => PathBuf::from(d),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .map(|d| d.join("zonus-oracle-corpus-4/2026-10-19"))
            .find(|d| d.is_dir())?,
    };
    dir.is_dir().then_some(dir)
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn every_corpus_project_resaves_the_same_document() {
    let Some(corpus) = corpus_dir() else {
        println!("SKIPPED: no oracle corpus (set ZONUS_ORACLE_CORPUS)");
        return;
    };
    let scratch = std::env::temp_dir().join(format!("zonus-rs-resave-{}", Uuid::new_v4().simple()));
    let mut failures = Vec::new();
    let mut projects: Vec<PathBuf> = std::fs::read_dir(&corpus)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "zproj"))
        .collect();
    projects.sort();
    for src in &projects {
        let name = src.file_name().unwrap().to_string_lossy().into_owned();
        let manifest =
            json::parse(&std::fs::read_to_string(src.join("project.json")).unwrap()).unwrap();
        let rate = manifest.get("sampleRate").to_double();

        let mut p = Project::new();
        bundle::load_folder(&mut p, src).unwrap();
        let dest = scratch.join(&name);
        bundle::save_folder(&mut p, rate, &dest).unwrap();

        assert!(!p.graph().can_undo(), "{name}: an older history is ignored");
        let read = |dir: &Path, file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
        let document = |v: &Value| Value::from(v.as_object().unwrap().clone().without("writtenBy"));
        let written = read(&dest, "project.json");
        let manifest_same = document(&manifest) == document(&json::parse(&written).unwrap());
        let media_same = names_in(&src.join("media")) == names_in(&dest.join("media"));
        let peaks_same = names_in(&src.join("peaks")) == names_in(&dest.join("peaks"));

        let track = p.graph().boxes_of_type("Track").next().unwrap().id();
        p.graph_mut().set(track, "name", "Renamed");
        bundle::save_folder(&mut p, rate, &dest).unwrap();
        let mut q = Project::new();
        bundle::load_folder(&mut q, &dest).unwrap();
        let reopened = q.graph().can_undo() && q.graph().fingerprint() == p.graph().fingerprint();
        q.graph_mut().undo();
        bundle::save_folder(&mut q, rate, &dest).unwrap();
        let same_again = read(&dest, "project.json") == written;
        println!(
            "{name:24} project.json {manifest_same}, media {media_same} ({} files), peaks {peaks_same}, reopens with history {reopened}, undone to the same bytes {same_again}",
            names_in(&dest.join("media")).len()
        );
        if !(manifest_same && media_same && peaks_same && reopened && same_again) {
            failures.push(name);
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    assert!(failures.is_empty(), "differ: {failures:?}");
}
