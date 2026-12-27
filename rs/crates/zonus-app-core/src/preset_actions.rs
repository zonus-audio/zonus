//! What the preset browser offers for an entry, and doing it (C++ `model/PresetActions`).
//! The project calls they make are the model's
//! (`ProjectPresets`, `ProjectFxChains`, `ProjectTrackTemplates`).

use zonus_box::Uuid;
use zonus_model::project::{FxPlacement, Project, TemplateInsert};
use zonus_model::schema::key;
use zonus_model::{fx_preset, track_template};

use crate::preset_catalog::{PresetEntry, PresetKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetActionKind {
    LoadInto,
    Insert,
    ReplaceChain,
    AppendChain,
    InsertTracks,
}

/// Something the preset browser can do with an entry on a track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetAction {
    pub kind: PresetActionKind,
    /// What the button says.
    pub label: String,
    /// LoadInto: the device it goes into.
    pub target: Uuid,
    /// InsertTracks: where in the track list (-1 = the end).
    pub index: i64,
    /// InsertTracks: under which folder (nil = the top level).
    pub parent: Uuid,
    /// InsertTracks: after this track -- where, asked when it is done.
    pub after_track: Uuid,
}

impl PresetAction {
    fn new(kind: PresetActionKind, label: String) -> Self {
        Self {
            kind,
            label,
            target: Uuid::nil(),
            index: -1,
            parent: Uuid::nil(),
            after_track: Uuid::nil(),
        }
    }
}

/// Where an insert lands: against `anchor` with `placement` (a drop on an insert slot); a nil
/// anchor appends it -- to `tree` when that names one of the track's FX trees, else to the default
/// one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InsertAt {
    pub anchor: Uuid,
    pub placement: FxPlacement,
    pub tree: Uuid,
}

impl Default for InsertAt {
    fn default() -> Self {
        Self {
            anchor: Uuid::nil(),
            placement: FxPlacement::SerialAfter,
            tree: Uuid::nil(),
        }
    }
}

/// Where a drop puts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetDropPoint {
    pub track: Uuid,
    /// Dropped on a device block.
    pub onto_device: Uuid,
    /// An insert slot: where an insert lands.
    pub anchor: Uuid,
    pub placement: FxPlacement,
    /// Dropped in the FX panel: a chain is appended there.
    pub into_chain: bool,
    /// The FX tree the panel was showing. An insert with no anchor -- dropped on the graph of an
    /// empty tree -- lands there rather than in the default one; with an anchor, in the anchor's.
    pub tree: Uuid,
    /// `role::PRESET_APPEND` held on release (`gestures::Held`): a chain dropped on a track appends.
    pub append: bool,
    /// Dropped between tracks or below them: a place in the track list rather than a track --
    /// where a track template goes.
    pub position: bool,
    /// -1 = the end.
    pub index: i64,
    /// The folder it goes into; nil = the top level.
    pub parent: Uuid,
}

impl Default for PresetDropPoint {
    fn default() -> Self {
        Self {
            track: Uuid::nil(),
            onto_device: Uuid::nil(),
            anchor: Uuid::nil(),
            placement: FxPlacement::SerialAfter,
            into_chain: false,
            tree: Uuid::nil(),
            append: false,
            position: false,
            index: -1,
            parent: Uuid::nil(),
        }
    }
}

impl PresetDropPoint {
    /// Where an insert dropped here lands.
    pub fn insert(&self) -> InsertAt {
        InsertAt {
            anchor: self.anchor,
            placement: self.placement,
            tree: self.tree,
        }
    }
}

/// What doing an action did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetDone {
    /// A line saying what was done; empty when nothing was (a locked track, a preset or a file no
    /// longer there).
    pub said: String,
    /// Inserting a track template: what it did -- what did not come across is the caller's to show.
    pub inserted: Option<TemplateInsert>,
}

fn device_label(e: &PresetEntry) -> &str {
    if e.device_name.is_empty() {
        &e.device_id
    } else {
        &e.device_name
    }
}

fn quoted(s: &str) -> String {
    format!("\u{201C}{s}\u{201D}")
}

/// What the browser offers for `entry` on `track`; the first is what a double-click or a plain
/// drop does. A device preset: *Load into* the target device (§4.3's rule) and *Insert new* when
/// the track has one, else *Insert*. A chain: *Replace chain*, *Append*. Empty with no track. A
/// track template needs no track: *Insert after* the track when there is one, and *Insert at end*.
pub fn preset_actions_for(
    project: &Project,
    entry: &PresetEntry,
    track: Uuid,
    open_editors: &[Uuid],
) -> Vec<PresetAction> {
    use PresetActionKind as K;
    let caps = project.caps(track);
    let track_name = project.track_name(track);

    if entry.kind == PresetKind::Track {
        let mut out = Vec::new();
        // After the track when there is one -- at its level, past whatever is inside it -- and the
        // end.
        if caps.is_some_and(|c| !c.is_master()) {
            out.push(PresetAction {
                after_track: track,
                ..PresetAction::new(K::InsertTracks, format!("Insert after {track_name}"))
            });
        }
        out.push(PresetAction::new(K::InsertTracks, "Insert at end".into()));
        return out;
    }

    let Some(caps) = caps else {
        return Vec::new();
    };

    if entry.kind == PresetKind::Chain {
        // A VCA: applying a chain would refuse it.
        if !caps.allows_fx() {
            return Vec::new();
        }
        return vec![
            PresetAction::new(K::ReplaceChain, format!("Replace chain on {track_name}")),
            PresetAction::new(K::AppendChain, format!("Append to {track_name}'s chain")),
        ];
    }

    let target = project.preset_target_for(track, &entry.device_id, open_editors);
    if target.is_nil() {
        return vec![PresetAction::new(
            K::Insert,
            format!("Insert {} on {track_name}", device_label(entry)),
        )];
    }
    vec![
        PresetAction {
            target,
            ..PresetAction::new(
                K::LoadInto,
                format!("Load into {} on {track_name}", device_label(entry)),
            )
        },
        PresetAction::new(K::Insert, format!("Insert new on {track_name}")),
    ]
}

/// What dropping `entry` at `drop` does. A chain: *Append* in the FX panel or with the append role,
/// else *Replace*. A device preset on a device of its own kind: *Load into* that device; on another
/// device: *Insert* after it; on an insert slot: *Insert* there; on a track: the first of
/// `preset_actions_for`. A track template: at the position, else after the track, else at the end.
/// Writes the anchor and placement an insert needs into `drop`.
pub fn preset_action_for_drop(
    project: &Project,
    entry: &PresetEntry,
    drop: &mut PresetDropPoint,
    open_editors: &[Uuid],
) -> PresetAction {
    use PresetActionKind as K;
    if entry.kind == PresetKind::Track && drop.position {
        return PresetAction {
            index: drop.index,
            parent: drop.parent,
            ..PresetAction::new(K::InsertTracks, "Insert here".into())
        };
    }

    let mut offered = preset_actions_for(project, entry, drop.track, open_editors);
    if offered.is_empty() {
        return PresetAction::new(K::Insert, String::new());
    }
    if entry.kind == PresetKind::Track {
        // Dropped on a track: after it; nowhere in particular: at the end.
        return offered.swap_remove(0);
    }
    if entry.kind == PresetKind::Chain {
        return offered.swap_remove(usize::from(drop.into_chain || drop.append));
    }

    let last_label = offered.last().map(|a| a.label.clone()).unwrap_or_default();
    if !drop.onto_device.is_nil() {
        let same_kind = project
            .graph()
            .get_box(drop.onto_device)
            .is_some_and(|b| b.get(key::DEVICE_ID).to_text() == entry.device_id);
        if same_kind {
            return PresetAction {
                target: drop.onto_device,
                ..PresetAction::new(K::LoadInto, offered.swap_remove(0).label)
            };
        }
        // Another device: the new one goes after it.
        drop.anchor = drop.onto_device;
        drop.placement = FxPlacement::SerialAfter;
        return PresetAction::new(K::Insert, last_label);
    }
    if !drop.anchor.is_nil() || drop.into_chain {
        return PresetAction::new(K::Insert, last_label);
    }
    offered.swap_remove(0)
}

/// Does `action`; every action is one undo step.
pub fn perform_preset_action(
    project: &mut Project,
    entry: &PresetEntry,
    action: &PresetAction,
    track: Uuid,
    at: InsertAt,
) -> PresetDone {
    use PresetActionKind as K;
    if action.kind == K::InsertTracks {
        let tpl = entry
            .file
            .as_deref()
            .map(track_template::read_file)
            .unwrap_or_default();
        if tpl.is_void() {
            return PresetDone::default();
        }
        // After a track: where that is NOW -- the project may have changed since the action was
        // offered.
        let (index, parent) = if action.after_track.is_nil() {
            (action.index, action.parent)
        } else {
            project
                .insertion_point_after(action.after_track)
                .unwrap_or((-1, Uuid::nil()))
        };
        let result = project.insert_track_template(&tpl, index, parent);
        let n = result.tracks.len();
        let said = if n == 0 {
            String::new()
        } else {
            let tracks = if n == 1 { "track" } else { "tracks" };
            format!("Inserted {}: {n} {tracks}", quoted(&entry.name))
        };
        return PresetDone {
            said,
            inserted: Some(result),
        };
    }

    if project.caps(track).is_none() {
        return PresetDone::default();
    }
    let track_name = project.track_name(track);
    let said = match action.kind {
        K::LoadInto => project
            .load_preset_into(action.target, &entry.name, entry.user)
            .then(|| {
                format!(
                    "Loaded {} into {} on {track_name}",
                    quoted(&entry.name),
                    device_label(entry)
                )
            }),
        K::Insert => (!project
            .add_effect_with_preset_at(
                track,
                &entry.device_id,
                &entry.name,
                entry.user,
                at.anchor,
                at.placement,
                at.tree,
            )
            .is_nil())
        .then(|| {
            format!(
                "Inserted {} set to {} on {track_name}",
                device_label(entry),
                quoted(&entry.name)
            )
        }),
        K::ReplaceChain | K::AppendChain => {
            let chain = entry
                .file
                .as_deref()
                .map(fx_preset::read_file)
                .unwrap_or_default();
            let append = action.kind == K::AppendChain;
            let done = !chain.is_void()
                && if append {
                    project.append_fx_chain(track, &chain)
                } else {
                    project.apply_fx_chain(track, &chain)
                };
            done.then(|| {
                if append {
                    format!("Appended {} to {track_name}'s chain", quoted(&entry.name))
                } else {
                    format!("Replaced {track_name}'s chain with {}", quoted(&entry.name))
                }
            })
        }
        // Done above: it needs no track.
        K::InsertTracks => None,
    };
    PresetDone {
        said: said.unwrap_or_default(),
        inserted: None,
    }
}
