//! The icons the user imports for commands (the C++ `ExternalIconStore`): image files kept in the
//! settings folder's `icons/`, each named by an `"ext:<file>"` key beside the bundled `"svg:"`
//! ones. Imported as every user file is (`file_import`); listed sorted by name. The toolkit draws
//! SVG and PNG, so those are what is offered (C++ also took JPEG and GIF).

use std::path::{Path, PathBuf};

use crate::file_import::copy_into_folder;

/// The folder in the settings folder `dir`.
pub fn folder(dir: &Path) -> PathBuf {
    dir.join("icons")
}

/// The file extensions an icon can have.
pub const EXTENSIONS: [&str; 2] = ["svg", "png"];

pub fn is_external(key: &str) -> bool {
    key.starts_with("ext:")
}

/// The file an `"ext:"` key names in `folder`.
pub fn file_for_key(folder: &Path, key: &str) -> Option<PathBuf> {
    key.strip_prefix("ext:").map(|n| folder.join(n))
}

/// `source` imported into `folder`; its key.
pub fn import_icon(folder: &Path, source: &Path) -> Result<String, String> {
    let ext = source
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return Err(format!("an icon is an SVG or a PNG, not \".{ext}\""));
    }
    copy_into_folder(source, folder).map(|n| format!("ext:{n}"))
}

/// The keys of every icon in `folder`, sorted by name.
pub fn imported_keys(folder: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| EXTENSIONS.contains(&x.to_string_lossy().to_lowercase().as_str()))
        })
        .map(|e| format!("ext:{}", e.file_name().to_string_lossy()))
        .collect();
    out.sort_by_key(|k| k.to_lowercase());
    out
}
