//! A device window's header (C++ `DeviceEditor`'s chrome above the editor): the preset row
//! (`HostPresetBar`) for a device that has presets, and the sidechain row for one that takes a
//! sidechain feed. The menus are data; the choices land on the project as one undo step each.
//!
//! The preset row behaves as the row a plug-in shows, so a person cannot tell which side of the
//! boundary they are on: a Built-in section, a User section, and *Save current settings* /
//! *Delete user preset* at the bottom of the same menu rather than in buttons of their own.

use std::collections::BTreeMap;

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::menu_rows::{MenuRow, item, ticked};
use crate::sidechain_picks::SidechainInput;

/// A preset as the device answers it: its name and its (parameter key, value) pairs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeaderPreset {
    pub name: String,
    pub values: BTreeMap<String, f32>,
}

/// What a preset menu item asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum PresetPick {
    Apply(HeaderPreset),
    /// Save the current settings as a user preset: its name is typed over the preset button.
    Save,
    /// Delete the user preset of this name (asked first: it does not come back with an undo).
    Delete(String),
}

const FACTORY_BASE: u32 = 0xF330_0000;
const USER_BASE: u32 = 0xF331_0000;
const DELETE_BASE: u32 = 0xF332_0000;
const SAVE: u32 = 0xF333_0000;

/// Whether `id` is one of the preset menu's items.
pub fn is_preset_item(id: u32) -> bool {
    (FACTORY_BASE..=SAVE).contains(&id)
}

/// What the preset button says: the current preset when the device lists it, else what to do
/// with it (C++ `setCurrentPresetName`: a name in neither list is not shown as if it were one).
pub fn preset_label(current: &str, factory: &[HeaderPreset], user: &[HeaderPreset]) -> String {
    let listed = factory.iter().chain(user).any(|p| p.name == current);
    if current.is_empty() || !listed {
        "- Presets -".into()
    } else {
        current.to_string()
    }
}

/// The preset menu: the device's own (Built-in) and the user's, the current one ticked; then
/// Save, and Delete with the user's presets in it when there are any.
pub fn preset_menu(factory: &[HeaderPreset], user: &[HeaderPreset], current: &str) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    if !factory.is_empty() {
        rows.push(MenuRow::Header("Built-in".into()));
        for (i, p) in factory.iter().enumerate() {
            rows.push(plain_or_ticked(
                FACTORY_BASE + i as u32,
                &p.name,
                p.name == current,
            ));
        }
    }
    if !user.is_empty() {
        rows.push(MenuRow::Header("User".into()));
        for (i, p) in user.iter().enumerate() {
            rows.push(plain_or_ticked(
                USER_BASE + i as u32,
                &p.name,
                p.name == current,
            ));
        }
    }
    rows.push(MenuRow::Separator);
    rows.push(item(SAVE, "Save current settings"));
    if !user.is_empty() {
        rows.push(MenuRow::Submenu {
            title: "Delete user preset".into(),
            rows: user
                .iter()
                .enumerate()
                .map(|(i, p)| item(DELETE_BASE + i as u32, &p.name))
                .collect(),
        });
    }
    rows
}

/// The current preset ticked, the others plain (a menu of choices, not of switches).
fn plain_or_ticked(id: u32, label: &str, on: bool) -> MenuRow {
    if on {
        ticked(id, label, true)
    } else {
        item(id, label)
    }
}

/// What the preset menu's item `id` asks for, against the lists it was built from.
pub fn preset_pick(id: u32, factory: &[HeaderPreset], user: &[HeaderPreset]) -> Option<PresetPick> {
    let at = |list: &[HeaderPreset], base: u32| list.get((id - base) as usize).cloned();
    match id {
        SAVE => Some(PresetPick::Save),
        i if i >= DELETE_BASE => at(user, DELETE_BASE).map(|p| PresetPick::Delete(p.name)),
        i if i >= USER_BASE => at(user, USER_BASE).map(PresetPick::Apply),
        i if i >= FACTORY_BASE => at(factory, FACTORY_BASE).map(PresetPick::Apply),
        _ => None,
    }
}

/// A preset chosen in the header: its name and every value it holds, as one undo step.
pub fn apply_preset(project: &mut Project, device: Uuid, preset: &HeaderPreset) {
    project.apply_device_preset(device, &preset.name, &preset.values);
}

/// What the sidechain button says -- what feeds the one input, or how many there are -- or None
/// for a device that takes no sidechain feed (no row at all).
/// A sidechain input set to listen with nothing routed in: the device hears silence and never
/// engages -- honest, but it looks broken unless the row says so (C++ `refreshSidechainWarning`).
pub fn sidechain_stranded(project: &Project, device: Uuid, inputs: &[SidechainInput]) -> bool {
    (inputs.iter().enumerate())
        .any(|(i, inp)| inp.in_use && project.device_sidechain_source(device, i as i32).is_nil())
}

pub fn sidechain_label(
    project: &Project,
    device: Uuid,
    inputs: &[SidechainInput],
) -> Option<String> {
    let stranded = sidechain_stranded(project, device, inputs);
    match inputs.len() {
        0 => None,
        1 if stranded => Some("Sidechain: none!".into()),
        1 => {
            let source = project.device_sidechain_source(device, 0);
            let name = if source.is_nil() {
                "None".to_string()
            } else {
                project.track_name(source)
            };
            Some(format!("Sidechain: {name}"))
        }
        n if stranded => Some(format!("Sidechain ({n} inputs): none!")),
        n => Some(format!("Sidechain ({n} inputs)")),
    }
}
