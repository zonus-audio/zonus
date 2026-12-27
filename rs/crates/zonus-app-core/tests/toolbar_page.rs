//! Settings > Toolbar (the C++ `ToolbarTab`): which toolbar is edited, New / Rename / Delete beside
//! it, its shown state, button mode and height, and its items with Reset to THIS toolbar's defaults;
//! a toolbar is stored only when the set differs from the shipped one.

use zonus_app_core::command_list::ListEdit;
use zonus_app_core::command_surface_defaults::{TRANSPORT_TOOLBAR_ID, default_toolbar};
use zonus_app_core::command_surfaces::{CommandItem, DisplayMode, MAIN_TOOLBAR_ID};
use zonus_app_core::commands as ids;
use zonus_app_core::dock_layout::toolbar_panel_id;
use zonus_app_core::shell_model::ShellModel;
use zonus_app_core::toolbar_page::*;
use zonus_box::Value;

fn index_of(model: &ShellModel, id: &str) -> usize {
    model.toolbars.iter().position(|t| t.id == id).unwrap()
}

#[test]
fn a_new_toolbar_is_named_given_a_slot_and_can_be_renamed_and_deleted() {
    let mut model = ShellModel::load(None);
    let mut page = ToolbarPage::new(&model);
    let names = page.view(&model, &|_| None).names;
    println!("toolbars {names:?}");
    assert_eq!(names.len(), 2);

    page.selected = index_of(&model, MAIN_TOOLBAR_ID);
    let v = page.view(&model, &|_| None);
    assert!(!v.delete_live, "the main toolbar is never deleted");

    assert_eq!(page.start_new(&model), "Toolbar");
    assert!(
        !page.finish_name(&mut model, Some("   ".into())),
        "nothing typed: nothing made"
    );
    assert_eq!(model.toolbars.len(), 2);
    page.start_new(&model);
    assert!(page.finish_name(&mut model, Some(" Edits ".into())));
    let made = model.toolbars.last().unwrap().clone();
    println!("made {:?} id {}", made.name, made.id);
    assert_eq!(made.name, "Edits");
    assert_eq!(made.id.len(), 32, "a fresh id");
    assert_eq!(made.items, [CommandItem::Spacer], "never empty");
    assert_eq!(
        page.selected,
        model.toolbars.len() - 1,
        "the new one is edited"
    );
    assert!(
        model.layout.is_shown(&toolbar_panel_id(&made.id)),
        "it has a slot"
    );
    assert!(!matches!(toolbars_value(&model), Value::Void));
    assert_eq!(
        page.start_new(&model),
        "Toolbar",
        "names already taken are skipped"
    );

    page.start_rename(&model);
    assert!(page.finish_name(&mut model, Some("Mine".into())));
    assert_eq!(model.toolbars.last().unwrap().name, "Mine");

    assert!(page.view(&model, &|_| None).delete_live);
    assert!(page.delete(&mut model));
    assert_eq!(model.toolbars.len(), 2);
    assert!(
        !model.layout.mentions_panel(&toolbar_panel_id(&made.id)),
        "no slot outlives it"
    );
    assert!(
        matches!(toolbars_value(&model), Value::Void),
        "back to the shipped set"
    );
}

#[test]
fn the_toolbars_look_and_reset_go_to_the_one_edited() {
    let mut model = ShellModel::load(None);
    let mut page = ToolbarPage::new(&model);
    page.select(&model, index_of(&model, TRANSPORT_TOOLBAR_ID));
    let transport = model.toolbars[page.selected].items.clone();

    assert!(page.set_mode(&mut model, DisplayMode::Text));
    assert!(page.set_height(&mut model, 200));
    let t = &model.toolbars[page.selected];
    assert_eq!(
        (t.display_mode, t.height),
        (DisplayMode::Text, 96),
        "held to 16..96"
    );

    page.list.selected = None;
    assert!(page.edit(&mut model, ListEdit::AddWidget("transport.cpu".into())));
    assert!(page.edit(&mut model, ListEdit::AddCommand(ids::UNDO)));
    let rows = page.view(&model, &|_| Some("x".into())).rows;
    let shown: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    println!("rows {shown:?}");
    assert!(shown.contains(&"CPU"), "a widget shows its title");

    assert!(page.edit(&mut model, ListEdit::Reset));
    assert_eq!(
        model.toolbars[page.selected].items, transport,
        "the transport's own defaults"
    );
    assert_eq!(
        model.toolbars[index_of(&model, MAIN_TOOLBAR_ID)].items,
        default_toolbar().items
    );

    assert!(page.set_shown(&mut model, false));
    let panel = toolbar_panel_id(TRANSPORT_TOOLBAR_ID);
    assert!(!model.layout.is_shown(&panel) && !model.toolbars[page.selected].visible);
    assert!(page.set_shown(&mut model, true));
    assert!(model.layout.is_shown(&panel));
}

#[test]
fn a_toolbar_the_user_made_has_no_reset() {
    let mut model = ShellModel::load(None);
    let mut page = ToolbarPage::new(&model);
    page.start_new(&model);
    page.finish_name(&mut model, Some("Mine".into()));
    let v = page.view(&model, &|_| None);
    assert!(!v.reset_live, "resetting it would wipe the user's work");
    assert!(!page.edit(&mut model, ListEdit::Reset));
}

#[test]
fn a_toolbar_stored_hidden_starts_hidden() {
    // C++ keeps a toolbar's `visible` and its dock slot in step when the toolbars are applied.
    let mut model = ShellModel::load(None);
    let mut page = ToolbarPage::new(&model);
    page.select(&model, index_of(&model, TRANSPORT_TOOLBAR_ID));
    page.set_shown(&mut model, false);
    let mut settings = model.settings.clone();
    settings.toolbars = toolbars_value(&model);
    settings.dock_layout = Value::Void;
    let again = ShellModel::from_parts(None, settings, model.keymap.clone(), model.macros.clone());
    let panel = toolbar_panel_id(TRANSPORT_TOOLBAR_ID);
    assert!(again.layout.mentions_panel(&panel), "it keeps its slot");
    assert!(!again.layout.is_shown(&panel), "but is not shown");
    assert!(again.layout.is_shown(&toolbar_panel_id(MAIN_TOOLBAR_ID)));
}

#[test]
fn a_command_row_carries_the_icon_its_button_shows() {
    // C++ draws each command's current icon in a gutter beside its row (`showIcons`).
    let mut model = ShellModel::load(None);
    let mut page = ToolbarPage::new(&model);
    page.select(&model, index_of(&model, TRANSPORT_TOOLBAR_ID));
    let items = page.list.items.clone();
    let at = |id: u32| {
        items
            .iter()
            .position(|i| *i == CommandItem::Command(id as i32))
            .unwrap()
    };
    let (start, play) = (at(ids::RETURN_TO_START.0), at(ids::TRANSPORT_PLAY_STOP.0));
    model
        .command_icons
        .set(ids::RETURN_TO_START.0 as i32, "ext:star.svg");
    model
        .command_icons
        .set(ids::TRANSPORT_PLAY_STOP.0 as i32, "none");
    let rows = page.view(&model, &|_| None).rows;
    let icons: Vec<_> = rows.iter().map(|r| r.icon.clone()).collect();
    println!("icons {icons:?}");
    assert_eq!(
        rows[start].icon.as_deref(),
        Some("ext:star.svg"),
        "the user's choice"
    );
    assert_eq!(rows[play].icon, None, "an icon cleared shows none");
    let stop = at(ids::TRANSPORT_STOP.0);
    assert_eq!(
        rows[stop].icon.as_deref(),
        Some("svg:square"),
        "the default"
    );
    for (i, it) in items.iter().enumerate() {
        if !matches!(it, CommandItem::Command(_)) {
            assert_eq!(rows[i].icon, None, "row {i} {it:?} is not a command");
        }
    }
}
