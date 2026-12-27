//! Save Track as Template and Insert Track from Template (C++ `MainComponentTemplates`): which
//! tracks are saved, what the Save dialog says of them (read off the template it would write, so the
//! dialog and the Presets tab cannot describe it differently), the hint under the name, the menu of
//! saved templates, and what an insert says when something did not come across. What a template
//! holds and inserting one are the model's (`Project::track_template_to_value`,
//! `insert_track_template`, `preset_actions`).

use std::path::Path;

use zonus_box::Uuid;
use zonus_model::project::{Project, TemplateInsert};
use zonus_model::track_template;

use crate::menu_rows::{MenuRow, item, item_if};
use crate::preset_catalog::track_template_entry;

/// Menu ids: a template inserted after the selected track at `TEMPLATE_BASE + index` into the
/// listed templates (the Track menu), at the end at `TEMPLATE_END_BASE + index` (the menu under the
/// last lane).
pub const TEMPLATE_BASE: u32 = 0xFFFB_0000;
pub const TEMPLATE_END_BASE: u32 = 0xFFFB_4000;
/// How many templates the menu lists at most.
pub const TEMPLATE_SPAN: usize = 0x1000;

/// How a line of the Save dialog reads: what it saves, a warning, or what it leaves out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoTone {
    Bright,
    Warning,
    Muted,
}

/// What the Save dialog opens with: the name, and the lines under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveInfo {
    pub initial: String,
    pub lines: Vec<(String, InfoTone)>,
}

/// The selection when there is one, else the selected track (C++ `saveTrackTemplateDialog`).
pub fn tracks_to_save(selected: &[Uuid], current: Option<Uuid>) -> Vec<Uuid> {
    if selected.is_empty() {
        current.into_iter().collect()
    } else {
        selected.to_vec()
    }
}

/// What the dialog says of saving `chosen`; None when it saves nothing (only the master, or no
/// track). Reading the template leaves the project as it was.
pub fn save_info(project: &mut Project, chosen: &[Uuid]) -> Option<SaveInfo> {
    let set = project.template_tracks(chosen);
    let first = *set.first()?;
    let initial = project.track_name(first);
    let tpl = project.track_template_to_value(chosen, &initial, &[]);
    let summary = track_template_entry(&tpl, None, None, None);
    let n = summary.template_tracks.len();
    let roots = summary
        .template_tracks
        .iter()
        .filter(|t| t.depth == 0)
        .count();
    let saves = if n == 1 {
        format!("Saves {initial}")
    } else if roots == 1 {
        let tracks = if n - 1 == 1 { "track" } else { "tracks" };
        format!("Saves {initial} and the {} {tracks} in it", n - 1)
    } else {
        format!("Saves {n} tracks")
    };
    let mut lines = vec![(saves, InfoTone::Bright)];
    if !summary.outside_targets.is_empty() {
        lines.push((
            format!(
                "Reaches outside by name: {}",
                summary.outside_targets.join(", ")
            ),
            InfoTone::Warning,
        ));
    }
    lines.push((
        "Not saved: clips, MIDI, automation, solo, freeze".into(),
        InfoTone::Muted,
    ));
    Some(SaveInfo { initial, lines })
}

/// The line under the name: whether saving replaces a template of that name.
pub fn save_hint(folder: &Path, name: &str) -> &'static str {
    if track_template::file_for(folder, name).is_file() {
        "A template of this name is replaced."
    } else {
        "Saved with your templates, for the Browser's Presets tab."
    }
}

/// Insert Track from Template, as menu rows: a submenu of the saved templates by name, or, with
/// none saved, a greyed item saying so (a missing item reads as a missing feature). `at_end`: the
/// menu under the last lane's, which inserts at the end.
pub fn template_rows(names: &[String], at_end: bool) -> Vec<MenuRow> {
    let base = if at_end {
        TEMPLATE_END_BASE
    } else {
        TEMPLATE_BASE
    };
    if names.is_empty() {
        return vec![item_if(
            base + TEMPLATE_SPAN as u32 - 1,
            "Insert Track from Template (none saved)",
            false,
        )];
    }
    let rows = names
        .iter()
        .take(TEMPLATE_SPAN - 1)
        .enumerate()
        .map(|(i, n)| item(base + i as u32, n))
        .collect();
    vec![MenuRow::Submenu {
        title: "Insert Track from Template".into(),
        rows,
    }]
}

/// Which of `count` listed templates menu id `id` chose, and whether at the end; None for an id
/// that is not one.
pub fn template_choice(id: u32, count: usize) -> Option<(usize, bool)> {
    let (i, at_end) = if id >= TEMPLATE_END_BASE {
        (id - TEMPLATE_END_BASE, true)
    } else {
        (id.checked_sub(TEMPLATE_BASE)?, false)
    };
    let i = i as usize;
    (i < count.min(TEMPLATE_SPAN - 1)).then_some((i, at_end))
}

/// What an insert of `name` says, as a title and a text: only when something did not come across
/// (a send or an input that does not resolve is otherwise silent).
pub fn inserted_report(name: &str, inserted: &TemplateInsert) -> Option<(String, String)> {
    if inserted.notes.is_empty() {
        return None;
    }
    let n = inserted.notes.len();
    let things = if n == 1 { "thing" } else { "things" };
    let mut text = inserted.notes.join("\n");
    if !inserted.reconnected.is_empty() {
        text.push_str("\n\n");
        text.push_str(&inserted.reconnected.join("\n"));
    }
    Some((
        format!("{name} inserted - {n} {things} did not come across"),
        text,
    ))
}
