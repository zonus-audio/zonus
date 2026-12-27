//! The Browser's Presets tab as a model (C++ `PresetsBrowser`, `PresetsBrowserRows`):
//! device presets across every device, the user's FX chains and
//! track templates, filtered by search, scope, category, device
//! and tags; the selected entry's detail and its actions on the selected track; a row's menu and
//! renaming a chain or a template. The view renders the rows and the detail and reports gestures.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::{fx_preset, track_template};

use crate::menu_rows::{MenuRow, item};
use crate::name_edit;
use crate::preset_actions::{InsertAt, PresetAction, perform_preset_action, preset_actions_for};
use crate::preset_catalog::{PresetCatalog, PresetEntry, PresetKind, PresetQuery, Scope};

const ARROW: &str = " \u{2192} ";
const TIMES: &str = "  \u{d7}";
const DOT: &str = " \u{b7} ";

/// One row of the list: a device's header, or an entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserRow {
    pub header: bool,
    /// The entry's index in the catalog; None for a header.
    pub entry: Option<usize>,
    pub title: String,
    pub detail: String,
    /// A header: how many of its device's presets are listed.
    pub count: usize,
    /// A device preset of the user's own: marked with a dot.
    pub user: bool,
    /// A chain or a template holding a plug-in this machine does not have.
    pub missing: bool,
}

/// The selected entry's detail pane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserDetail {
    pub name: String,
    /// Its lines: what it is, or a template's tracks as a tree.
    pub info: Vec<String>,
    /// What is wrong, in the missing colour.
    pub warn: Vec<String>,
    /// The buttons: the first is what a double-click does.
    pub actions: Vec<PresetAction>,
    /// What the last action said.
    pub done: String,
}

/// What a row's menu item asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowMenuChoice {
    Action(usize),
    Rename,
    DeleteFile,
    Reveal,
    DeleteUserPreset,
    None,
}

const MENU_RENAME: u32 = 101;
const MENU_DELETE_FILE: u32 = 102;
const MENU_REVEAL: u32 = 103;
const MENU_DELETE_PRESET: u32 = 104;

/// A chain or a template: a file of the user's, renamed, deleted and revealed as one.
pub fn is_file_entry(kind: PresetKind) -> bool {
    kind != PresetKind::Device
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A template's row: its top track, how many tracks and devices.
fn template_summary(e: &PresetEntry) -> String {
    let (tracks, devices) = (e.template_tracks.len(), e.chain_device_names.len());
    let counts = format!(
        "{}{DOT}{}",
        plural(tracks, "track", "tracks"),
        plural(devices, "device", "devices")
    );
    match e.template_tracks.first() {
        Some(top) if tracks > 1 => format!("{} \u{25b8} {counts}", top.name),
        _ => counts,
    }
}

/// What tells two entries apart across a refresh.
fn key_of(e: &PresetEntry) -> String {
    format!(
        "{:?}|{}|{}|{}|{}",
        e.kind,
        e.device_id,
        if e.user { "u" } else { "f" },
        e.name,
        e.file
            .as_deref()
            .map(|f| f.display().to_string())
            .unwrap_or_default()
    )
}

#[derive(Debug, Default)]
pub struct PresetsBrowser {
    catalog: PresetCatalog,
    query: PresetQuery,
    rows: Vec<BrowserRow>,
    selected: Option<String>,
    last_done: String,
    /// The last action's track template insert, by the template's name, for the caller to report.
    last_inserted: Option<(String, zonus_model::project::TemplateInsert)>,
    categories: Vec<String>,
    devices_listed: usize,
}

impl PresetsBrowser {
    pub fn query(&self) -> &PresetQuery {
        &self.query
    }

    pub fn rows(&self) -> &[BrowserRow] {
        &self.rows
    }

    pub fn catalog(&self) -> &PresetCatalog {
        &self.catalog
    }

    /// The categories the device presets fall into, in order.
    pub fn categories(&self) -> &[String] {
        &self.categories
    }

    /// What there is to list, read again; every filter and the selection kept. A category no
    /// longer there is dropped.
    pub fn refresh(&mut self, catalog: PresetCatalog) {
        self.catalog = catalog;
        let cats: BTreeSet<String> = self
            .catalog
            .entries()
            .iter()
            .filter(|e| e.kind == PresetKind::Device && !e.category.is_empty())
            .map(|e| e.category.clone())
            .collect();
        self.categories = cats.into_iter().collect();
        if !self.categories.contains(&self.query.category) {
            self.query.category.clear();
        }
        self.rebuild();
    }

    /// Devices, chains or templates. Every chain and template is the user's own, so their scope is
    /// All.
    pub fn set_kind(&mut self, kind: PresetKind) {
        self.query.kind = kind;
        if is_file_entry(kind) {
            self.query.scope = Scope::All;
        }
        self.rebuild();
    }

    pub fn set_scope(&mut self, scope: Scope) {
        self.query.scope = scope;
        self.rebuild();
    }

    pub fn set_text(&mut self, text: &str) {
        self.query.text = text.to_string();
        self.rebuild();
    }

    /// None: every category.
    pub fn set_category(&mut self, category: Option<String>) {
        self.query.category = category.unwrap_or_default();
        self.rebuild();
    }

    /// The chips chosen in a tag group.
    pub fn set_tags(&mut self, group: &str, chosen: BTreeSet<String>) {
        self.query.tags.insert(group.to_string(), chosen);
        self.rebuild();
    }

    /// One device as the filter -- Browse in its editor, a click on its insert. Empty clears it.
    pub fn show_device(&mut self, device_id: &str) {
        self.query.device_id = device_id.to_string();
        self.rebuild();
    }

    /// Clear filters: the text, the category, the device and the tags (not the kind or scope).
    pub fn clear_filters(&mut self) {
        self.query.text.clear();
        self.query.category.clear();
        self.query.device_id.clear();
        self.query.tags.clear();
        self.rebuild();
    }

    /// Tag id -> how many results that chip would leave.
    pub fn facet_counts(&self) -> BTreeMap<String, usize> {
        self.catalog.facet_counts(&self.query)
    }

    /// The device filter's chip, when one is set.
    pub fn device_chip(&self) -> Option<String> {
        let id = &self.query.device_id;
        if id.is_empty() {
            return None;
        }
        let name = self
            .catalog
            .entries()
            .iter()
            .filter(|e| &e.device_id == id && !e.device_name.is_empty())
            .map(|e| e.device_name.clone())
            .next_back()
            .unwrap_or_else(|| id.clone());
        Some(format!("Device: {name}{TIMES}"))
    }

    fn rebuild(&mut self) {
        let found: Vec<(usize, &PresetEntry)> = {
            let listed = self.catalog.filter(&self.query);
            let all = self.catalog.entries();
            listed
                .into_iter()
                .map(|e| (all.iter().position(|x| std::ptr::eq(x, e)).unwrap_or(0), e))
                .collect()
        };
        let files = is_file_entry(self.query.kind);
        let tracks = self.query.kind == PresetKind::Track;
        let mut rows = Vec::new();
        let mut last_device: Option<&str> = None;
        let mut devices = BTreeSet::new();
        for (i, e) in &found {
            if !files && last_device != Some(e.device_id.as_str()) {
                last_device = Some(&e.device_id);
                rows.push(BrowserRow {
                    header: true,
                    title: e.device_name.clone(),
                    detail: e.category.clone(),
                    count: found
                        .iter()
                        .filter(|(_, x)| x.device_id == e.device_id)
                        .count(),
                    ..BrowserRow::default()
                });
            }
            devices.insert(e.device_id.clone());
            let detail = if tracks {
                template_summary(e)
            } else if files {
                let mut d = e.chain_device_names.join(ARROW);
                if e.trees > 1 {
                    let n = e.trees - 1;
                    d += &format!("   +{n} {}", if n == 1 { "tree" } else { "trees" });
                }
                d
            } else {
                e.tags
                    .iter()
                    .take(2)
                    .map(|t| self.catalog.tag_name(t).to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            rows.push(BrowserRow {
                entry: Some(*i),
                title: e.name.clone(),
                detail,
                user: e.user && !files,
                missing: files && !e.missing_plugins.is_empty(),
                ..BrowserRow::default()
            });
        }
        self.devices_listed = devices.len();
        self.rows = rows;
        // The selection is kept only while its entry is listed.
        if self.selected_row().is_none() {
            self.selected = None;
        }
    }

    /// "3 presets · 2 devices", "2 chains", "1 template".
    pub fn count_text(&self) -> String {
        let n = self.rows.iter().filter(|r| !r.header).count();
        match self.query.kind {
            PresetKind::Track => plural(n, "template", "templates"),
            PresetKind::Chain => plural(n, "chain", "chains"),
            PresetKind::Device => format!(
                "{}{DOT}{}",
                plural(n, "preset", "presets"),
                plural(self.devices_listed, "device", "devices")
            ),
        }
    }

    /// What the empty list says: why it is empty, and where the first one comes from.
    pub fn empty_hint(&self) -> Option<String> {
        if !self.rows.is_empty() {
            return None;
        }
        let any = self
            .catalog
            .entries()
            .iter()
            .any(|e| e.kind == self.query.kind);
        Some(
            if any {
                "No preset matches every filter. Each chip says how many it would leave."
            } else {
                match self.query.kind {
                    PresetKind::Track => {
                        "No track templates saved yet. Save one from a track's menu: Save Track as Template."
                    }
                    PresetKind::Chain => {
                        "No chains saved yet. Save one from the FX panel's Preset menu."
                    }
                    PresetKind::Device => "No presets. The device library is not loaded.",
                }
            }
            .into(),
        )
    }

    /// The entry of row `row`, if it is one.
    pub fn rows_entry(&self, row: usize) -> Option<PresetEntry> {
        let i = self.rows.get(row)?.entry?;
        self.catalog.entries().get(i).cloned()
    }

    /// The selected row, as the list is now.
    pub fn selected_row(&self) -> Option<usize> {
        let key = self.selected.as_ref()?;
        self.rows.iter().position(|r| {
            r.entry
                .and_then(|i| self.catalog.entries().get(i))
                .is_some_and(|e| &key_of(e) == key)
        })
    }

    pub fn selected_entry(&self) -> Option<&PresetEntry> {
        let i = self.rows.get(self.selected_row()?)?.entry?;
        self.catalog.entries().get(i)
    }

    /// Selects row `row`; a header is not selectable. A new selection forgets what was done.
    pub fn select_row(&mut self, row: usize) -> bool {
        let Some(e) = self.rows_entry(row) else {
            return false;
        };
        self.selected = Some(key_of(&e));
        self.last_done.clear();
        true
    }

    /// The selected track changed (or the open editors): the actions name a new target.
    pub fn target_changed(&mut self) {
        self.last_done.clear();
    }

    /// The selected entry's detail, with its actions on `track`.
    pub fn detail(&self, project: &Project, track: Uuid, open_editors: &[Uuid]) -> BrowserDetail {
        let Some(e) = self.selected_entry() else {
            return BrowserDetail {
                info: vec![
                    "Select a preset. Double-click does the first action; drag one onto a track, \
                     an insert slot or a device."
                        .into(),
                ],
                done: self.last_done.clone(),
                ..BrowserDetail::default()
            };
        };
        let mut warn = Vec::new();
        if !e.missing_plugins.is_empty() {
            warn.push(format!(
                "Not on this machine: {}",
                e.missing_plugins.join(", ")
            ));
        }
        let tag_names = || -> Vec<String> {
            e.tags
                .iter()
                .map(|t| self.catalog.tag_name(t).to_string())
                .collect()
        };
        let actions = preset_actions_for(project, e, track, open_editors);
        let info = if e.kind == PresetKind::Track {
            // The tracks as a tree, each with its devices -- what an insert brings, before it does.
            let mut lines: Vec<String> = e
                .template_tracks
                .iter()
                .map(|t| {
                    let devices = if t.devices.is_empty() {
                        String::new()
                    } else {
                        format!(" \u{2014} {}", t.devices.join(", "))
                    };
                    format!("{}{}{devices}", "    ".repeat(t.depth), t.name)
                })
                .collect();
            let tags = tag_names();
            if !tags.is_empty() {
                lines.push(tags.join(DOT));
            }
            if !e.outside_targets.is_empty() {
                warn.insert(
                    0,
                    format!("Reaches outside by name: {}", e.outside_targets.join(", ")),
                );
            }
            lines
        } else {
            let mut parts = if e.kind == PresetKind::Chain {
                vec![e.chain_device_names.join(ARROW)]
            } else {
                vec![
                    e.device_name.clone(),
                    e.category.clone(),
                    if e.user { "User" } else { "Factory" }.to_string(),
                ]
            };
            parts.extend(tag_names());
            parts.retain(|p| !p.is_empty());
            let mut lines = vec![parts.join(DOT)];
            if actions.is_empty() {
                lines.push("Select a track to put it on.".into());
            }
            lines
        };
        BrowserDetail {
            name: e.name.clone(),
            info,
            warn,
            actions,
            done: self.last_done.clone(),
        }
    }

    /// Does the selected entry's action `index` on `track`; what it said, or why nothing happened.
    pub fn perform(
        &mut self,
        project: &mut Project,
        track: Uuid,
        open_editors: &[Uuid],
        index: usize,
    ) -> String {
        // A copy: performing may refresh the catalog under it.
        let Some(e) = self.selected_entry().cloned() else {
            return String::new();
        };
        let actions = preset_actions_for(project, &e, track, open_editors);
        let Some(a) = actions.get(index) else {
            return String::new();
        };
        let done = perform_preset_action(project, &e, a, track, InsertAt::default());
        self.last_inserted = done.inserted.map(|i| (e.name.clone(), i));
        let done = done.said;
        self.last_done = if done.is_empty() {
            "Nothing was changed: the track is locked, or the preset is gone.".into()
        } else {
            done
        };
        self.last_done.clone()
    }

    /// The track template the last action inserted, with its name: taken, to report once.
    pub fn take_inserted(&mut self) -> Option<(String, zonus_model::project::TemplateInsert)> {
        self.last_inserted.take()
    }

    /// Row `row`'s menu: its actions, then what its kind allows -- a file's Rename, Delete and
    /// Reveal, a user preset's Delete.
    pub fn row_menu(
        &self,
        project: &Project,
        track: Uuid,
        open_editors: &[Uuid],
        row: usize,
    ) -> Vec<MenuRow> {
        let Some(e) = self.rows_entry(row) else {
            return Vec::new();
        };
        let actions = preset_actions_for(project, &e, track, open_editors);
        let mut out: Vec<MenuRow> = actions
            .iter()
            .enumerate()
            .map(|(i, a)| item(i as u32 + 1, &a.label))
            .collect();
        let more: Vec<MenuRow> = if is_file_entry(e.kind) {
            // Typed over the row's title: no dialog, no ellipsis.
            vec![
                item(MENU_RENAME, "Rename"),
                item(MENU_DELETE_FILE, "Delete"),
                item(MENU_REVEAL, "Reveal in Finder"),
            ]
        } else if e.user {
            vec![item(MENU_DELETE_PRESET, "Delete")]
        } else {
            Vec::new()
        };
        if !out.is_empty() && !more.is_empty() {
            out.push(MenuRow::Separator);
        }
        out.extend(more);
        out
    }

    /// What a row menu's item asks for.
    pub fn row_menu_choice(id: u32) -> RowMenuChoice {
        match id {
            MENU_RENAME => RowMenuChoice::Rename,
            MENU_DELETE_FILE => RowMenuChoice::DeleteFile,
            MENU_REVEAL => RowMenuChoice::Reveal,
            MENU_DELETE_PRESET => RowMenuChoice::DeleteUserPreset,
            1..=100 => RowMenuChoice::Action(id as usize - 1),
            _ => RowMenuChoice::None,
        }
    }

    /// Deleting is asked first -- neither comes back with an undo: the title and the question.
    pub fn delete_question(e: &PresetEntry) -> (String, String) {
        let what = match e.kind {
            PresetKind::Track => "template",
            PresetKind::Chain => "chain",
            PresetKind::Device => "preset",
        };
        let after = if is_file_entry(e.kind) {
            "It is moved to the Trash."
        } else {
            "This cannot be undone."
        };
        (
            format!("Delete {what}"),
            format!("Delete the {what} \"{}\"? {after}", e.name),
        )
    }

    /// A chain's or a template's file renamed to what was typed (trimmed, never empty, never over
    /// another file).
    pub fn rename_file(e: &PresetEntry, typed: &str) -> bool {
        let (Some(name), Some(file)) = (name_edit::accepted(typed), e.file.as_deref()) else {
            return false;
        };
        if name == e.name {
            return false;
        }
        let renamed: Option<PathBuf> = match e.kind {
            PresetKind::Track => track_template::rename_file(file, &name),
            PresetKind::Chain => fx_preset::rename_file(file, &name),
            PresetKind::Device => None,
        };
        renamed.is_some()
    }

    /// The next chain or template down (or up) the list from `row`, for Tab in the name field.
    pub fn rename_next_row(&self, row: usize, forward: bool) -> Option<usize> {
        let is_file = |r: &BrowserRow| {
            r.entry
                .and_then(|i| self.catalog.entries().get(i))
                .is_some_and(|e| is_file_entry(e.kind))
        };
        if forward {
            (row + 1..self.rows.len()).find(|&r| is_file(&self.rows[r]))
        } else {
            (0..row).rev().find(|&r| is_file(&self.rows[r]))
        }
    }
}
