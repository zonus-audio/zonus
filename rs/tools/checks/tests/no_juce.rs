//! JUCE is gone from this repository, and no code or comment leans on it
//! again: a comment explains our own rule, not what another library did. This scans the code of the
//! app and the devices, and the documents that describe the present, and names every mention.
//!
//! The progress logs, the plans and the design documents of the C++ app are history: they name what
//! the app was built on, and are not scanned.

use std::path::{Path, PathBuf};

/// The word looked for, in any case. Spelled in two halves so that this file does not hold it but
/// where it names what it is for.
const WORD: &str = concat!("ju", "ce");

/// The code, from the repository's root.
const CODE: &[&str] = &[
    "rs/crates",
    "rs/tools",
    "rs/scripts",
    "rs/gui-tests",
    "devices/crates",
    "devices/scripts",
];

/// The documents about the present.
const DOCUMENTS: &[&str] = &[
    "README.md",
    "CONTRIBUTING.md",
    "SECURITY.md",
    "rs/README.md",
    "devices/README.md",
    "docs/ARCHITECTURE.md",
    "docs/project-format.md",
    "docs/source-archive-build.md",
];

/// What may name it: (file, mentions). A fact about a third-party plug-in made with it is the one
/// reason to add a line; a count that is too high fails too.
const ALLOWLIST: &[(&str, usize)] = &[("rs/tools/checks/tests/no_juce.rs", 3)];

const EXTENSIONS: &[&str] = &["rs", "toml", "sh", "py", "md", "json", "wgsl", "yml"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            if name != "target" && !name.starts_with('.') {
                files(&path, out);
            }
        } else if path
            .extension()
            .is_some_and(|e| EXTENSIONS.iter().any(|x| e == *x))
        {
            out.push(path);
        }
    }
}

#[test]
fn nothing_mentions_juce() {
    let root = root();
    let mut all: Vec<PathBuf> = DOCUMENTS.iter().map(|d| root.join(d)).collect();
    for dir in CODE {
        let before = all.len();
        files(&root.join(dir), &mut all);
        // The source archive leaves the tests over the real app out.
        let found = all.len() > before || !root.join(dir).exists();
        assert!(found, "{dir} holds nothing to scan");
    }

    let mut wrong = Vec::new();
    for path in all {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue; // a document the source archive leaves out
        };
        let name = path.strip_prefix(&root).unwrap_or(&path);
        let name = name.to_string_lossy().replace('\\', "/");
        let lines: Vec<usize> = (text.lines().enumerate())
            .filter(|(_, l)| l.to_lowercase().contains(WORD))
            .map(|(i, _)| i + 1)
            .collect();
        let allowed = (ALLOWLIST.iter())
            .find(|(f, _)| *f == name)
            .map_or(0, |(_, n)| *n);
        if lines.len() != allowed {
            wrong.push(format!("{name}: lines {lines:?}, {allowed} allowed"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
