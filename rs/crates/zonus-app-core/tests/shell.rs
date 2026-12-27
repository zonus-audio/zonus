//! The shell's model: the toolbar rows taken off the window's column and the dock's paths and
//! ratios translated back, what the dock's gestures do to the layout (the C++ `DockManager`), and
//! the menus and toolbars as data.

use zonus_app_core::command_surfaces::DisplayMode;
use zonus_app_core::commands::{self, NameContext};
use zonus_app_core::dock_layout::*;
use zonus_app_core::dock_manager::{DropZone, default_side_for, node_at};
use zonus_app_core::shell_model::{MenuEntry, ShellModel, ToolbarEntry};

fn panels(n: &DockNode) -> Vec<String> {
    let mut v = Vec::new();
    n.collect_panels(&mut v);
    v
}

#[test]
fn the_docks_gestures_edit_the_layout_as_the_cpp_dock_manager_does() {
    let mut l = DockLayout::default_layout();
    // Routing onto the Mixer's centre: a tab, active.
    assert!(l.perform_drop(ROUTING, MIXER, DropZone::Centre));
    assert_eq!(
        l.windows[0]
            .root
            .clone()
            .find_tab_group_containing(MIXER)
            .map(|n| n.clone()),
        Some(DockNode::tabs(&[MIXER, ROUTING], 1))
    );
    // FX onto the Arrangement's left edge: a split, FX first.
    assert!(l.perform_drop(FX, ARRANGEMENT, DropZone::Left));
    let content = node_at(&l.windows[0].root, &[2]).unwrap();
    assert_eq!(
        panels(content)[..2],
        [FX.to_string(), ARRANGEMENT.to_string()]
    );
    // Never the Arrangement; never a lone panel onto its own centre.
    assert!(!l.perform_drop(ARRANGEMENT, MIXER, DropZone::Left));
    assert!(!l.perform_drop(FX, FX, DropZone::Centre));
    assert_eq!(l.count_panel(FX), 1);

    // Shown and hidden from the View menu: back at its default side.
    assert!(l.toggle_panel_shown(MIXER));
    assert!(!l.is_shown(MIXER) && l.closed_panels.contains(&MIXER.to_string()));
    assert!(l.toggle_panel_shown(MIXER));
    assert!(l.is_shown(MIXER));
    let DockNode::Split {
        orientation,
        ratios,
        children,
    } = &l.windows[0].root
    else {
        panic!()
    };
    assert_eq!(*orientation, Orientation::Vertical);
    assert_eq!(panels(children.last().unwrap()), [MIXER]);
    assert!(
        (ratios.last().unwrap() - 0.28).abs() < 1e-9,
        "a row at the bottom takes 28 %: {ratios:?}"
    );
    assert!(l.show_panel(BROWSER));
    assert_eq!(default_side_for(BROWSER), DropZone::Right);
    assert_eq!(default_side_for("toolbar:main"), DropZone::Top);

    // Floated into a window of its own and back.
    assert!(l.toggle_panel_float(INSPECTOR, "w1", [10, 20, 100, 100]));
    assert!(
        l.is_shown(INSPECTOR),
        "showing a closed panel by floating it"
    );
    assert!(l.is_floating(INSPECTOR));
    let w = l.windows.iter().find(|w| w.id == "w1").unwrap();
    assert_eq!((w.w, w.h), (240, 160), "at least 240x160");
    assert_eq!(l.panels_in_window("w1"), [INSPECTOR]);
    assert!(l.toggle_panel_float(INSPECTOR, "w2", [0, 0, 300, 300]));
    assert!(
        !l.is_floating(INSPECTOR) && l.windows.len() == 1,
        "the emptied window is gone"
    );

    // Into a floating window's wall: dragging its only panel out cannot lose the window it goes to.
    assert!(l.detach_to_new_window(BROWSER, "w3", [0, 0, 400, 300], false));
    assert!(l.dock_to_window_edge("w3", INSPECTOR, DropZone::Bottom));
    assert_eq!(l.panels_in_window("w3"), [BROWSER, INSPECTOR]);
    assert!(l.dock_to_window_edge("w3", BROWSER, DropZone::Top));
    assert_eq!(l.count_panel(BROWSER), 1);
    assert!(l.is_shown(BROWSER));

    // Tabs and dividers, by window and path.
    let mut l = DockLayout::default_layout();
    l.perform_drop(ROUTING, FX, DropZone::Centre);
    let path = [2, 1];
    assert!(l.set_active_tab(MAIN_WINDOW, &path, 0));
    assert!(!l.set_active_tab(MAIN_WINDOW, &path, 5));
    assert!(l.set_split_ratios(MAIN_WINDOW, &[2], &[0.7, 0.3]));
    assert!(
        !l.set_split_ratios(MAIN_WINDOW, &[2], &[1.0]),
        "one ratio per child"
    );

    // A panel docked behind another's tab, brought into view: its tab shown, its window named.
    let active = |l: &DockLayout| match node_at(&l.windows[0].root, &path) {
        Some(DockNode::Tabs { panels, active }) => panels[*active as usize].clone(),
        _ => String::new(),
    };
    assert_eq!(active(&l), FX, "the routing panel is behind the FX panel");
    assert_eq!(
        l.reveal_panel(ROUTING),
        Some((MAIN_WINDOW.to_string(), true))
    );
    assert_eq!(active(&l), ROUTING);
    assert_eq!(
        l.reveal_panel(ROUTING),
        Some((MAIN_WINDOW.to_string(), false)),
        "already in view"
    );
    assert!(l.detach_to_new_window(BROWSER, "w9", [0, 0, 400, 300], false));
    assert_eq!(l.reveal_panel(BROWSER), Some(("w9".to_string(), false)));
    assert_eq!(l.reveal_panel("dev:nothing"), None, "shown nowhere");
}

#[test]
fn the_menus_and_toolbars_are_named_as_the_app_names_them() {
    let m = ShellModel::load(None);
    let ctx = NameContext::default();
    let menus = m.menus(&ctx);
    let titles: Vec<&str> = menus.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(
        titles,
        [
            "File",
            "Edit",
            "Track",
            "Plug-in",
            "Transport",
            "View",
            "Help"
        ]
    );
    let file = &menus[0].1;
    let MenuEntry::Command {
        label,
        keys,
        checked,
        ..
    } = &file[1]
    else {
        panic!("{:?}", file[1])
    };
    assert_eq!(*checked, None, "Open does not tick");
    assert_eq!(label, "Open...");
    assert_eq!(
        keys.first().map(|k| k.description()).as_deref(),
        Some("command + O")
    );
    assert!(file.contains(&MenuEntry::Placeholder("recentProjects".into())));
    let edit = &menus[1].1;
    assert!(edit.iter().any(|e| matches!(e, MenuEntry::Submenu { title, entries } if title == "Clip" && entries.len() == 10)));

    // Every toolbar has its slot in the layout; the transport is icons-only, Main shows text.
    let mut toolbars = Vec::new();
    m.layout.windows[0].root.collect_panels(&mut toolbars);
    toolbars.retain(|p| is_toolbar_panel_id(p));
    assert_eq!(toolbars, ["toolbar:transport", "toolbar:main"]);
    assert!(m.panel_info("toolbar:main").unwrap().bar && !m.panel_info(MIXER).unwrap().bar);
    let transport = m.toolbar("transport").unwrap();
    let items = m.toolbar_entries(transport, &ctx);
    assert!(
        matches!(&items[2], ToolbarEntry::Command { label, icon: Some(i), display: DisplayMode::Icon, .. } if label == "Play / Pause" && i == "svg:play"),
        "{:?}",
        items[2]
    );
    assert!(items.contains(&ToolbarEntry::Widget("transport.position".into())));
    let main = m.toolbar("main").unwrap();
    assert!(
        matches!(&m.toolbar_entries(main, &ctx)[0], ToolbarEntry::Command { label, display: DisplayMode::IconAndText, tooltip, key: Some(k), icon: Some(i), .. } if label == "Undo" && tooltip == "Undo" && k.description() == "command + Z" && i == "svg:undo-2")
    );

    // A command's state names it.
    let ripple = NameContext {
        ripple_mode: 2,
        ..Default::default()
    };
    assert_eq!(
        m.command_name(commands::CYCLE_RIPPLE_MODE, &ripple)
            .unwrap()
            .0,
        "Ripple Edit: All Tracks"
    );
}

#[test]
fn every_panel_has_its_title() {
    let m = ShellModel::load(None);
    for id in m.panel_ids() {
        assert!(m.panel_info(&id).is_some(), "{id}");
    }
    let a = m.panel_info(ARRANGEMENT).unwrap();
    assert!(a.central && !a.closable);
    assert_eq!(m.panel_info(SEND_MATRIX).unwrap().title, "Routing Matrix");
    assert!(
        !m.panel_info("toolbar:main").unwrap().closable,
        "the main toolbar stays"
    );
    assert_eq!(
        m.panel_info("toolbar:transport").unwrap().title,
        "Transport"
    );
    assert!(m.panel_info("nothing").is_none());
}

#[test]
fn a_view_command_shows_its_panel_and_ticks_while_it_is_shown() {
    use zonus_app_core::shell_model::panel_for_command;
    let mut m = ShellModel::load(None);
    let ctx = NameContext::default();
    let mixer_ticked = |m: &ShellModel| {
        m.menus(&ctx)[5].1.iter().any(|e| matches!(e, MenuEntry::Command { id, checked: Some(true), .. } if *id == commands::SHOW_MIXER))
    };
    assert_eq!(panel_for_command(commands::SHOW_MIXER), Some(MIXER));
    assert_eq!(
        panel_for_command(commands::SHOW_SEND_MATRIX),
        Some(SEND_MATRIX)
    );
    assert_eq!(panel_for_command(commands::UNDO), None);
    assert!(mixer_ticked(&m));
    assert!(m.layout.toggle_panel_shown(MIXER));
    assert!(!mixer_ticked(&m));
}

#[test]
fn a_users_icon_choice_wins_and_none_clears_it() {
    use zonus_app_core::command_icons::CommandIconMap;
    let mut m = ShellModel::load(None);
    let mut icons = CommandIconMap::default();
    icons.set(commands::UNDO.0 as i32, "svg:rotate-cw");
    icons.set(commands::REDO.0 as i32, "none");
    m.command_icons = icons;
    let main = m.toolbar("main").unwrap().clone();
    let items = m.toolbar_entries(&main, &NameContext::default());
    let icon = |i: usize| match &items[i] {
        ToolbarEntry::Command { icon, .. } => icon.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(icon(0).as_deref(), Some("svg:rotate-cw"));
    assert_eq!(icon(1), None, "\"none\" clears the built-in one");
}

#[test]
fn a_context_menus_command_section_is_the_users_commands_or_nothing() {
    use zonus_app_core::command_surfaces::CommandItem;
    use zonus_app_core::menu_rows::MenuRow;
    use zonus_app_core::shell_model::ContextScope;
    let mut m = ShellModel::load(None);
    let ctx = NameContext::default();
    let none = |_| None;
    assert!(
        m.context_section(ContextScope::Clip, &ctx, &none)
            .is_empty(),
        "unconfigured: the menu as it was"
    );
    // Only an id no command has: still nothing, not a lone header.
    m.context_menus.clip = vec![CommandItem::Command(0x7fff_0000), CommandItem::Separator];
    assert!(
        m.context_section(ContextScope::Clip, &ctx, &none)
            .is_empty()
    );

    m.context_menus.clip = vec![
        CommandItem::Command(commands::TOGGLE_SNAP.0 as i32),
        CommandItem::Separator,
        CommandItem::Spacer,
        CommandItem::Command(0x7fff_0000),
        CommandItem::Command(commands::SPLIT_CLIPS.0 as i32),
    ];
    let snap_on = |id| (id == commands::TOGGLE_SNAP).then_some(true);
    let rows = m.context_section(ContextScope::Clip, &ctx, &snap_on);
    let shown: Vec<String> = rows
        .iter()
        .map(|r| match r {
            MenuRow::Item {
                id, label, checked, ..
            } => format!("{id:#x} {label} {checked:?}"),
            MenuRow::Header(h) => format!("[{h}]"),
            MenuRow::Separator => "-".into(),
            MenuRow::Submenu { title, .. } => format!("{title} >"),
        })
        .collect();
    let name = |id| m.command_name(id, &ctx).unwrap().0;
    assert_eq!(
        shown,
        [
            "-".to_string(),
            "[Commands]".into(),
            format!(
                "{:#x} {} Some(true)",
                commands::TOGGLE_SNAP.0,
                name(commands::TOGGLE_SNAP)
            ),
            "-".into(),
            format!(
                "{:#x} {} None",
                commands::SPLIT_CLIPS.0,
                name(commands::SPLIT_CLIPS)
            ),
        ]
    );
    assert!(
        m.context_section(ContextScope::Track, &ctx, &none)
            .is_empty(),
        "each scope its own"
    );
}
