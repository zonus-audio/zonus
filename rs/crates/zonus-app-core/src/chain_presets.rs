//! The FX panel's Preset button (C++ `FxChainPanelPresets`): the user's saved chains, to apply to
//! the panel's track, then Save Chain..., Export Chain... and Import Chain.... A chain is applied in
//! one undo step (`Project::apply_fx_chain`); files are `zonus-model`'s `fx_preset`.

use std::path::{Path, PathBuf};

use zonus_box::Uuid;
use zonus_model::fx_preset;
use zonus_model::project::Project;

use crate::menu_rows::{MenuRow, item};
use crate::preset_catalog::files_in;

/// What the Preset menu's item asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChainPick {
    /// This chain file applied to the track.
    Apply(PathBuf),
    /// Saved with the user's chains, named and tagged in a dialog.
    Save,
    /// Written to a file somebody picks.
    Export,
    /// A file somebody picks, applied.
    Import,
}

const SAVE: u32 = 0xF340_0001;
const EXPORT: u32 = 0xF340_0002;
const IMPORT: u32 = 0xF340_0003;
const FILE_BASE: u32 = 0xF341_0000;

/// The chain files in `folder`, sorted, with the names they show.
pub fn chain_files(folder: &Path) -> Vec<(PathBuf, String)> {
    files_in(folder, fx_preset::FILE_EXTENSION)
        .into_iter()
        .map(|f| {
            let name = fx_preset::name_of(&fx_preset::read_file(&f), Some(&f));
            (f, name)
        })
        .collect()
}

/// The menu: the chains, a separator when there are any, then the three verbs.
pub fn chain_menu(files: &[(PathBuf, String)]) -> Vec<MenuRow> {
    let mut rows: Vec<MenuRow> = files
        .iter()
        .enumerate()
        .map(|(i, (_, name))| item(FILE_BASE + i as u32, name))
        .collect();
    if !rows.is_empty() {
        rows.push(MenuRow::Separator);
    }
    rows.push(item(SAVE, "Save Chain\u{2026}"));
    rows.push(item(EXPORT, "Export Chain\u{2026}"));
    rows.push(item(IMPORT, "Import Chain\u{2026}"));
    rows
}

/// What item `id` of the menu built from `files` asks for.
pub fn chain_pick(id: u32, files: &[(PathBuf, String)]) -> Option<ChainPick> {
    match id {
        SAVE => Some(ChainPick::Save),
        EXPORT => Some(ChainPick::Export),
        IMPORT => Some(ChainPick::Import),
        i if i >= FILE_BASE => files
            .get((i - FILE_BASE) as usize)
            .map(|(f, _)| ChainPick::Apply(f.clone())),
        _ => None,
    }
}

/// What the Save Chain dialog says under the name: whether it replaces a chain.
pub fn save_hint(folder: &Path, name: &str) -> &'static str {
    if fx_preset::file_for(folder, name).is_file() {
        "A chain of this name is replaced."
    } else {
        "Saved with your chains, for the Browser's Presets tab."
    }
}

/// `track`'s chain written to `file`, named `name` and tagged.
pub fn write_chain(
    project: &mut Project,
    track: Uuid,
    file: &Path,
    name: &str,
    tags: &[String],
) -> Result<(), String> {
    let chain = project.fx_chain_to_value(track, name, tags);
    fx_preset::write_file(file, &chain)
}

/// The chain in `file` applied to `track`, one undo step; whether it was.
pub fn apply_chain_file(project: &mut Project, track: Uuid, file: &Path) -> bool {
    file.is_file() && project.apply_fx_chain(track, &fx_preset::read_file(file))
}
