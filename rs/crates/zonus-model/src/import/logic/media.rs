//! The audio a Logic project plays: its files, where each is on disk, and the windows into them
//! its regions name.

use std::collections::HashMap;
use std::path::Path;

use super::chunks::{Chunk, name_at, u16_at, u32_at};

const DEFAULT_FOLDER: &str = "Audio Files";
/// Begins the part of a file's chunk that follows its name.
const DETAILS: &[u8; 4] = b"LFUA";

#[derive(Clone, Debug, PartialEq)]
pub(super) struct AudioFile {
    /// Absolute; it need not exist.
    pub path: String,
    pub rate: u32,
}

/// A region as the audio bin holds it, in frames of its file.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Window {
    pub name: String,
    pub first: u32,
    pub length: u32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct AudioFiles {
    files: HashMap<u32, AudioFile>,
    windows: HashMap<(u32, u32), Window>,
}

impl AudioFiles {
    pub fn read(chunks: &[Chunk<'_>], package: &Path) -> Self {
        let mut out = Self::default();
        for c in chunks {
            match &c.tag {
                b"AuFl" => {
                    if let Some(file) = read_file(c.data, package) {
                        out.files.insert(c.key, file);
                    }
                }
                b"AuRg" => {
                    let window = Window {
                        name: name_at(c.data, 74).0,
                        first: u32_at(c.data, 6),
                        length: u32_at(c.data, 22),
                    };
                    out.windows.insert((c.key, c.part), window);
                }
                _ => {}
            }
        }
        out
    }

    /// Region `index` of file `key`; none where the project names no such file or an empty region.
    pub fn region(&self, key: u32, index: u32) -> Option<(&AudioFile, &Window)> {
        let window = self.windows.get(&(key, index)).filter(|w| w.length > 0)?;
        Some((self.files.get(&key)?, window))
    }
}

fn read_file(d: &[u8], package: &Path) -> Option<AudioFile> {
    let units = usize::from(u16_at(d, 8));
    let name: Vec<u16> = (d.get(10..10 + 2 * units)?.chunks_exact(2))
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|c| *c != 0)
        .collect();
    let name = String::from_utf16_lossy(&name);
    let rest = d.get(10 + 2 * units..)?;
    let details = rest.windows(4).position(|w| w == DETAILS)?;
    let details = &rest[details..];
    let folder: Vec<u8> = (details.iter().skip(138).take(256).copied())
        .take_while(|c| *c != 0)
        .collect();
    let folder = String::from_utf8_lossy(&folder);
    let rate = u32_at(details, 476);
    if name.is_empty() || rate == 0 {
        return None;
    }
    Some(AudioFile {
        path: locate(package, &folder, &name),
        rate,
    })
}

/// The file inside the package, or beside it where the project is kept as a folder. One found
/// nowhere is named where Logic would keep it, so that it becomes missing media the person can point
/// to.
fn locate(package: &Path, folder: &str, name: &str) -> String {
    // Nothing the project says may lead out of its own folders.
    let plain = |s: &str| !s.is_empty() && !s.contains(['/', '\\', '\0']) && s != "." && s != "..";
    let name = if plain(name) {
        name.to_string()
    } else {
        name.replace(['/', '\\', '\0'], ":")
    };
    let folder = if plain(folder) {
        folder
    } else {
        DEFAULT_FOLDER
    };
    let beside = package.parent().unwrap_or(package);
    let media = package.join("Media");
    let places = [
        media.join(folder).join(&name),
        media.join(DEFAULT_FOLDER).join(&name),
        beside.join(folder).join(&name),
        beside.join(DEFAULT_FOLDER).join(&name),
    ];
    let found = places.iter().find(|p| p.is_file()).unwrap_or(&places[2]);
    found.to_string_lossy().into_owned()
}
