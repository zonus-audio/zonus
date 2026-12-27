//! Settings > Menus and Settings > Context Menus (the C++ `MenusTab`, `ContextMenusTab`): which
//! menu is edited, edits written into the shell model at once and cleaned of unknown commands,
//! Reset to that menu's defaults, and a surface stored only when it differs from the defaults.

use zonus_app_core::command_list::ListEdit;
use zonus_app_core::command_surface_defaults::default_menu_bar;
use zonus_app_core::command_surfaces::CommandItem;
use zonus_app_core::commands as ids;
use zonus_app_core::shell_model::ShellModel;
use zonus_app_core::surface_page::*;
use zonus_box::Value;

fn cmd(id: ids::CommandId) -> CommandItem {
    CommandItem::Command(id.0 as i32)
}

#[test]
fn the_menus_page_edits_the_chosen_menu_and_resets_it_to_its_defaults() {
    let mut model = ShellModel::load(None);
    let mut page = SurfacePage::new(Surface::MenuBar, &model);
    let titles = page.choices(&model);
    println!("menus: {titles:?}");
    assert_eq!(
        titles,
        default_menu_bar()
            .menus
            .iter()
            .map(|m| m.title.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(page.scope, 0);
    assert_eq!(page.list.items, model.menu_bar.menus[0].items);

    page.select(&model, 1);
    let second = model.menu_bar.menus[1].items.clone();
    assert_eq!(page.list.items, second, "the second menu's items");
    page.list.selected = None;
    assert!(page.edit(&mut model, ListEdit::AddCommand(ids::UNDO)));
    assert_eq!(
        model.menu_bar.menus[1].items.last(),
        Some(&cmd(ids::UNDO)),
        "added at the end, in the model"
    );
    assert_eq!(
        model.menu_bar.menus[0].items,
        default_menu_bar().menus[0].items,
        "the other menu untouched"
    );
    assert!(
        !matches!(menu_bar_value(&model.menu_bar), Value::Void),
        "customised: stored"
    );

    page.list.selected = Some(0);
    assert!(page.edit(&mut model, ListEdit::Down));
    assert_eq!(
        page.list.selected,
        Some(1),
        "the selection moves with its row"
    );
    assert_eq!(model.menu_bar.menus[1].items[1], second[0]);

    assert!(page.edit(&mut model, ListEdit::Reset));
    assert_eq!(
        model.menu_bar.menus[1].items, second,
        "Reset hands back this menu's defaults"
    );
    assert!(
        matches!(menu_bar_value(&model.menu_bar), Value::Void),
        "back to the defaults: not stored"
    );
}

#[test]
fn the_context_menus_page_edits_one_scope_and_drops_unknown_commands() {
    let mut model = ShellModel::load(None);
    let mut page = SurfacePage::new(Surface::ContextMenus, &model);
    assert_eq!(page.choices(&model), ["Clip", "Comp", "Track", "Mixer"]);
    assert!(
        page.list.items.is_empty(),
        "empty by default: the menus are unchanged"
    );
    assert!(page.reset_enabled(), "Reset empties a section");

    page.select(&model, 2);
    assert!(page.edit(&mut model, ListEdit::AddCommand(ids::UNDO)));
    // An added separator leaves the selection where it was (C++): appended with none.
    page.list.selected = None;
    assert!(page.edit(&mut model, ListEdit::AddSeparator));
    // A command this build does not know, as a newer build's file could hold.
    page.list.items.push(CommandItem::Command(999_999));
    assert!(page.edit(&mut model, ListEdit::AddCommand(ids::REDO)));
    println!("track section: {:?}", model.context_menus.track);
    assert_eq!(
        model.context_menus.track,
        [cmd(ids::UNDO), CommandItem::Separator, cmd(ids::REDO)]
    );
    assert_eq!(
        page.list.items, model.context_menus.track,
        "the page shows what the model holds"
    );
    assert!(model.context_menus.clip.is_empty() && model.context_menus.mixer.is_empty());
    assert!(!matches!(
        context_menus_value(&model.context_menus),
        Value::Void
    ));

    page.select(&model, 0);
    assert!(page.list.items.is_empty(), "Clip's own list");
    page.select(&model, 2);
    assert!(page.edit(&mut model, ListEdit::Reset));
    assert!(model.context_menus.track.is_empty());
    assert!(matches!(
        context_menus_value(&model.context_menus),
        Value::Void
    ));
}

#[test]
fn a_page_loads_before_it_can_write() {
    // The C++ Toolbar tab once wrote an empty list over the main toolbar because it had not loaded
    // yet; a page is made from the model, so its first edit starts from what is there.
    let mut model = ShellModel::load(None);
    let before = model.menu_bar.menus[0].items.clone();
    let mut page = SurfacePage::new(Surface::MenuBar, &model);
    page.list.selected = Some(before.len() - 1);
    assert!(page.edit(&mut model, ListEdit::AddSeparator));
    assert_eq!(model.menu_bar.menus[0].items.len(), before.len() + 1);
    assert_eq!(model.menu_bar.menus[0].items[..before.len()], before[..]);
}
