//! Everything the preset browser can list, and the filtering it does (C++ `model/PresetCatalog`)
//! -- model code, no UI.
//!
//! Tags filter as the two groups read: OR within a group ("guitar or bass"), AND across groups
//! ("... and warm"). `facet_counts` says, for every tag, how many results there would be with that
//! tag as its group's whole choice -- the count a chip shows, and a zero dims it, because a chip
//! that leaves nothing is what the tag vocabulary is tested never to be.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use zonus_box::{Object, Value};
use zonus_model::plugin::PluginRef;
use zonus_model::{fx_preset, track_template};

use crate::natural;

/// A tag group of the closed preset vocabulary ("Source", "Character", …), as the devices answer it.
pub use zonus_plugin_api::zonus::TagGroup;

/// The vocabularies of several device libraries as one, in the order given: a group is kept where
/// it first appears and a later library adds only the groups and tags the earlier ones lack.
pub fn merge_vocabularies(libraries: impl IntoIterator<Item = Vec<TagGroup>>) -> Vec<TagGroup> {
    let mut merged: Vec<TagGroup> = Vec::new();
    for group in libraries.into_iter().flatten() {
        match merged.iter_mut().find(|g| g.id == group.id) {
            None => merged.push(group),
            Some(have) => {
                for tag in group.tags {
                    if !have.tags.iter().any(|(id, _)| *id == tag.0) {
                        have.tags.push(tag);
                    }
                }
            }
        }
    }
    merged
}

/// What an entry is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresetKind {
    /// A device's preset.
    #[default]
    Device,
    /// An FX chain.
    Chain,
    /// A track template.
    Track,
}

/// One track of a template.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateTrack {
    /// 0 for a track at the template's top.
    pub depth: usize,
    pub name: String,
    /// Its devices' names, default tree first.
    pub devices: Vec<String>,
}

/// One thing the preset browser lists: a device's preset, an FX chain, or a track template.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetEntry {
    pub kind: PresetKind,
    pub name: String,
    pub tags: Vec<String>,
    pub user: bool,

    // A device preset.
    pub device_id: String,
    pub device_name: String,
    pub category: String,

    // A chain, and a track template (every track's devices, in order).
    pub file: Option<PathBuf>,
    /// Built-in registry ids in chain order, default tree first.
    pub chain_device_ids: Vec<String>,
    /// What the row shows, in the same order (a plug-in's own name).
    pub chain_device_names: Vec<String>,
    pub trees: usize,
    /// Names of plug-ins it holds that this machine does not have.
    pub missing_plugins: Vec<String>,

    // A track template.
    /// In order, a folder before what is inside it.
    pub template_tracks: Vec<TemplateTrack>,
    /// The tracks it reconnects to by name.
    pub outside_targets: Vec<String>,
}

/// Which presets a query lists by where they come from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    Factory,
    User,
}

/// What the browser asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetQuery {
    pub kind: PresetKind,
    /// A preset's name, or a device's.
    pub text: String,
    pub scope: Scope,
    /// Device presets only; empty = every category.
    pub category: String,
    /// A device's presets, or the chains and templates that hold it.
    pub device_id: String,
    /// Tag group id -> the chips chosen in it.
    pub tags: BTreeMap<String, BTreeSet<String>>,
}

/// A built-in device as the registry lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub category: String,
}

/// A built-in device's category, as the device bundle writes it into its CLAP description:
/// "Zonus <name> (<category>)". Empty when the description names none.
pub fn category_of_description(description: &str) -> String {
    let d = description.trim();
    let Some(body) = d.strip_suffix(')') else {
        return String::new();
    };
    // The opening that closes at the end: depth counted back from it.
    let mut depth = 0;
    for (i, c) in body.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' if depth == 0 => return body[i + 1..].trim().to_string(),
            '(' => depth -= 1,
            _ => {}
        }
    }
    String::new()
}

/// A device's preset as its bank lists it: no values, which the device answers when one is loaded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListedPreset {
    pub name: String,
    pub tags: Vec<String>,
    pub user: bool,
}

/// Whether this machine has a plug-in.
pub type PluginKnown<'a> = &'a dyn Fn(&PluginRef) -> bool;

#[derive(Clone, Debug, Default)]
pub struct PresetCatalog {
    vocabulary: Vec<TagGroup>,
    all: Vec<PresetEntry>,
}

impl PresetCatalog {
    pub fn set_vocabulary(&mut self, groups: Vec<TagGroup>) {
        self.vocabulary = groups;
    }

    pub fn set_entries(&mut self, list: Vec<PresetEntry>) {
        self.all = list;
    }

    pub fn tag_groups(&self) -> &[TagGroup] {
        &self.vocabulary
    }

    pub fn entries(&self) -> &[PresetEntry] {
        &self.all
    }

    /// The group a tag belongs to; empty when the vocabulary does not have it.
    pub fn group_of(&self, tag_id: &str) -> &str {
        self.vocabulary
            .iter()
            .find(|g| g.tags.iter().any(|(id, _)| id == tag_id))
            .map_or("", |g| g.id.as_str())
    }

    /// The vocabulary's display name for a tag; its id when it has none.
    pub fn tag_name<'a>(&'a self, tag_id: &'a str) -> &'a str {
        self.vocabulary
            .iter()
            .flat_map(|g| &g.tags)
            .find(|(id, _)| id == tag_id)
            .map_or(tag_id, |(_, name)| name.as_str())
    }

    fn matches(&self, e: &PresetEntry, q: &PresetQuery, skip_group: &str) -> bool {
        if e.kind != q.kind {
            return false;
        }
        if (q.scope == Scope::Factory && e.user) || (q.scope == Scope::User && !e.user) {
            return false;
        }
        if e.kind == PresetKind::Device {
            if !q.category.is_empty() && e.category != q.category {
                return false;
            }
            if !q.device_id.is_empty() && e.device_id != q.device_id {
                return false;
            }
        } else if !q.device_id.is_empty() && !e.chain_device_ids.contains(&q.device_id) {
            return false;
        }

        let text = q.text.trim();
        if !text.is_empty() {
            let has = |s: &str| contains_ignore_case(s, text);
            let found = has(&e.name)
                || has(&e.device_name)
                || e.chain_device_names.iter().any(|n| has(n))
                || e.template_tracks.iter().any(|t| has(&t.name));
            if !found {
                return false;
            }
        }

        // OR within a group, AND across groups.
        q.tags.iter().all(|(group, chosen)| {
            group == skip_group || chosen.is_empty() || e.tags.iter().any(|t| chosen.contains(t))
        })
    }

    /// The matching entries in display order: device presets by device, the user's first, then by
    /// name; chains and templates by name.
    pub fn filter(&self, q: &PresetQuery) -> Vec<&PresetEntry> {
        let mut out: Vec<&PresetEntry> =
            self.all.iter().filter(|e| self.matches(e, q, "")).collect();
        // A stable sort, as C++'s `std::stable_sort`.
        out.sort_by(|a, b| {
            if a.kind == PresetKind::Device {
                let c = natural::compare(&a.device_name, &b.device_name);
                if c != Ordering::Equal {
                    return c;
                }
                if a.user != b.user {
                    // The user's own first in their device's group.
                    return if a.user {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    };
                }
            }
            natural::compare(&a.name, &b.name)
        });
        out
    }

    /// Tag id -> how many results that chip would leave.
    pub fn facet_counts(&self, q: &PresetQuery) -> BTreeMap<String, usize> {
        let mut counts: BTreeMap<String, usize> = self
            .vocabulary
            .iter()
            .flat_map(|g| g.tags.iter().map(|(id, _)| (id.clone(), 0)))
            .collect();
        for e in &self.all {
            for g in &self.vocabulary {
                // Every other filter, with this group's choice set aside.
                if !self.matches(e, q, &g.id) {
                    continue;
                }
                for t in &e.tags {
                    if self.group_of(t) == g.id
                        && let Some(n) = counts.get_mut(t)
                    {
                        *n += 1;
                    }
                }
            }
        }
        counts
    }
}

/// Whether `s` contains `what`, case aside.
fn contains_ignore_case(s: &str, what: &str) -> bool {
    s.to_lowercase().contains(&what.to_lowercase())
}

/// Every device's presets, read by registry id -- no device is created.
pub fn device_preset_entries(
    registry: &[DeviceInfo],
    presets_for: impl Fn(&str) -> Vec<ListedPreset>,
) -> Vec<PresetEntry> {
    registry
        .iter()
        .flat_map(|info| {
            presets_for(&info.id).into_iter().map(|lp| PresetEntry {
                kind: PresetKind::Device,
                name: lp.name,
                tags: lp.tags,
                user: lp.user,
                device_id: info.id.clone(),
                device_name: info.name.clone(),
                category: info.category.clone(),
                ..PresetEntry::default()
            })
        })
        .collect()
}

/// A built-in's display name by its registry id; the id when there is no registry.
fn name_of_device(registry: Option<&[DeviceInfo]>, id: &str) -> String {
    registry
        .and_then(|r| r.iter().find(|i| i.id == id))
        .map_or_else(|| id.to_string(), |i| i.name.clone())
}

/// What a chain's devices say about it.
#[derive(Default)]
struct ChainDevices {
    ids: Vec<String>,
    names: Vec<String>,
    missing: Vec<String>,
}

/// The devices of a chain's trees, default tree first: each built-in's registry id, every device's
/// name, and the plug-ins this machine does not have.
fn collect_devices(
    trees: &[fx_preset::ChainTree],
    registry: Option<&[DeviceInfo]>,
    plugin_known: Option<PluginKnown<'_>>,
    out: &mut ChainDevices,
) {
    for tree in trees {
        for d in tree.devices.as_array().unwrap_or(&[]) {
            if let Some(plugin) = PluginRef::from_value(d.get("plugin")) {
                let name = d.get("name").to_text();
                let name = if name.is_empty() {
                    plugin.display_name()
                } else {
                    name
                };
                out.names.push(name.clone());
                if plugin_known.is_some_and(|known| !known(&plugin)) {
                    out.missing.push(name);
                }
            } else {
                let id = d.get("device").to_text();
                if !id.is_empty() {
                    out.names.push(name_of_device(registry, &id));
                    out.ids.push(id);
                }
            }
        }
    }
}

/// Whether file names compare without case here.
fn names_ignore_case() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

/// The files in `folder` (not below it) with `extension`, sorted by path.
pub(crate) fn files_in(folder: &Path, extension: &str) -> Vec<PathBuf> {
    let fold = |s: &str| {
        if names_ignore_case() {
            s.to_lowercase()
        } else {
            s.to_string()
        }
    };
    let ext = fold(extension);
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| fold(n).ends_with(&ext))
        })
        .collect();
    files.sort_by_key(|p| fold(&p.to_string_lossy()));
    files
}

/// The FX chains in `folder`. `registry` names their built-in devices (None: by id);
/// `plugin_known` says whether this machine has a plug-in (None: every plug-in is).
pub fn chain_preset_entries(
    folder: &Path,
    registry: Option<&[DeviceInfo]>,
    plugin_known: Option<PluginKnown<'_>>,
) -> Vec<PresetEntry> {
    let mut out = Vec::new();
    for f in files_in(folder, fx_preset::FILE_EXTENSION) {
        let chain = fx_preset::read_file(&f);
        if chain.is_void() {
            continue;
        }
        let trees = fx_preset::trees_of(&chain);
        let mut devices = ChainDevices::default();
        collect_devices(&trees, registry, plugin_known, &mut devices);
        out.push(PresetEntry {
            kind: PresetKind::Chain,
            // The user's own: no chain ships with the app yet.
            user: true,
            name: fx_preset::name_of(&chain, Some(&f)),
            tags: fx_preset::tags_of(&chain),
            file: Some(f),
            trees: trees.len().max(1),
            chain_device_ids: devices.ids,
            chain_device_names: devices.names,
            missing_plugins: devices.missing,
            ..PresetEntry::default()
        });
    }
    out
}

fn push_unique(list: &mut Vec<String>, s: String) {
    if !list.contains(&s) {
        list.push(s);
    }
}

/// One track template as the browser lists it -- what the Save dialog shows of a template it is
/// about to write, too. `file` may be none.
pub fn track_template_entry(
    tpl: &Value,
    file: Option<&Path>,
    registry: Option<&[DeviceInfo]>,
    plugin_known: Option<PluginKnown<'_>>,
) -> PresetEntry {
    let mut e = PresetEntry {
        kind: PresetKind::Track,
        // The user's own: no template ships with the app.
        user: true,
        file: file.map(Path::to_path_buf),
        name: track_template::name_of(tpl, file),
        tags: track_template::tags_of(tpl),
        ..PresetEntry::default()
    };
    let Some(tracks) = tpl.get("tracks").as_array() else {
        return e;
    };

    let mut depth: Vec<usize> = Vec::new();
    for tv in tracks {
        let parent = tv.get("parent");
        let parent = if parent.is_void() {
            -1
        } else {
            parent.to_int()
        };
        let d = usize::try_from(parent)
            .ok()
            .and_then(|p| depth.get(p))
            .map_or(0, |d| d + 1);
        depth.push(d);

        // The FX read as a chain's trees, so a template lists its devices as a chain does.
        let chain: Value = Object::new()
            .with("format", fx_preset::FORMAT)
            .with("trees", tv.get("fx").get("trees").clone())
            .into();
        let trees = fx_preset::trees_of(&chain);
        let mut devices = ChainDevices::default();
        collect_devices(&trees, registry, plugin_known, &mut devices);
        e.chain_device_ids.extend(devices.ids);
        e.chain_device_names.extend(devices.names.iter().cloned());
        e.missing_plugins.extend(devices.missing);
        e.template_tracks.push(TemplateTrack {
            depth: d,
            name: tv.get("props").get("name").to_text(),
            devices: devices.names,
        });

        // The tracks it reaches by name: its sends, its VCAs, its devices' sidechains.
        let mut add_outside = |r: &Value| {
            let name = r.get("name").to_text();
            if !name.is_empty() {
                push_unique(&mut e.outside_targets, name);
            }
        };
        for s in tv.get("sends").as_array().unwrap_or(&[]) {
            add_outside(s.get("to"));
        }
        for r in tv.get("vca").as_array().unwrap_or(&[]) {
            add_outside(r);
        }
        for tree in &trees {
            for d in tree.devices.as_array().unwrap_or(&[]) {
                for sc in d.get("sidechains").as_array().unwrap_or(&[]) {
                    add_outside(sc.get("from"));
                }
            }
        }
    }
    let dedup = |list: &mut Vec<String>| {
        let mut seen = Vec::new();
        list.retain(|s| {
            let first = !seen.contains(s);
            if first {
                seen.push(s.clone());
            }
            first
        });
    };
    dedup(&mut e.chain_device_ids);
    dedup(&mut e.missing_plugins);
    e
}

/// The track templates in `folder`, as `chain_preset_entries` lists chains.
pub fn track_template_entries(
    folder: &Path,
    registry: Option<&[DeviceInfo]>,
    plugin_known: Option<PluginKnown<'_>>,
) -> Vec<PresetEntry> {
    files_in(folder, track_template::FILE_EXTENSION)
        .into_iter()
        .filter_map(|f| {
            let tpl = track_template::read_file(&f);
            (!tpl.is_void()).then(|| track_template_entry(&tpl, Some(&f), registry, plugin_known))
        })
        .collect()
}
