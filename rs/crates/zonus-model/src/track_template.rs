//! A track template as a value (`model/TrackTemplate`): a track, or a folder with everything in it,
//! saved as a setup -- written by `Project::track_template_to_value`, inserted by
//! `Project::insert_track_template`. (Reading and writing the files is the presets' work.)

use zonus_box::Value;

pub const FORMAT: &str = "zonus-track-template";
pub const VERSION: i32 = 2;
pub const FILE_EXTENSION: &str = ".tracktemplate";

pub fn is_template(v: &Value) -> bool {
    preset_file::is_format(v, FORMAT, VERSION) && v.get("tracks").is_array()
}

/// Why `v` is refused, when it is a template of another version.
pub fn refusal(v: &Value) -> Option<String> {
    let name = v.is_object().then(|| v.get("format").to_text())?;
    (name == FORMAT || name.starts_with("zonus-tracktemplate-"))
        .then(|| preset_file::refused_version(v, "track template", VERSION))
        .flatten()
}

// --- files ---------------------------------------------------------------------------------------

use std::path::{Path, PathBuf};

use crate::preset_file;

pub fn name_of(v: &Value, file: Option<&Path>) -> String {
    preset_file::name_of(v, file)
}

pub fn tags_of(v: &Value) -> Vec<String> {
    preset_file::tags_of(v)
}

/// Void when the file is not a template.
pub fn read_file(file: &Path) -> Value {
    preset_file::read_file(file, is_template, refusal)
}

pub fn write_file(file: &Path, tpl: &Value) -> Result<(), String> {
    preset_file::write_file(file, tpl, is_template, "a track template")
}

pub fn file_for(folder: &Path, name: &str) -> PathBuf {
    preset_file::file_for(folder, name, FILE_EXTENSION)
}

pub fn rename_file(file: &Path, new_name: &str) -> Option<PathBuf> {
    preset_file::rename_file(file, new_name, is_template, refusal, FILE_EXTENSION)
}

/// `Zonus/Track Templates`, created on demand.
pub fn folder() -> PathBuf {
    preset_file::user_folder("Track Templates")
}
