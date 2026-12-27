//! Editing a toolbar on the toolbar (the C++ `ToolbarStripEditing`): the item menu, where an item
//! lands, and the edits.

use zonus_app_core::command_surface_defaults::TRANSPORT_TOOLBAR_ID;
use zonus_app_core::command_surfaces::{CommandItem, DisplayMode, MAIN_TOOLBAR_ID};
use zonus_app_core::commands as ids;
use zonus_app_core::commands::NameContext;
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::shell_model::ShellModel;
use zonus_app_core::toolbar_strip_edit::*;

fn labels(rows: &[MenuRow]) -> Vec<String> {
    rows.iter()
        .map(|r| match r {
            MenuRow::Item { label, .. } | MenuRow::Header(label) => label.clone(),
            MenuRow::Submenu { title, .. } => format!("{title} >"),
            MenuRow::Separator => "--".into(),
        })
        .collect()
}

fn find(rows: &[MenuRow], want: &str) -> Option<u32> {
    rows.iter().find_map(|r| match r {
        MenuRow::Item { id, label, .. } if label == want => Some(*id),
        MenuRow::Submenu { rows, .. } => find(rows, want),
        _ => None,
    })
}

#[test]
fn an_item_lands_before_the_first_item_whose_middle_is_past_the_pointer() {
    // C++ `insertionIndexAt`: items 0 and 2 shown (1 is a command this build lacks), 4 items in all.
    let shown = [(0, 0.0, 20.0), (2, 20.0, 60.0)];
    let at = |x| insertion_index(&shown, 4, x);
    println!(
        "5 -> {}, 15 -> {}, 39 -> {}, 41 -> {}",
        at(5.0),
        at(15.0),
        at(39.0),
        at(41.0)
    );
    assert_eq!(at(5.0), 0, "before the first item's middle");
    assert_eq!(at(15.0), 2, "past it: before the next shown item");
    assert_eq!(at(39.0), 2);
    assert_eq!(
        at(41.0),
        4,
        "past the last middle: after the toolbar's last item"
    );
    assert_eq!(item_at(&shown, 25.0), Some(2));
    assert_eq!(item_at(&shown, 70.0), None, "the empty bar");
}

#[test]
fn the_item_menu_is_cpps() {
    let model = ShellModel::load(None);
    let ctx = NameContext::default();
    let on_item = item_menu(&model, &ctx, TRANSPORT_TOOLBAR_ID, true);
    let l = labels(&on_item);
    println!("{l:?}");
    assert_eq!(
        l,
        [
            "Add Command >",
            "Add Widget >",
            "Add Separator",
            "Add Flexible Space",
            "--",
            "Remove from Toolbar",
            "--",
            "Toolbar buttons",
            "Icon + Text",
            "Icon",
            "Text",
            "--",
            "Customize Toolbar\u{2026}",
        ]
    );
    let ticked: Vec<_> = on_item
        .iter()
        .filter_map(|r| match r {
            MenuRow::Item {
                label,
                checked: Some(true),
                ..
            } => Some(label.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(ticked, ["Icon"], "the transport shows icons only");
    let bar = labels(&item_menu(&model, &ctx, TRANSPORT_TOOLBAR_ID, false));
    assert!(
        !bar.contains(&"Remove from Toolbar".to_string()),
        "nothing to remove on the bar"
    );
    let MenuRow::Submenu { rows, .. } = &on_item[0] else {
        panic!("Add Command")
    };
    let cats = labels(rows);
    println!("categories {cats:?}");
    assert!(cats.len() > 3, "commands by category");
    assert!(find(&on_item, "Undo").is_some());
}

#[test]
fn the_menu_inserts_where_it_was_opened_removes_and_sets_the_mode() {
    let mut model = ShellModel::load(None);
    let ctx = NameContext::default();
    let rows = item_menu(&model, &ctx, MAIN_TOOLBAR_ID, true);
    let main = || MAIN_TOOLBAR_ID;
    let items = |m: &ShellModel| m.toolbar(main()).unwrap().items.clone();
    let before = items(&model);

    let undo = find(&rows, "Undo").unwrap();
    let e = menu_choice(main(), Some(1), 1, undo).unwrap();
    assert!(apply(&mut model, &e));
    assert_eq!(
        items(&model)[1],
        CommandItem::Command(ids::UNDO.0 as i32),
        "at the pointer"
    );
    assert_eq!(items(&model).len(), before.len() + 1);

    let sep = find(&rows, "Add Separator").unwrap();
    assert!(apply(
        &mut model,
        &menu_choice(main(), None, 0, sep).unwrap()
    ));
    assert_eq!(items(&model)[0], CommandItem::Separator);
    let spacer = find(&rows, "Add Flexible Space").unwrap();
    assert!(apply(
        &mut model,
        &menu_choice(main(), None, 999, spacer).unwrap()
    ));
    assert_eq!(
        items(&model).last(),
        Some(&CommandItem::Spacer),
        "past the end: the end"
    );

    let tempo = find(&rows, "Tempo").unwrap();
    assert!(apply(
        &mut model,
        &menu_choice(main(), None, 0, tempo).unwrap()
    ));
    assert_eq!(
        items(&model)[0],
        CommandItem::Widget("transport.tempo".into())
    );

    let remove = find(&rows, "Remove from Toolbar").unwrap();
    assert_eq!(
        menu_choice(main(), None, 0, remove),
        None,
        "no item: nothing removed"
    );
    assert!(apply(
        &mut model,
        &menu_choice(main(), Some(0), 0, remove).unwrap()
    ));
    assert_eq!(items(&model)[0], CommandItem::Separator);

    let text = find(&rows, "Text").unwrap();
    let e = menu_choice(main(), None, 0, text).unwrap();
    assert!(apply(&mut model, &e));
    assert_eq!(
        model.toolbar(main()).unwrap().display_mode,
        DisplayMode::Text
    );
    assert!(!apply(&mut model, &e), "already so: no change");

    let customize = find(&rows, "Customize Toolbar\u{2026}").unwrap();
    let e = menu_choice(main(), None, 0, customize).unwrap();
    assert_eq!(
        e,
        StripEdit::Customize {
            toolbar: main().into()
        }
    );
    assert!(!apply(&mut model, &e));
}

#[test]
fn a_dragged_item_moves_or_is_copied_between_toolbars() {
    let mut model = ShellModel::load(None);
    let t = |m: &ShellModel, id: &str| m.toolbar(id).unwrap().items.clone();
    let (main0, transport0) = (t(&model, MAIN_TOOLBAR_ID), t(&model, TRANSPORT_TOOLBAR_ID));
    let from = ToolbarItemDrag {
        toolbar: TRANSPORT_TOOLBAR_ID.into(),
        index: 0,
    };
    let moving = transport0[0].clone();
    let copy = StripEdit::Move {
        from: from.clone(),
        to_toolbar: MAIN_TOOLBAR_ID.into(),
        to: 0,
        copy: true,
    };
    assert!(apply(&mut model, &copy));
    assert_eq!(t(&model, MAIN_TOOLBAR_ID)[0], moving);
    assert_eq!(
        t(&model, TRANSPORT_TOOLBAR_ID),
        transport0,
        "a copy leaves it"
    );
    let mv = StripEdit::Move {
        from,
        to_toolbar: TRANSPORT_TOOLBAR_ID.into(),
        to: 3,
        copy: false,
    };
    assert!(apply(&mut model, &mv));
    let after = t(&model, TRANSPORT_TOOLBAR_ID);
    println!("{:?} -> {:?}", &transport0[..4], &after[..4]);
    assert_eq!(after[2], moving, "within a bar: before what was at 3");
    assert_eq!(after.len(), transport0.len());
    assert_eq!(t(&model, MAIN_TOOLBAR_ID).len(), main0.len() + 1);
}
