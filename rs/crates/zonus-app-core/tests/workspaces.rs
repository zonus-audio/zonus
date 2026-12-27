//! View > Workspaces (C++ `saveWorkspace`, `applyWorkspace`): the menu's ids, a name kept or
//! replaced, and a workspace's layout put back whole -- toolbars following it, one made since
//! keeping its own switch.

use zonus_app_core::command_surfaces::ToolbarSpec;
use zonus_app_core::dock_layout::{self as dl, toolbar_panel_id};
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::shell_model::ShellModel;
use zonus_app_core::ui_settings::UiSettings;
use zonus_app_core::workspaces::{self, WorkspaceChoice};

fn labels(rows: &[MenuRow]) -> Vec<String> {
    rows.iter()
        .map(|r| match r {
            MenuRow::Item { label, .. } => label.clone(),
            MenuRow::Separator => "-".into(),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn the_menu_lists_the_names_before_save_and_a_name_is_kept_or_replaced() {
    let mut s = UiSettings::default();
    assert_eq!(labels(&workspaces::rows(&s)), ["Save Workspace..."]);
    assert!(
        !workspaces::save(&mut s, "  ", zonus_box::Value::Void),
        "no name, nothing kept"
    );
    assert!(workspaces::save(&mut s, " Mix ", zonus_box::Value::Int(1)));
    assert!(workspaces::save(&mut s, "Edit", zonus_box::Value::Int(2)));
    assert!(workspaces::save(&mut s, "Mix", zonus_box::Value::Int(3)));
    let kept: Vec<_> = (s.workspaces.iter())
        .map(|w| (w.name.as_str(), w.dock_layout.to_int()))
        .collect();
    assert_eq!(
        kept,
        [("Mix", 3), ("Edit", 2)],
        "trimmed; the same name replaced in place"
    );
    let rows = workspaces::rows(&s);
    assert_eq!(labels(&rows), ["Mix", "Edit", "-", "Save Workspace..."]);
    let ids: Vec<_> = (rows.iter())
        .filter_map(|r| match r {
            MenuRow::Item { id, .. } => workspaces::choice_of(*id),
            _ => None,
        })
        .collect();
    assert_eq!(
        ids,
        [
            WorkspaceChoice::Apply(0),
            WorkspaceChoice::Apply(1),
            WorkspaceChoice::Save
        ]
    );
    assert_eq!(workspaces::choice_of(1), None, "a command's id is not one");
}

#[test]
fn applying_puts_the_layout_back_and_a_newer_toolbar_keeps_its_switch() {
    let mut m = ShellModel::load(None);
    let was_shown = m.layout.is_shown(dl::BROWSER);
    let snap = workspaces::snapshot(&m);
    assert!(workspaces::save(&mut m.settings, "Start", snap));
    assert!(!workspaces::apply(&mut m, 1), "no such workspace");

    m.layout.toggle_panel_shown(dl::BROWSER);
    let first = toolbar_panel_id(&m.toolbars[0].id);
    m.layout.remove_panel(&first);
    m.toolbars[0].visible = false;
    // A toolbar made after the workspace was saved, and hidden.
    m.toolbars.push(ToolbarSpec {
        id: "late".into(),
        name: "Late".into(),
        visible: false,
        ..Default::default()
    });

    assert!(workspaces::apply(&mut m, 0));
    assert_eq!(
        m.layout.is_shown(dl::BROWSER),
        was_shown,
        "the Browser back"
    );
    assert!(
        m.layout.is_shown(&first) && m.toolbars[0].visible,
        "{first} back"
    );
    let late = toolbar_panel_id("late");
    assert!(
        m.layout.mentions_panel(&late)
            && !m.layout.is_shown(&late)
            && !m.toolbars.last().unwrap().visible,
        "the newer toolbar has a slot and stays hidden"
    );
}
