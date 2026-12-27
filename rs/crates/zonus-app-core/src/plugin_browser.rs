//! The picker behind a "+" in the FX graph (C++ `PluginBrowser`): everything insertable, filtered
//! as it is typed into and grouped so a long list stays navigable.
//!
//! It answers one question -- *which* effect -- and nothing about where it goes: the "+" that
//! opened it knows that, which is what lets the same browser serve the gap between two blocks, the
//! space before the first and the side of a chain.
//!
//! A built-in device and a hosted plug-in share one list on purpose: both are inserts to a track,
//! and making somebody decide which family a compressor belongs to before they can look for one
//! would be the DAW's filing leaking into their search. The grouping still says which is which.

use zonus_box::Uuid;
use zonus_model::plugin::PluginRef;
use zonus_model::project::{FxPlacement, Project};

use crate::preset_catalog::DeviceInfo;

/// A scanned plug-in, as the browser lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostedPlugin {
    pub plugin: PluginRef,
    /// The format's name: "VST3", "CLAP", "AudioUnit", "LV2", ...
    pub format: String,
}

/// What was picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserChoice {
    BuiltIn { device_id: String, name: String },
    Hosted(PluginRef),
}

/// One row of the flattened list: a group's heading, or an entry. Flattened rather than a tree
/// because the list is searched more than browsed: a filter down to three matches shows three rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserRow {
    Header(String),
    Entry {
        name: String,
        /// The category or the format, right-aligned and dimmed.
        detail: String,
        entry: usize,
    },
}

struct Entry {
    choice: BrowserChoice,
    name: String,
    group: String,
    detail: String,
    /// Everything searchable, lower-cased, built once.
    haystack: String,
    /// The same without the punctuation and spaces, so "zfx" finds "Z-FX". Built once.
    squashed: String,
}

const DOT: &str = " \u{b7} ";

/// The text with every non-alphanumeric character dropped and lower-cased, so that "zfx"
/// finds "Z-FX" without the typer having to guess how it is punctuated.
fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub struct PluginBrowser {
    entries: Vec<Entry>,
    filter: String,
    rows: Vec<BrowserRow>,
    selected: Option<usize>,
}

impl PluginBrowser {
    /// Both catalogues, read once: the device library's registry (empty without a library, which is
    /// a supported state) and the scanned plug-ins. Built-ins first, then by group, then by name.
    pub fn new(registry: &[DeviceInfo], hosted: &[HostedPlugin]) -> Self {
        let or = |s: &str, other: &str| {
            let s = s.trim();
            if s.is_empty() {
                other.to_string()
            } else {
                s.to_string()
            }
        };
        let mut built_ins: Vec<Entry> = registry
            .iter()
            .map(|d| Entry {
                choice: BrowserChoice::BuiltIn {
                    device_id: d.id.clone(),
                    name: d.name.clone(),
                },
                name: d.name.clone(),
                group: format!("Built-in{DOT}{}", or(&d.category, "Other")),
                detail: d.category.clone(),
                haystack: String::new(),
                squashed: String::new(),
            })
            .collect();
        // Maker first, as people remember plug-ins ("the FabFilter one"), with the format beside
        // it: two formats of one plug-in are a real thing and must not collapse into one heading.
        let mut plug_ins: Vec<Entry> = hosted
            .iter()
            .map(|h| Entry {
                choice: BrowserChoice::Hosted(h.plugin.clone()),
                name: h.plugin.name.clone(),
                group: format!("{}{DOT}{}", h.format, or(&h.plugin.vendor, "Unknown")),
                detail: h.format.clone(),
                haystack: String::new(),
                squashed: String::new(),
            })
            .collect();
        let order = |a: &Entry, b: &Entry| {
            a.group
                .to_lowercase()
                .cmp(&b.group.to_lowercase())
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        };
        built_ins.sort_by(order);
        plug_ins.sort_by(order);
        let mut entries = built_ins;
        entries.append(&mut plug_ins);
        for e in &mut entries {
            e.haystack = format!("{} {} {}", e.name, e.group, e.detail).to_lowercase();
            e.squashed = squash(&e.haystack);
        }
        let mut b = Self {
            entries,
            filter: String::new(),
            rows: Vec::new(),
            selected: None,
        };
        b.rebuild();
        b
    }

    /// The text typed into the search field.
    pub fn set_filter(&mut self, text: &str) {
        self.filter = text.trim().to_string();
        self.rebuild();
    }

    fn rebuild(&mut self) {
        let filter = self.filter.to_lowercase();
        let squashed = squash(&filter);
        self.rows.clear();
        let mut group: Option<&str> = None;
        for (i, e) in self.entries.iter().enumerate() {
            // Either the text as typed, or the same without the punctuation: "z-fx" matches
            // itself, "zfx" and "z fx" match it too. A filter of nothing but punctuation
            // matches nothing this way.
            let matched = e.haystack.contains(&filter)
                || (!squashed.is_empty() && e.squashed.contains(&squashed));
            if !filter.is_empty() && !matched {
                continue;
            }
            if group != Some(e.group.as_str()) {
                group = Some(e.group.as_str());
                self.rows.push(BrowserRow::Header(e.group.clone()));
            }
            self.rows.push(BrowserRow::Entry {
                name: e.name.clone(),
                detail: e.detail.clone(),
                entry: i,
            });
        }
        // The first entry selected, so Return works without touching the mouse.
        self.selected = self.next_selectable(None, 1);
    }

    pub fn rows(&self) -> &[BrowserRow] {
        &self.rows
    }

    /// The selected row.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    fn is_entry(&self, row: usize) -> bool {
        matches!(self.rows.get(row), Some(BrowserRow::Entry { .. }))
    }

    fn next_selectable(&self, from: Option<usize>, dir: i32) -> Option<usize> {
        let mut i = from.map_or(if dir > 0 { 0 } else { -1 }, |f| f as i64 as i32 + dir) as i64;
        while i >= 0 && (i as usize) < self.rows.len() {
            if self.is_entry(i as usize) {
                return Some(i as usize);
            }
            i += i64::from(dir);
        }
        None
    }

    /// Up (-1) or Down (+1) to the next entry, over headings; at an end it stays.
    pub fn step(&mut self, dir: i32) {
        if let Some(next) = self.next_selectable(self.selected, dir.signum()) {
            self.selected = Some(next);
        }
    }

    /// A row clicked; a heading selects nothing.
    pub fn select(&mut self, row: usize) {
        if self.is_entry(row) {
            self.selected = Some(row);
        }
    }

    /// What the selected row picks.
    pub fn chosen(&self) -> Option<BrowserChoice> {
        match self.rows.get(self.selected?)? {
            BrowserRow::Entry { entry, .. } => Some(self.entries[*entry].choice.clone()),
            BrowserRow::Header(_) => None,
        }
    }

    /// What the empty list says: there is nothing to list at all, or nothing matches.
    pub fn empty_text(&self) -> Option<String> {
        if !self.rows.is_empty() {
            return None;
        }
        Some(if self.entries.is_empty() {
            "No effects available. Scan for plug-ins, or install the device library.".into()
        } else {
            format!("Nothing matches \"{}\"", self.filter)
        })
    }
}

/// The choice inserted on `track` against `anchor` with `placement` (a nil anchor appends to
/// `tree`, or the default tree), one undo step. The new device's box, or nil.
pub fn insert_choice(
    project: &mut Project,
    track: Uuid,
    choice: &BrowserChoice,
    anchor: Uuid,
    placement: FxPlacement,
    tree: Uuid,
) -> Uuid {
    match choice {
        BrowserChoice::BuiltIn { device_id, .. } => {
            project.add_effect_at(track, device_id, anchor, placement, tree)
        }
        BrowserChoice::Hosted(plugin) => {
            project.add_plugin_effect_at(track, plugin, anchor, placement, tree)
        }
    }
}
