//! `oracle run-script`: named operations from a JSON script on a fresh `zonus_model::Project`, dumped
//! the way `dump-graph` dumps an opened project (container "script").

use std::collections::BTreeMap;
use std::path::Path;

use crate::session;

use zonus_box::{Uuid, Value, json, uuid_from_str};
use zonus_model::project::{Project, SendChannels};
use zonus_model::timeline::TimeSignature;

mod ops_automation;
mod ops_click;
mod ops_clipboard;
mod ops_clips;
mod ops_comps;
mod ops_fx;
mod ops_layouts;
mod ops_midi;
mod ops_midi_files;
mod ops_presets;
mod ops_routing;
mod ops_templates;
mod ops_time;
mod ops_tracks;

struct Runner {
    p: Project,
    names: BTreeMap<String, Uuid>,
}

fn num(op: &Value, k: &str) -> f64 {
    op.get(k).to_double()
}

fn channels(op: &Value) -> SendChannels {
    SendChannels {
        src_first: int(op, "srcChannel"),
        src_count: int(op, "srcCount"),
        dst_first: int(op, "dstChannel"),
    }
}

fn sig(op: &Value) -> TimeSignature {
    TimeSignature {
        numerator: int(op, "num"),
        denominator: int(op, "den"),
    }
}

fn int(op: &Value, k: &str) -> i32 {
    op.get(k).to_int()
}

fn i64_(op: &Value, k: &str) -> i64 {
    op.get(k).to_int64()
}

fn flag(op: &Value, k: &str) -> bool {
    op.get(k).to_bool()
}

fn text(op: &Value, k: &str) -> String {
    op.get(k).to_text()
}

/// "ram_" and twelve hex digits, the name of a buffer held in RAM.
fn ram_media_name() -> String {
    format!("ram_{}.wav", &Uuid::new_v4().simple().to_string()[..12])
}

impl Runner {
    fn resolve(&self, s: &str) -> Result<Uuid, String> {
        if let Some(name) = s.strip_prefix('$') {
            return self
                .names
                .get(name)
                .copied()
                .ok_or_else(|| format!("unknown name {s}"));
        }
        Ok(if s.is_empty() {
            Uuid::nil()
        } else {
            uuid_from_str(s)
        })
    }

    fn box_arg(&self, op: &Value, k: &str) -> Result<Uuid, String> {
        self.resolve(&text(op, k))
    }

    fn box_list(&self, op: &Value, k: &str) -> Result<Vec<Uuid>, String> {
        op.get(k)
            .as_array()
            .unwrap_or(&[])
            .iter()
            .map(|v| self.resolve(&v.to_text()))
            .collect()
    }

    /// A track argument: its box, which must be one of the project's tracks
    fn track(&self, op: &Value, k: &str) -> Result<Uuid, String> {
        let t = self.box_arg(op, k)?;
        if self.p.tracks().contains(&t) {
            Ok(t)
        } else {
            Err(format!("no track for {k}"))
        }
    }

    fn tracks(&self, op: &Value, k: &str) -> Result<Vec<Uuid>, String> {
        Ok(self
            .box_list(op, k)?
            .into_iter()
            .filter(|t| self.p.tracks().contains(t))
            .collect())
    }

    fn bind(&mut self, op: &Value, id: Uuid) {
        if op.has_property("as") {
            self.names.insert(text(op, "as"), id);
        }
    }

    fn run(&mut self, op: &Value) -> Result<(), String> {
        let name = text(op, "op");
        let mine = self.run_tracks(&name, op)?
            || self.run_clips(&name, op)?
            || self.run_comps(&name, op)?
            || self.run_time(&name, op)?
            || self.run_routing(&name, op)?
            || self.run_fx(&name, op)?
            || self.run_automation(&name, op)?
            || self.run_midi(&name, op)?
            || self.run_clipboard(&name, op)?
            || self.run_templates(&name, op)?
            || self.run_presets(&name, op)?
            || self.run_layouts(&name, op)?
            || self.run_click(&name, op)?
            || self.run_midi_files(&name, op)?;
        if !mine {
            self.run_graph(&name, op)?;
        }
        self.p.take_notifications();
        Ok(())
    }

    /// The graph itself: a raw `set`, undo and redo.
    fn run_graph(&mut self, name: &str, op: &Value) -> Result<(), String> {
        match name {
            // --- the graph itself ---
            "set" => {
                let b = if text(op, "box") == "root" {
                    self.p.root()
                } else {
                    self.box_arg(op, "box")?
                };
                if !self.p.graph().contains(b) {
                    return Err("set: no box".into());
                }
                self.p
                    .graph_mut()
                    .set(b, &text(op, "key"), op.get("value").clone());
            }
            "undo" => self.p.undo(),
            "redo" => self.p.redo(),
            other => return Err(format!("unknown op \"{other}\"")),
        }
        Ok(())
    }
}

/// Runs a script on a fresh project and returns the project.
pub fn run_script(script: &Path) -> Result<Project, String> {
    let text = std::fs::read_to_string(script).map_err(|e| format!("{}: {e}", script.display()))?;
    let doc = json::parse(&text).map_err(|e| format!("{}: {e}", script.display()))?;
    let ops = doc
        .get("ops")
        .as_array()
        .ok_or_else(|| format!("{}: no \"ops\" array", script.display()))?;
    let mut r = Runner {
        p: session::oracle_project(),
        names: BTreeMap::new(),
    };
    for (i, op) in ops.iter().enumerate() {
        r.run(op)
            .map_err(|e| format!("op {i} ({}): {e}", text_of(op)))?;
    }
    Ok(r.p)
}

fn text_of(op: &Value) -> String {
    op.get("op").to_text()
}

pub fn run_to_file(script: &str, out: &str) -> Result<bool, String> {
    let p = run_script(Path::new(script))?;
    let full = std::env::var("ZONUS_DUMP_HISTORY").is_ok_and(|v| v == "full");
    let dump = crate::dump::dump_of(&p, "script", None, full);
    std::fs::write(out, crate::dump::canonical_text(&dump)).map_err(|e| format!("{out}: {e}"))?;
    println!("run-script {script} -> {out}");
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every script in `scripts/` leaves the document and the undo log recorded for it
    /// (`recorded/scripts/`), up to the random ids.
    #[test]
    fn every_script_leaves_the_recorded_document() {
        let Some(corpus) = session::oracle_root() else {
            println!("SKIPPED: no oracle corpus");
            return;
        };
        crate::render::require_device_bundle();
        let _one_main_thread =
            (crate::render::BUNDLE_LOCK.lock()).unwrap_or_else(|e| e.into_inner());
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
        let mut failures = Vec::new();
        for entry in std::fs::read_dir(folder).unwrap() {
            let script = entry.unwrap().path();
            let name = script.file_stem().unwrap().to_string_lossy().into_owned();
            let project = run_script(&script).unwrap_or_else(|e| panic!("{name}: {e}"));
            let dump = crate::dump::dump_of(&project, "script", None, true);
            let ours = crate::canonical::canonicalize(&dump);
            failures.extend(crate::recorded::difference(
                &corpus, "scripts", &name, &ours,
            ));
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
