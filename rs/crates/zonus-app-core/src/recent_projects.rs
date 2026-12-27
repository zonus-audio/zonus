//! File > Open Recent (the C++ `MainComponentMenu` recent submenu, `rememberRecentProject` and
//! `forgetRecentProject`): the projects opened or saved, most recent first, kept in `ui.json`'s
//! `recentProjects`; how each is named in the menu; and the ids its items carry.
//!
//! The list is written by reading `ui.json` again and changing only it, so a setting another
//! program (the C++ app) wrote meanwhile is kept.

use std::path::Path;

use crate::ui_settings::UiSettings;

/// The menu ids: a project at `RECENT_BASE + index`, and Clear Recent Projects.
pub const RECENT_BASE: u32 = 0xFFFE_0000;
pub const RECENT_CLEAR: u32 = 0xFFFE_FFF0;

/// The item a menu id chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecentChoice {
    Open(usize),
    Clear,
}

pub fn choice_of(id: u32) -> Option<RecentChoice> {
    if id == RECENT_CLEAR {
        return Some(RecentChoice::Clear);
    }
    let i = id.checked_sub(RECENT_BASE)? as usize;
    (i < crate::ui_settings::MAX_RECENT_PROJECTS).then_some(RecentChoice::Open(i))
}

/// A project's row: its name, then its folder's, because "Song.zproj" in two places is two
/// projects; "(missing)" after one that is not there -- an unplugged drive is no reason to forget
/// it, and opening it offers to.
pub fn label(path: &str) -> String {
    let p = Path::new(path);
    let name = p
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
    let mut text = match p.parent().and_then(Path::file_name) {
        Some(parent) => format!("{name}   \u{2014}  {}", parent.to_string_lossy()),
        None => name,
    };
    if !p.exists() {
        text.push_str("  (missing)");
    }
    text
}

/// `recent` written to `dir/ui.json` as the projects list, everything else in the file as it is
/// there now (`UiSettings::update_file`).
pub fn store(dir: &Path, recent: &[String]) -> std::io::Result<()> {
    UiSettings::update_file(dir, |on_disk| on_disk.recent_projects = recent.to_vec())
}

/// `path` first in `st`'s list (opened or saved: it is the project now), then written.
pub fn remember(st: &mut UiSettings, dir: Option<&Path>, path: &str) -> std::io::Result<()> {
    st.note_recent_project(path);
    dir.map_or(Ok(()), |d| store(d, &st.recent_projects))
}

/// `path` out of `st`'s list, then written.
pub fn forget(st: &mut UiSettings, dir: Option<&Path>, path: &str) -> std::io::Result<()> {
    st.recent_projects.retain(|p| p != path);
    dir.map_or(Ok(()), |d| store(d, &st.recent_projects))
}

/// The list emptied, then written.
pub fn clear(st: &mut UiSettings, dir: Option<&Path>) -> std::io::Result<()> {
    st.recent_projects.clear();
    dir.map_or(Ok(()), |d| store(d, &st.recent_projects))
}
