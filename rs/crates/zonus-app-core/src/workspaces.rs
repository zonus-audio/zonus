//! View > Workspaces (C++ `MainComponent::saveWorkspace`, `applyWorkspace`, the `kPhWorkspaces`
//! section): named snapshots of the whole dock layout, kept in `ui.json` (`UiSettings::workspaces`),
//! listed by name with Save Workspace... after them. Saving under a name that exists replaces it.

use zonus_box::Value;

use crate::dock_layout::{DockLayout, toolbar_panel_id};
use crate::fx_track_panels::FxTrackPanels;
use crate::menu_rows::{MenuRow, item};
use crate::shell_model::{ShellModel, slot_toolbars};
use crate::ui_settings::{NamedWorkspace, UiSettings};

/// Save Workspace...; a workspace is `WORKSPACE_BASE + index`.
pub const WORKSPACE_SAVE: u32 = 0xF530_0000;
pub const WORKSPACE_BASE: u32 = 0xF530_0001;
/// The most the menu lists.
const MAX: u32 = 0xFFFF;

/// The name Save Workspace... offers (C++'s).
pub const DEFAULT_NAME: &str = "My Workspace";

/// What a Workspaces menu item asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceChoice {
    Save,
    Apply(usize),
}

pub fn choice_of(id: u32) -> Option<WorkspaceChoice> {
    match id {
        WORKSPACE_SAVE => Some(WorkspaceChoice::Save),
        i if (WORKSPACE_BASE..WORKSPACE_BASE + MAX).contains(&i) => {
            Some(WorkspaceChoice::Apply((i - WORKSPACE_BASE) as usize))
        }
        _ => None,
    }
}

/// The Workspaces submenu's rows: every saved workspace by name, then Save Workspace....
pub fn rows(settings: &UiSettings) -> Vec<MenuRow> {
    let mut rows: Vec<MenuRow> = (settings.workspaces.iter().enumerate())
        .map(|(i, w)| item(WORKSPACE_BASE + i as u32, &w.name))
        .collect();
    if !rows.is_empty() {
        rows.push(MenuRow::Separator);
    }
    rows.push(item(WORKSPACE_SAVE, "Save Workspace..."));
    rows
}

/// `layout` kept as workspace `name` (trimmed): replacing one of that name, else added. False for
/// an empty name, which keeps nothing.
pub fn save(settings: &mut UiSettings, name: &str, layout: Value) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    match settings.workspaces.iter_mut().find(|w| w.name == name) {
        Some(w) => w.dock_layout = layout,
        None => settings.workspaces.push(NamedWorkspace {
            name: name.to_string(),
            dock_layout: layout,
        }),
    }
    true
}

/// The layout as it is now, for a workspace (C++ `layoutForSaving`): no panel opened on a track
/// or a device, which would name a box of this project only.
pub fn snapshot(model: &ShellModel) -> Value {
    FxTrackPanels::layout_for_saving(&model.layout).to_value()
}

/// Workspace `index`'s layout made the dock's (C++ `applyWorkspace`), whole: every window, what is
/// floating and what is closed. A toolbar shows as the workspace had it -- one made since it was
/// saved keeps its own switch -- and its `visible` follows. False when there is no such workspace
/// or it holds no layout, which changes nothing.
pub fn apply(model: &mut ShellModel, index: usize) -> bool {
    let Some(saved) = (model.settings.workspaces.get(index))
        .map(|w| &w.dock_layout)
        .filter(|v| v.is_object())
    else {
        return false;
    };
    let mut layout = FxTrackPanels::layout_for_saving(&DockLayout::from_value(saved));
    if layout.windows.is_empty() {
        return false;
    }
    let newer: Vec<String> = (model.toolbars.iter())
        .map(|t| toolbar_panel_id(&t.id))
        .filter(|p| !layout.mentions_panel(p))
        .collect();
    slot_toolbars(&mut layout, &model.toolbars);
    for t in &mut model.toolbars {
        let panel = toolbar_panel_id(&t.id);
        if newer.contains(&panel) {
            if !t.visible {
                layout.remove_panel(&panel);
            }
        } else {
            t.visible = layout.is_shown(&panel);
        }
    }
    layout.normalize();
    model.layout = layout;
    true
}
