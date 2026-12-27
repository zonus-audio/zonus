//! `oracle dump-graph`: an opened project as one JSON document, `{format, container, graph, history}`.
//! `graph` is the graph after the open, key order kept; `history` summarises the undo log (its
//! fingerprint, whether one was on disk and whether it loaded, transaction and op counts) and carries
//! the log itself.

use std::path::{Path, PathBuf};

use zonus_box::{Object, Value, json};
use zonus_model::bundle;
use zonus_model::project::Project;

/// The dump of an open project: `{format, container, graph, history}`. `manifest` is where its
/// history could be on disk, `None` for a project that never was (a script).
pub fn dump_of(
    project: &Project,
    container: &str,
    manifest: Option<&Path>,
    with_log: bool,
) -> Value {
    let g = project.graph();
    let log = g.history_to_value();
    let (undo_t, undo_ops) = count_ops(log.get("undo"));
    let (redo_t, redo_ops) = count_ops(log.get("redo"));
    let mut history = Object::new()
        .with("format", log.get("format").clone())
        .with("fingerprint", log.get("graphSha256").clone())
        .with("onDisk", manifest.is_some_and(history_on_disk))
        .with("loaded", g.can_undo() || g.can_redo())
        .with("undoTransactions", undo_t)
        .with("undoOps", undo_ops)
        .with("redoTransactions", redo_t)
        .with("redoOps", redo_ops);
    if with_log {
        history = history.with("log", log.clone());
    }
    Object::new()
        .with("format", "zonus-oracle-graph-1")
        .with("container", container)
        .with("graph", g.to_value())
        .with("history", history)
        .into()
}

/// The manifest of a project on disk, without opening it, for the rate it was saved at.
pub fn read_manifest(input: &Path) -> Value {
    let text = if input.is_dir() {
        std::fs::read_to_string(input.join("project.json")).ok()
    } else if input.extension().is_some_and(|e| e == "zonus") {
        std::fs::File::open(input).ok().and_then(|f| {
            let mut zip = zip::ZipArchive::new(f).ok()?;
            let mut entry = zip.by_name("project.json").ok()?;
            let mut s = String::new();
            std::io::Read::read_to_string(&mut entry, &mut s).ok()?;
            Some(s)
        })
    } else {
        std::fs::read_to_string(input).ok()
    };
    text.map(|t| json::parse_or_void(&t)).unwrap_or_default()
}

/// The rate to open at: `ZONUS_RENDER_RATE`, else the rate the save
/// wrote, else the project's own declaration, else 48 kHz.
pub fn rate_for(manifest: &Value) -> f64 {
    if let Some(r) = std::env::var("ZONUS_RENDER_RATE")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|r| *r > 0.0)
    {
        return r;
    }
    let saved = manifest.get("sampleRate").to_double();
    if saved > 0.0 {
        return saved;
    }
    manifest
        .get("graph")
        .get("boxes")
        .as_array()
        .unwrap_or(&[])
        .iter()
        .filter(|b| b.get("type").to_text() == "Root")
        .map(|b| b.get("props").get("sampleRate").to_double())
        .find(|r| *r > 0.0)
        .unwrap_or(48000.0)
}

fn history_on_disk(manifest: &Path) -> bool {
    bundle::history_file_for(manifest).is_file()
        || std::fs::read_to_string(manifest)
            .is_ok_and(|t| json::parse_or_void(&t).has_property("history"))
}

fn count_ops(stack: &Value) -> (i32, i32) {
    let list = stack.as_array().unwrap_or(&[]);
    let ops = list
        .iter()
        .map(|t| t.as_array().map_or(0, <[Value]>::len))
        .sum::<usize>();
    (list.len() as i32, ops as i32)
}

/// Opens `input` (a `.zproj` folder or a `.zonus` archive) and builds the dump.
pub fn dump_graph(input: &Path, with_log: bool) -> Result<Value, String> {
    let mut project = crate::session::oracle_project();
    let (container, manifest, working): (&str, PathBuf, Option<PathBuf>) = if input.is_dir() {
        bundle::load_folder(&mut project, input).map_err(|e| e.to_string())?;
        ("folder", bundle::manifest_file_for(input), None)
    } else {
        let dir = bundle::load_archive(&mut project, input).map_err(|e| e.to_string())?;
        ("archive", bundle::manifest_file_for(&dir), Some(dir))
    };

    let dump = dump_of(&project, container, Some(&manifest), with_log);
    if let Some(dir) = working {
        let _ = std::fs::remove_dir_all(dir);
    }
    Ok(dump)
}

/// The dump as text, with a final newline.
pub fn canonical_text(dump: &Value) -> String {
    json::to_string(dump, json::Spacing::Pretty) + "\n"
}

/// Opens `input` and saves it as `output`: a `.zonus` archive by its extension, else a folder
/// bundle.
pub fn resave(input: &str, output: &str) -> Result<bool, String> {
    let input = Path::new(input);
    let output = Path::new(output);
    let rate = rate_for(&read_manifest(input));
    let mut project = crate::session::oracle_project();
    let working = bundle::load_any(&mut project, input).map_err(|e| e.to_string())?;
    let saved = match output.extension().and_then(|e| e.to_str()) {
        Some("zonus") => {
            let dir = bundle::create_temp_working_dir().map_err(|e| e.to_string())?;
            let r = bundle::save_archive(&mut project, rate, output, &dir);
            let _ = std::fs::remove_dir_all(dir);
            r
        }
        _ => bundle::save_folder(&mut project, rate, output),
    };
    if let Some(dir) = working {
        let _ = std::fs::remove_dir_all(dir);
    }
    saved.map_err(|e| e.to_string())?;
    println!(
        "resave {} -> {} at {rate} Hz",
        input.display(),
        output.display()
    );
    Ok(true)
}

pub fn dump_to_file(input: &str, out: &str) -> Result<bool, String> {
    let full = std::env::var("ZONUS_DUMP_HISTORY").is_ok_and(|v| v == "full");
    let dump = dump_graph(Path::new(input), full)?;
    std::fs::write(out, canonical_text(&dump)).map_err(|e| format!("{out}: {e}"))?;
    println!(
        "dump-graph {input} -> {out}: {} boxes, fingerprint {}",
        dump.get("graph")
            .get("boxes")
            .as_array()
            .map_or(0, <[Value]>::len),
        dump.get("history").get("fingerprint").to_text()
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every project of the corpus, as a folder and as an archive, opens into the document recorded
    /// for it (`recorded/graphs/`): every box and value, types and key order included. The undo logs
    /// beside them are of an older format and must be ignored.
    #[test]
    fn every_project_opens_into_the_recorded_document() {
        let Some(corpus) = crate::session::oracle_root() else {
            println!("SKIPPED: no oracle corpus");
            return;
        };
        crate::render::require_device_bundle();
        let _one_main_thread =
            (crate::render::BUNDLE_LOCK.lock()).unwrap_or_else(|e| e.into_inner());
        let mut inputs: Vec<(String, PathBuf)> = crate::recorded::projects(&corpus)
            .into_iter()
            .map(|(folder, name)| {
                let file = corpus.join(&folder).join(format!("{name}.zproj"));
                (format!("{folder}/{name}"), file)
            })
            .collect();
        for e in std::fs::read_dir(corpus.join("2026-10-19-variants")).unwrap() {
            let file = e.unwrap().path();
            if file.extension().is_some_and(|x| x == "zonus") {
                let name = file.file_stem().unwrap().to_string_lossy().into_owned();
                inputs.push((format!("2026-10-19-variants/{name}"), file));
            }
        }
        let mut failures = Vec::new();
        for (name, input) in &inputs {
            let dump = match dump_graph(input, true) {
                Ok(d) => d,
                Err(e) => {
                    failures.push(format!("{name}: {e}"));
                    continue;
                }
            };
            let loaded = dump.get("history").get("loaded").to_bool();
            assert!(!loaded, "{name}: a history of an older format is ignored");
            let graph = dump.get("graph");
            failures.extend(crate::recorded::difference(&corpus, "graphs", name, graph));
        }
        assert!(inputs.len() > 70, "the corpus is not complete");
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
