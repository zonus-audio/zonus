//! No key or modifier literal outside the key layer: a key a view handles is an action of its context, a modifier a gesture reads is a role, and both
//! come from the keymap. This scans `crates/*/src` for key and modifier literals and fails naming
//! each site that is neither the key layer nor on the allowlist.
//!
//! The allowlist holds the sites not converted yet, with their count; it may only shrink. A file
//! with fewer sites than it lists fails too, so the list is cut as the code is converted.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What a key or modifier literal looks like.
const PATTERNS: &[&str] = &[
    "KeyPress::new(",
    "Key::Char(",
    "NamedKey::",
    "Mods::",
    ".modifiers.shift",
    ".modifiers.alt",
    ".modifiers.ctrl",
    ".modifiers.meta",
    ".modifiers.command()",
    "modifiers().shift",
    "modifiers().alt",
    "modifiers().ctrl",
    "modifiers().meta",
    "modifiers().command()",
];

/// The key layer, where the literals belong: the keys and the keymap, the role resolver, and the
/// conversion from the toolkit's events.
const KEY_LAYER: &[&str] = &[
    "crates/zonus-app-core/src/keys.rs",
    "crates/zonus-app-core/src/key_text.rs",
    "crates/zonus-app-core/src/keymap.rs",
    "crates/zonus-app-core/src/keymap_defaults.rs",
    "crates/zonus-app-core/src/gestures.rs",
    "crates/zonus-app-ui/src/convert.rs",
];

/// The sites not converted yet: (file, sites), by the lane whose views they are; each lane
/// converts its own. Only ever cut.
const ALLOWLIST: &[(&str, usize)] = &[
    // Lane A: Return in a popup's field applies it, the `dialog` context's, with the toolkit's keys.
    ("crates/zonus-app-ui/src/fill_click_popup.rs", 1),
    ("crates/zonus-app-ui/src/tempo_point_popup.rs", 1),
    // Lane I: Escape gives up a capture, which records every other combination.
    ("crates/zonus-app-ui/src/key_capture.rs", 1),
    // Lane J (the mixer, its sends and the matrix): none.
    // Lane G (the FX and device views): none.
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Whether `rel` is a test file: the app's GUI tests live beside its sources.
fn is_test(rel: &str) -> bool {
    rel.rsplit('/')
        .next()
        .is_some_and(|f| f.starts_with("gui_tests"))
}

/// Whether `pattern` is in `line` as its own token: a pattern that starts with a name (`Mods::`)
/// must not be the tail of a longer one (`ClickMods::`, `StripMods::of`).
fn found(line: &str, pattern: &str) -> bool {
    let named = pattern.starts_with(|c: char| c.is_alphanumeric());
    line.match_indices(pattern).any(|(at, _)| {
        !named
            || !line[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

/// The lines of `text` with a literal, up to its `#[cfg(test)]` module; comments skipped.
fn sites(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let t = line.trim_start();
        if t.starts_with("#[cfg(test)]") {
            break;
        }
        if t.starts_with("//") {
            continue;
        }
        if PATTERNS.iter().any(|p| found(line, p)) {
            out.push((i + 1, t.to_string()));
        }
    }
    out
}

#[test]
fn a_pattern_is_a_token_not_the_tail_of_a_name() {
    assert!(found("let m = Mods::SHIFT;", "Mods::"));
    assert!(!found("let m = ClickMods::default();", "Mods::"));
    assert!(!found("StripMods::of(e)", "Mods::"));
    assert!(found("if e.modifiers.shift {", ".modifiers.shift"));
}

#[test]
fn no_key_or_modifier_literal_outside_the_key_layer() {
    let root = root();
    let mut files = Vec::new();
    let Ok(crates) = std::fs::read_dir(root.join("crates")) else {
        panic!("no crates/ under {}", root.display());
    };
    for c in crates.flatten() {
        sources(&c.path().join("src"), &mut files);
    }
    files.sort();
    let allowed: BTreeMap<&str, usize> = ALLOWLIST.iter().copied().collect();
    let mut found: BTreeMap<String, Vec<(usize, String)>> = BTreeMap::new();
    for f in &files {
        let rel = f
            .strip_prefix(&root)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        if is_test(&rel) || KEY_LAYER.contains(&rel.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(f).unwrap_or_default();
        let s = sites(&text);
        if !s.is_empty() {
            found.insert(rel, s);
        }
    }
    let mut problems = Vec::new();
    for (file, s) in &found {
        let limit = allowed.get(file.as_str()).copied().unwrap_or(0);
        if s.len() > limit {
            let lines: Vec<String> = s
                .iter()
                .map(|(n, l)| format!("  {file}:{n}: {l}"))
                .collect();
            problems.push(format!(
                "{file}: {} key or modifier literal(s), {limit} allowed; make it an action or a role:\n{}",
                s.len(),
                lines.join("\n")
            ));
        }
    }
    for (file, limit) in &allowed {
        let n = found.get(*file).map_or(0, Vec::len);
        if n < *limit {
            problems.push(format!(
                "{file}: {n} site(s) left, the allowlist says {limit}: cut it to {n}"
            ));
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
