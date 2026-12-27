//! View > Workspaces driven as the app is (C++ `saveWorkspace`, `applyWorkspace`): Save
//! Workspace... asks a name and keeps the layout in `ui.json`; the workspace is then listed in the
//! menu, and choosing it puts the layout back, toolbars included; saving under the same name
//! replaces it.

use super::*;
use zonus_app_core::dock_layout::{self as dl, toolbar_panel_id};
use zonus_app_core::ui_settings::UiSettings;

fn open_workspaces(f: &mut Fixture) {
    f.h.click_on(Role::MenuItem, Some("View"));
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Workspaces"));
    f.deliver();
}

fn save_as(f: &mut Fixture, name: &str) {
    open_workspaces(f);
    f.h.click_on(Role::MenuItem, Some("Save Workspace..."));
    f.deliver();
    assert!(f.app.workspace_prompt.is_some(), "the name is asked");
    f.h.type_text(name);
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    assert!(f.app.workspace_prompt.is_none());
}

#[test]
fn a_saved_workspace_is_listed_and_puts_the_layout_back() {
    let dir = std::env::temp_dir().join(format!("zonus-workspaces-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    f.app.model.dir = Some(dir.clone());
    f.h.frame();

    // Nothing saved yet: Save Workspace... alone.
    open_workspaces(&mut f);
    assert!(
        f.h.access()
            .find(Role::MenuItem, Some("Save Workspace..."))
            .is_some()
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();

    let browser_was = f.app.model.layout.is_shown(dl::BROWSER);
    save_as(&mut f, "Mixing");
    let kept = UiSettings::load(&dir).0.workspaces;
    assert_eq!(
        kept.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(),
        ["Mixing"],
        "kept in ui.json"
    );

    // The layout changed: the Browser toggled, the first toolbar hidden.
    f.app.model.layout.toggle_panel_shown(dl::BROWSER);
    let bar = toolbar_panel_id(&f.app.model.toolbars[0].id);
    assert!(
        f.app.model.layout.is_shown(&bar),
        "{bar} shown at the start"
    );
    f.app.model.layout.remove_panel(&bar);
    f.app.model.toolbars[0].visible = false;
    f.with(|a, h| a.sync_windows(h));
    assert_ne!(f.app.model.layout.is_shown(dl::BROWSER), browser_was);

    open_workspaces(&mut f);
    f.h.click_on(Role::MenuItem, Some("Mixing"));
    f.deliver();
    assert_eq!(
        f.app.model.layout.is_shown(dl::BROWSER),
        browser_was,
        "the Browser as the workspace had it"
    );
    assert!(f.app.model.layout.is_shown(&bar), "{bar} shown again");
    assert!(f.app.model.toolbars[0].visible, "its switch follows");

    // The same name again replaces it; another name is added after it.
    save_as(&mut f, "Mixing");
    save_as(&mut f, "Editing");
    let names: Vec<String> = (UiSettings::load(&dir).0.workspaces.into_iter())
        .map(|w| w.name)
        .collect();
    assert_eq!(names, ["Mixing", "Editing"]);
    let _ = std::fs::remove_dir_all(&dir);
}
