//! What a strip's insert positions, send positions and VCA slot say, read off the document (C++
//! `MixerView::refreshInserts` and `paintInsertColumn`, `sendSlotLook`, the VCA slot in
//! `paintStrips`). The painter reads none of the model: it draws these.

use zonus_box::Uuid;
use zonus_engine::fx_inserts::flatten_layout;
use zonus_model::fx_role::{self, Role};
use zonus_model::fx_tree;
use zonus_model::project::Project;
use zonus_model::schema::{self, key};

use crate::mixer_send_layout::{Content, content_at};
use crate::preset_catalog::DeviceInfo;
use crate::send_level::to_proportion;
use crate::strip_math::gain_db_label;

/// What a device is in its chain, for its pad's colour: violet for the MIDI domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertRole {
    Audio,
    Instrument,
    MidiFx,
}

/// One device of a track's chain, flattened in the tree's order (`engine::inserts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChainSlot {
    pub device: Uuid,
    /// Its name; a device in a parallel branch is prefixed with the branch's letter.
    pub label: String,
    /// How deep in parallel branches: its pad is indented by 10 px a level.
    pub depth: i32,
    pub role: InsertRole,
    /// An audio effect before the instrument: handed silence, so its pad is drawn unlit.
    pub starved: bool,
}

/// What an insert position shows.
#[derive(Clone, Debug, PartialEq)]
pub enum InsertCell {
    /// Nothing there: a click adds one.
    Empty,
    /// The last position of a chain longer than the column: how many it stands for.
    More(usize),
    Device {
        label: String,
        depth: i32,
        role: InsertRole,
        starved: bool,
        device: Uuid,
        /// A device this machine could not make: drawn in the missing look.
        missing: bool,
    },
}

/// The track's devices, every tree's, flattened (C++ `engine::inserts::flattenTrack`).
pub fn chain_of(project: &Project, track: Uuid, registry: &[DeviceInfo]) -> Vec<ChainSlot> {
    let roles = project.fx_roles_of(track);
    let mut out = Vec::new();
    for (index, tree) in project.fx_tree_ids(track).into_iter().enumerate() {
        let Some(b) = project.graph().get_box(tree) else {
            continue;
        };
        let order = schema::child_ids(b, key::FX);
        let mut root = fx_tree::value_to_index_tree(&b.get(key::FX_TREE), &order);
        fx_tree::complete(&mut root, order.len() as i32);
        for slot in flatten_layout(&root, &order, index) {
            let mut label =
                crate::fx_chain_scene::device_name(project, slot.device_box_id, registry);
            if slot.depth > 0 {
                let letter = (b'A' + slot.branch.clamp(0, 25) as u8) as char;
                label = format!("{letter} {label}");
            }
            let pos = roles.position_of(slot.device_box_id);
            let role = match pos.map(|i| roles.roles[i]) {
                Some(Role::Instrument) => InsertRole::Instrument,
                Some(Role::MidiFx) => InsertRole::MidiFx,
                _ => InsertRole::Audio,
            };
            out.push(ChainSlot {
                device: slot.device_box_id,
                label,
                depth: slot.depth,
                role,
                starved: pos.is_some_and(|i| fx_role::receives_nothing(i, &roles.roles)),
            });
        }
    }
    out
}

/// The `positions` a column shows of `chain`: the LAST says how many did not fit, or a chain cut
/// off at a fixed length would read as the whole of it. `stand_ins`: the devices this machine
/// could not make (the engine's), each in the missing look.
pub fn insert_cells(chain: &[ChainSlot], positions: usize, stand_ins: &[Uuid]) -> Vec<InsertCell> {
    (0..positions)
        .map(|i| {
            if i + 1 == positions && chain.len() > positions {
                return InsertCell::More(chain.len() - positions + 1);
            }
            chain
                .get(i)
                .map_or(InsertCell::Empty, |s| InsertCell::Device {
                    label: s.label.clone(),
                    depth: s.depth,
                    role: s.role,
                    starved: s.starved,
                    device: s.device,
                    missing: stand_ins.contains(&s.device),
                })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SendKind {
    #[default]
    Empty,
    Send,
    More,
}

/// What one send position shows (C++ `sendpaint::SendSlotLook`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SendLook {
    pub kind: SendKind,
    /// The target's name.
    pub name: String,
    /// "-6.0".
    pub db: String,
    /// "pre" or "pFX" for a send not tapped post-fader; empty otherwise.
    pub tag: String,
    /// Where the level and 0 dB sit along the control, 0..1.
    pub level: f32,
    pub unity: f32,
    /// For `More`: how many sends this position stands for.
    pub more: i32,
    pub muted: bool,
}

/// A send's tap in a few letters (C++ `sends::tapLabel (tap, false)`).
pub fn short_tap_label(tap: i32) -> &'static str {
    match tap {
        1 => "pre",
        2 => "pFX",
        _ => "post",
    }
}

/// One look per send of `track`, in its order.
pub fn send_rows(project: &Project, track: Uuid) -> Vec<SendLook> {
    project
        .sends(track)
        .iter()
        .map(|s| SendLook {
            kind: SendKind::Send,
            name: project
                .track_box(s.target)
                .map(|b| b.get(key::NAME).to_text())
                .unwrap_or_else(|| "(missing)".into()),
            db: gain_db_label(s.gain),
            tag: if s.tap == 0 {
                String::new()
            } else {
                short_tap_label(s.tap).into()
            },
            level: to_proportion(s.gain),
            unity: to_proportion(1.0),
            more: 0,
            muted: s.mute,
        })
        .collect()
}

/// The `positions` a section shows of `rows`: the last says `+N more` when they do not all fit.
pub fn send_positions(rows: &[SendLook], positions: usize) -> Vec<SendLook> {
    (0..positions as i32)
        .map(
            |i| match content_at(i, positions as i32, rows.len() as i32) {
                Content::Empty => SendLook::default(),
                Content::More(n) => SendLook {
                    kind: SendKind::More,
                    more: n,
                    ..SendLook::default()
                },
                Content::Send(index) => rows[index].clone(),
            },
        )
        .collect()
}

/// The `positions` of `track`'s send section.
pub fn send_looks(project: &Project, track: Uuid, positions: usize) -> Vec<SendLook> {
    send_positions(&send_rows(project, track), positions)
}

/// The VCA slot's label and whether it is lit: the group's name, or how many groups; "in …" on a
/// group master, which would otherwise read as being that group.
pub fn vca_label(project: &Project, track: Uuid) -> (String, bool) {
    let masters = project.vca_masters_of(track);
    let name = |id: Uuid| {
        project
            .track_box(id)
            .map(|b| b.get(key::NAME).to_text())
            .unwrap_or_else(|| "VCA".into())
    };
    let label = match masters.as_slice() {
        [] => return ("VCA".into(), false),
        [one] => name(*one),
        many => format!("{} groups", many.len()),
    };
    let is_vca = project.caps(track).is_some_and(|c| c.is_vca());
    (if is_vca { format!("in {label}") } else { label }, true)
}
