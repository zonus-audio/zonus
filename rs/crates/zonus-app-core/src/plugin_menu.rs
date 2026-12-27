//! The Plug-in menu's lists (C++ `MainComponentMenu`'s device-list, plug-in-list and
//! instrument-on-new-track sections, and `MainComponentFx`'s `addDeviceToSelectedTrack`,
//! `addPluginToSelectedTrack`, `insertInstrumentOnNewTrack`): the built-in devices under "Built-in",
//! the scanned plug-ins in a "Third-party" submenu with instruments and effects headed apart, and
//! the scanned instruments each on a track of its own. A choice is placed in the chain by its role,
//! so an effect lands behind an instrument and an arpeggiator in front of it.

use zonus_box::Uuid;
use zonus_model::fx_role::{role_of_category, role_of_declared};
use zonus_model::plugin::PluginRef;
use zonus_model::project::Project;

use crate::menu_rows::{MenuRow, item, item_if};
use crate::preset_catalog::DeviceInfo;

/// The section keys of the menu bar's spec (`command_surfaces::PH_*`).
pub use crate::command_surfaces::{PH_DEVICE_LIST, PH_INSTRUMENT_ON_NEW_TRACK, PH_PLUGIN_LIST};

/// Menu ids: a built-in at `DEVICE_BASE + index`, a plug-in at `PLUGIN_BASE + index`, an
/// instrument on a new track at `NEW_INSTRUMENT_BASE + index` (indexes into the lists).
pub const DEVICE_BASE: u32 = 0xFFFC_0000;
pub const PLUGIN_BASE: u32 = 0xFFFC_4000;
pub const NEW_INSTRUMENT_BASE: u32 = 0xFFFC_8000;
const SPAN: u32 = 0x4000;

/// A scanned plug-in as the menu lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostedEntry {
    pub plugin: PluginRef,
    /// The format as a person reads it: "VST3", "AudioUnit".
    pub format: String,
    pub instrument: bool,
}

/// What the lists are made from: set by the app when the device library or the scan changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginMenu {
    pub built_in: Vec<DeviceInfo>,
    pub hosted: Vec<HostedEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginMenuChoice {
    AddDevice(DeviceInfo),
    AddPlugin(HostedEntry),
    InstrumentOnNewTrack(HostedEntry),
}

fn named(e: &HostedEntry) -> String {
    format!("{} ({})", e.plugin.name, e.format)
}

/// The rows of section `key`; None for a key that is not this menu's.
pub fn placeholder_rows(key: &str, menu: &PluginMenu) -> Option<Vec<MenuRow>> {
    match key {
        PH_DEVICE_LIST => {
            // A section header rather than a submenu: naming the group should not cost the
            // commonest action an extra click. Empty without a device library, honestly.
            if menu.built_in.is_empty() {
                return Some(Vec::new());
            }
            let mut rows = vec![MenuRow::Header("Built-in".into())];
            rows.extend(menu.built_in.iter().enumerate().map(|(i, d)| {
                item(
                    DEVICE_BASE + i as u32,
                    &format!("Add {} to selected track", d.name),
                )
            }));
            Some(rows)
        }
        PH_PLUGIN_LIST => {
            if menu.hosted.is_empty() {
                return Some(Vec::new());
            }
            let mut sub = Vec::new();
            for (instruments, title) in [(true, "Instruments"), (false, "Effects")] {
                let group: Vec<MenuRow> = (menu.hosted.iter().enumerate())
                    .filter(|(_, e)| e.instrument == instruments)
                    .map(|(i, e)| item(PLUGIN_BASE + i as u32, &named(e)))
                    .collect();
                if !group.is_empty() {
                    sub.push(MenuRow::Header(title.into()));
                    sub.extend(group);
                }
            }
            Some(vec![MenuRow::Submenu {
                title: "Third-party".into(),
                rows: sub,
            }])
        }
        PH_INSTRUMENT_ON_NEW_TRACK => {
            let rows: Vec<MenuRow> = (menu.hosted.iter().enumerate())
                .filter(|(_, e)| e.instrument)
                .map(|(i, e)| item(NEW_INSTRUMENT_BASE + i as u32, &named(e)))
                .collect();
            // Offered even when empty, with the reason in its place: a missing item reads as a
            // missing feature, a disabled one that says why sends you to the scan.
            Some(if rows.is_empty() {
                vec![item_if(
                    NEW_INSTRUMENT_BASE + SPAN - 1,
                    "Insert Virtual Instrument on New Track (no instruments scanned)",
                    false,
                )]
            } else {
                vec![MenuRow::Submenu {
                    title: "Insert Virtual Instrument on New Track".into(),
                    rows,
                }]
            })
        }
        _ => None,
    }
}

/// What menu id `id` chose; None for an id that is not this menu's.
pub fn choice_of(id: u32, menu: &PluginMenu) -> Option<PluginMenuChoice> {
    let at = |base: u32| {
        id.checked_sub(base)
            .filter(|i| *i < SPAN)
            .map(|i| i as usize)
    };
    if let Some(i) = at(DEVICE_BASE) {
        return menu
            .built_in
            .get(i)
            .cloned()
            .map(PluginMenuChoice::AddDevice);
    }
    if let Some(i) = at(PLUGIN_BASE) {
        return menu.hosted.get(i).cloned().map(PluginMenuChoice::AddPlugin);
    }
    at(NEW_INSTRUMENT_BASE)
        .and_then(|i| menu.hosted.get(i).cloned())
        .filter(|e| e.instrument)
        .map(PluginMenuChoice::InstrumentOnNewTrack)
}

/// Whether menu id `id` is one of this menu's (chosen or not).
pub fn is_plugin_menu_id(id: u32) -> bool {
    (DEVICE_BASE..NEW_INSTRUMENT_BASE + SPAN).contains(&id)
}

/// The choice done: a device added to `track` where its role puts it, or a new instrument track.
/// The new device box (on the new track for an instrument); nil when nothing was made -- no track
/// selected for an add. One undo step.
pub fn perform(project: &mut Project, track: Uuid, choice: &PluginMenuChoice) -> Uuid {
    match choice {
        PluginMenuChoice::AddDevice(d) => {
            if project.caps(track).is_none() {
                return Uuid::nil();
            }
            let (anchor, placement) =
                project.insert_placement_for(track, role_of_category(&d.category));
            project.add_effect_at(track, &d.id, anchor, placement, Uuid::nil())
        }
        PluginMenuChoice::AddPlugin(e) => {
            if project.caps(track).is_none() {
                return Uuid::nil();
            }
            let role = role_of_declared(e.instrument, false, false);
            let (anchor, placement) = project.insert_placement_for(track, role);
            project.add_plugin_effect_at(track, &e.plugin, anchor, placement, Uuid::nil())
        }
        PluginMenuChoice::InstrumentOnNewTrack(e) => {
            let t = project.add_instrument_track(&e.plugin);
            project
                .effect_ids(t)
                .first()
                .copied()
                .unwrap_or(Uuid::nil())
        }
    }
}
