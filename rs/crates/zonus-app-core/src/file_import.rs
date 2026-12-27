//! A file the user picks, kept in a folder of the settings: copied in under its own name, the same
//! file picked twice not copied twice (identical contents are reused), and a different file of the
//! same name numbered beside it ("name (2).ext"). The metronome's samples and the toolbar's icons
//! are imported this way.

use std::path::Path;

/// `source` copied into `folder` (made if missing); the name it has there. A file already in the
/// folder is its own.
pub fn copy_into_folder(source: &Path, folder: &Path) -> Result<String, String> {
    let file_name = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    if !source.is_file() {
        return Err(format!("\"{}\" does not exist", file_name(source)));
    }
    if source.parent() == Some(folder) {
        return Ok(file_name(source));
    }
    std::fs::create_dir_all(folder)
        .map_err(|_| format!("could not create {}", folder.display()))?;
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = source
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let mut target = folder.join(file_name(source));
    let mut n = 2;
    while target.is_file() {
        if std::fs::read(&target).ok() == std::fs::read(source).ok() {
            return Ok(file_name(&target));
        }
        target = folder.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    std::fs::copy(source, &target).map_err(|_| {
        format!(
            "could not copy \"{}\" into {}",
            file_name(source),
            folder.display()
        )
    })?;
    Ok(file_name(&target))
}
