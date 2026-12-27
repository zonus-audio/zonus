//! The user's own preset files -- FX chains, track templates -- under one set of rules
//! (`model/PresetFile`): a JSON object with a `format`, a `name` and `tags`, in a folder of its own
//! under the user's application data, named by its name made a legal file name, and never written
//! over by a rename. Each kind says which values are its own (`is_kind`) and what its files end in.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use zonus_box::{Value, json};

use crate::file_name;

/// Which values a kind of preset file holds.
pub type IsKind = fn(&Value) -> bool;

/// The preset's `name`, else the file's name without its extension.
pub fn name_of(v: &Value, file: Option<&Path>) -> String {
    let name = v
        .as_object()
        .and_then(|o| o.get("name"))
        .map(Value::to_text)
        .unwrap_or_default();
    if !name.is_empty() {
        return name;
    }
    file.and_then(|f| f.file_name()).map_or(String::new(), |n| {
        let n = n.to_string_lossy();
        match n.rfind('.') {
            Some(dot) => n[..dot].to_string(),
            None => n.into_owned(),
        }
    })
}

pub fn tags_of(v: &Value) -> Vec<String> {
    v.as_object()
        .and_then(|o| o.get("tags"))
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .map(Value::to_text)
        .collect()
}

/// Whether `v` says it is `format` in `version`, the only one this build reads.
pub(crate) fn is_format(v: &Value, format: &str, version: i32) -> bool {
    v.is_object()
        && v.get("format").to_text() == format
        && v.get("version") == &Value::from(version)
}

/// Why a file of the kind `what` ("FX chain") is refused, in words for the person: it is of a
/// version other than `reads`. None for one this build reads.
pub(crate) fn refused_version(v: &Value, what: &str, reads: i32) -> Option<String> {
    let version = v.get("version");
    if version == &Value::from(reads) {
        None
    } else if version.to_int() > reads {
        Some(format!("This {what} was saved by a newer version of Zonus"))
    } else {
        Some(format!(
            "This {what} was saved by an older version of Zonus. The last version that opens it is {}",
            crate::bundle::LAST_READER_OF_OLDER
        ))
    }
}

/// Why a value of another version of a kind is refused; none for anything else.
pub type Refusal = fn(&Value) -> Option<String>;

/// The file's value when it is of that kind; void otherwise, an unreadable file included. The lists
/// of presets leave such a file out, so one of another version is said on the error output, once.
pub fn read_file(file: &Path, is_kind: IsKind, refusal: Refusal) -> Value {
    static SAID: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let v = json::parse(&text).unwrap_or(Value::Void);
    if is_kind(&v) {
        return v;
    }
    if let Some(why) = refusal(&v)
        && SAID
            .lock()
            .is_ok_and(|mut said| said.insert(file.to_path_buf()))
    {
        eprintln!("zonus: {}: {why}", file.display());
    }
    Value::Void
}

/// Writes a value of that kind, its folder made first.
pub fn write_file(file: &Path, v: &Value, is_kind: IsKind, what: &str) -> Result<(), String> {
    if !is_kind(v) {
        return Err(format!("Not {what}"));
    }
    if !json::fits_depth(v, 0) {
        return Err(format!(
            "Not saved: something in it is nested more than {} levels deep",
            json::MAX_DEPTH
        ));
    }
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(file, json::to_string(v, json::Spacing::Pretty))
        .map_err(|_| format!("Cannot write {}", file.display()))
}

/// Where a file named `name` goes in `folder`.
pub fn file_for(folder: &Path, name: &str, extension: &str) -> PathBuf {
    folder.join(format!("{}{extension}", file_name::for_file(name)))
}

/// Paths compared as the file system does: ignoring case where it ignores case.
fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

/// Renames a preset -- its `name` and its file. The file under the new name, or `None` when that
/// name is another file's, the name is blank, or the file is not of that kind.
pub fn rename_file(
    file: &Path,
    new_name: &str,
    is_kind: IsKind,
    refusal: Refusal,
    extension: &str,
) -> Option<PathBuf> {
    let v = read_file(file, is_kind, refusal);
    let name = new_name.trim();
    if v.is_void() || name.is_empty() {
        return None;
    }
    let dest = file_for(file.parent().unwrap_or(Path::new("")), new_name, extension);
    if !same_path(&dest, file) && dest.is_file() {
        return None; // another file's name: never written over
    }
    let v = match v.as_object() {
        Some(o) => o.clone().with("name", name).into(),
        None => v,
    };
    write_file(&dest, &v, is_kind, "").ok()?;
    if !same_path(&dest, file) {
        let _ = std::fs::remove_file(file);
    }
    Some(dest)
}

/// The user's application data folder: `~/Library` on macOS, `%APPDATA%` on Windows, `~/.config`
/// elsewhere.
pub fn app_data_dir() -> PathBuf {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
    };
    if cfg!(target_os = "macos") {
        home().join("Library")
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_default()
    } else {
        home().join(".config")
    }
}

/// `Zonus/<name>` under the user's application data, created on demand.
pub fn user_folder(name: &str) -> PathBuf {
    let dir = app_data_dir().join("Zonus").join(name);
    let _ = std::fs::create_dir_all(&dir);
    dir
}
