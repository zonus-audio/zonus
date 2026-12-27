//! The command surfaces and their merge with later defaults (`Tests_CommandSurfaces`), the icons,
//! and the macros (`Tests_MacroCommands`).

use zonus_app_core::command_icons::*;
use zonus_app_core::command_surface_defaults::*;
use zonus_app_core::command_surface_merge::*;
use zonus_app_core::command_surfaces::CommandItem as I;
use zonus_app_core::command_surfaces::*;
use zonus_app_core::commands::*;
use zonus_app_core::macros::*;
use zonus_box::{BoxGraph, Object, Value};

fn cmd(id: i32) -> I {
    I::Command(id)
}
fn shape(v: &[I]) -> String {
    v.iter()
        .map(|i| match i {
            I::Command(id) => id.to_string(),
            I::Separator => "|".into(),
            I::Spacer => "_".into(),
            I::Placeholder(k) => format!("ph:{k}"),
            I::Widget(w) => format!("w:{w}"),
            I::Submenu { title, .. } => format!("sub:{title}"),
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn one_menu(title: &str, items: Vec<I>) -> MenuBarSpec {
    MenuBarSpec {
        menus: vec![MenuSpec::new(title, items)],
        known_defaults: vec![],
    }
}
fn titles(b: &MenuBarSpec) -> String {
    b.menus
        .iter()
        .map(|m| m.title.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn items_and_specs_round_trip_and_unknown_entries_are_skipped() {
    let items = vec![
        cmd(0x2000),
        I::Separator,
        I::Spacer,
        I::Placeholder(PH_QUIT.into()),
        I::Widget("transport.cpu".into()),
        I::Submenu {
            title: "Zoom".into(),
            items: vec![cmd(0x2001)],
        },
    ];
    assert_eq!(items_from_value(&items_to_value(&items)), items);
    assert_eq!(I::from_value(&Value::from(42)), None, "not an object");
    let unknown: Value = Object::new().with("k", "future").into();
    let no_widget: Value = Object::new().with("k", "widget").into();
    assert_eq!(
        (I::from_value(&unknown), I::from_value(&no_widget)),
        (None, None)
    );
    let mixed: Value = vec![unknown, cmd(5).to_value()].into();
    assert_eq!(
        items_from_value(&mixed),
        vec![cmd(5)],
        "the valid sibling kept"
    );

    let t = default_toolbar();
    assert_eq!(ToolbarSpec::from_value(&t.to_value()), Some(t.clone()));
    let mb = default_menu_bar();
    assert_eq!(MenuBarSpec::from_value(&mb.to_value()), Some(mb));
    let cm = ContextMenus {
        clip: vec![cmd(0x2000)],
        ..ContextMenus::default()
    };
    assert_eq!(ContextMenus::from_value(&cm.to_value()), Some(cm));
    let odd: Value = Object::new()
        .with("displayMode", 9)
        .with("height", 500)
        .into();
    let o = ToolbarSpec::from_value(&odd).unwrap();
    assert_eq!(
        (o.display_mode, o.height, o.id.as_str()),
        (DisplayMode::Text, 96, MAIN_TOOLBAR_ID),
        "clamped; no id is main"
    );
}

#[test]
fn the_list_edits_are_cpps() {
    let mut items = vec![
        cmd(0x2000),
        cmd(5),
        I::Separator,
        I::Spacer,
        I::Placeholder("quit".into()),
        I::Submenu {
            title: "S".into(),
            items: vec![cmd(6), cmd(0x2001)],
        },
        I::Submenu {
            title: "E".into(),
            items: vec![cmd(7)],
        },
    ];
    sanitize_items(&mut items, &|id| id >= 0x2000);
    assert_eq!(
        items.len(),
        5,
        "invalid commands and an emptied submenu dropped: {}",
        shape(&items)
    );
    let mut v = vec![cmd(1), cmd(2), cmd(3)];
    assert!(!move_item(&mut v, 0, -1) && !move_item(&mut v, 2, 1));
    assert!(move_item(&mut v, 0, 2) && v[2] == cmd(1));
    remove_item(&mut v, 5);
    assert_eq!(v.len(), 3);
    insert_item(&mut v, 99, cmd(9));
    assert_eq!(v.last(), Some(&cmd(9)), "past the end appends");
}

#[test]
fn the_defaults_are_cpps() {
    let t = default_toolbar();
    assert_eq!(t.items.iter().filter(|i| **i == I::Spacer).count(), 1);
    assert!(
        t.items.contains(&cmd(PANIC.0 as i32))
            && t.items.iter().all(|i| !matches!(i, I::Placeholder(_)))
    );
    for i in &t.items {
        if let I::Command(id) = i {
            let key = default_icon_key(CommandId(*id as u32))
                .unwrap_or_else(|| panic!("{id:#x} has no icon"));
            assert!(key.starts_with("svg:"), "{key}");
        }
    }
    assert_eq!(default_icon_key(PANIC), Some("svg:volume-x"));
    let mb = default_menu_bar();
    assert_eq!(titles(&mb), "File Edit Track Plug-in Transport View Help");
    let dev = &mb.menus[3];
    assert_eq!(
        shape(&dev.items),
        format!(
            "ph:deviceList | ph:pluginList {} {}",
            SCAN_PLUGINS.0, BROWSE_JSFX.0
        )
    );
    let sub = |m: &MenuSpec, t: &str| -> Vec<I> {
        m.items
            .iter()
            .find_map(|i| match i {
                I::Submenu { title, items } if title == t => Some(items.clone()),
                _ => None,
            })
            .unwrap()
    };
    let n = |v: &[I]| v.iter().filter(|i| matches!(i, I::Command(_))).count();
    assert_eq!(
        (
            n(&sub(&mb.menus[1], "Clip")),
            n(&sub(&mb.menus[1], "Comp")),
            n(&sub(&mb.menus[5], "Zoom"))
        ),
        (10, 4, 5)
    );
    assert_eq!(
        mb.menus[0].items.last(),
        Some(&I::Placeholder(PH_QUIT.into()))
    );
    assert!(default_context_menus() == ContextMenus::default());
    assert_eq!(
        default_toolbar_items_for("mine"),
        None,
        "no default for the user's own toolbar"
    );
    assert_eq!(
        default_toolbar_items_for(TRANSPORT_TOOLBAR_ID),
        Some(default_transport_toolbar().items)
    );

    let mut map = CommandIconMap::default();
    assert_eq!(
        effective_icon_key(&map, PANIC).as_deref(),
        Some("svg:volume-x")
    );
    map.set(PANIC.0 as i32, "ext:logo.svg");
    assert_eq!(
        effective_icon_key(&map, PANIC).as_deref(),
        Some("ext:logo.svg")
    );
    map.set(PANIC.0 as i32, NO_ICON);
    assert_eq!(
        effective_icon_key(&map, PANIC).as_deref(),
        Some("none"),
        "an explicit clear"
    );
    assert_eq!(
        CommandIconMap::from_value(&map.to_value()),
        Some(map.clone())
    );
    map.reset(PANIC.0 as i32);
    assert_eq!(
        effective_icon_key(&map, PANIC).as_deref(),
        Some("svg:volume-x")
    );
    assert_eq!(
        (on_colour(TRANSPORT_RECORD), on_colour(UNDO)),
        (OnColour::Record, OnColour::Accent)
    );
}

#[test]
fn a_customised_menu_bar_gets_what_a_later_build_adds() {
    // M1: the baseline is metadata.
    let a = one_menu("File", vec![cmd(0x2000)]);
    let mut b = a.clone();
    b.known_defaults = vec!["m:File".into(), "m:File/c:8192".into()];
    assert!(a == b);
    assert_eq!(
        MenuBarSpec::from_value(&b.to_value())
            .unwrap()
            .known_defaults,
        b.known_defaults
    );
    assert!(
        MenuBarSpec::from_value(&a.to_value())
            .unwrap()
            .known_defaults
            .is_empty()
    );

    let defaults = one_menu("Track", vec![cmd(1), cmd(2), cmd(9), I::Separator, cmd(3)]);
    // M2
    let mut saved = one_menu("Track", vec![cmd(1), cmd(2), I::Separator, cmd(3)]);
    saved.known_defaults = menu_bar_keys(&saved);
    assert_eq!(
        shape(&merge_menu_bar_defaults(saved, &defaults).menus[0].items),
        "1 2 9 | 3"
    );
    // M3
    let full = one_menu("Track", vec![cmd(1), cmd(2), I::Separator, cmd(3)]);
    let mut saved = full.clone();
    saved.known_defaults = menu_bar_keys(&full);
    saved.menus[0].items = vec![cmd(1), I::Separator, cmd(3)];
    assert_eq!(
        shape(&merge_menu_bar_defaults(saved, &defaults).menus[0].items),
        "1 9 | 3",
        "removed stays removed"
    );
    // M4
    let mut saved = one_menu("Track", vec![cmd(3), cmd(1), cmd(2)]);
    saved.known_defaults = menu_bar_keys(&full);
    assert_eq!(
        shape(&merge_menu_bar_defaults(saved, &defaults).menus[0].items),
        "3 1 2 9",
        "the user's order kept"
    );
    // M5
    let mut saved = one_menu("Track", vec![cmd(1)]);
    saved.known_defaults = menu_bar_keys(&saved);
    let d = one_menu("Track", vec![cmd(1), cmd(2), cmd(3)]);
    let once = merge_menu_bar_defaults(saved, &d);
    let twice = merge_menu_bar_defaults(once.clone(), &d);
    assert_eq!(shape(&once.menus[0].items), "1 2 3");
    assert!(once == twice, "merging twice adds nothing");
    // M6
    let saved = one_menu("Track", vec![cmd(1), cmd(2)]);
    let d = one_menu("Track", vec![cmd(1), I::Separator, cmd(2)]);
    assert_eq!(
        shape(&merge_menu_bar_defaults(saved, &d).menus[0].items),
        "1 2",
        "no separator injected"
    );
    // M7
    let (ma, mb_, mc) = (
        MenuSpec::new("A", vec![cmd(1)]),
        MenuSpec::new("B", vec![cmd(2)]),
        MenuSpec::new("C", vec![cmd(3)]),
    );
    let d = MenuBarSpec {
        menus: vec![ma.clone(), mb_.clone(), mc.clone()],
        known_defaults: vec![],
    };
    let mut saved = MenuBarSpec {
        menus: vec![ma.clone(), mc.clone()],
        known_defaults: vec![],
    };
    saved.known_defaults = menu_bar_keys(&saved);
    assert_eq!(titles(&merge_menu_bar_defaults(saved, &d)), "A B C");
    let dropped = MenuBarSpec {
        menus: vec![ma, mc],
        known_defaults: menu_bar_keys(&d),
    };
    assert_eq!(
        titles(&merge_menu_bar_defaults(dropped, &d)),
        "A C",
        "a deleted menu stays deleted"
    );
    // M8
    let zoom = |v: Vec<I>| I::Submenu {
        title: "Zoom".into(),
        items: v,
    };
    let mut saved = one_menu("View", vec![cmd(1), zoom(vec![cmd(10), cmd(12)])]);
    saved.known_defaults = menu_bar_keys(&saved);
    let d = one_menu("View", vec![cmd(1), zoom(vec![cmd(10), cmd(11), cmd(12)])]);
    let merged = merge_menu_bar_defaults(saved, &d);
    let I::Submenu { items, .. } = &merged.menus[0].items[1] else {
        panic!()
    };
    assert_eq!(shape(items), "10 11 12");
    // M9: the real defaults, from before the MIDI theme.
    let real = default_menu_bar();
    let mut older = real.clone();
    for m in &mut older.menus {
        let drop_key = match m.title.as_str() {
            "Track" => format!("p:{PH_INSTRUMENT_ON_NEW_TRACK}"),
            "View" => format!("c:{}", SHOW_EVENT_LIST.0),
            _ => continue,
        };
        m.items.retain(|i| i.key() != drop_key);
    }
    older.known_defaults = menu_bar_keys(&older);
    let merged = merge_menu_bar_defaults(older, &real);
    let after = |title: &str, key: &str| -> String {
        let m = merged.menus.iter().find(|m| m.title == title).unwrap();
        let i = m.items.iter().position(|x| x.key() == key).unwrap();
        m.items[i - 1].key()
    };
    assert_eq!(
        after("Track", &format!("p:{PH_INSTRUMENT_ON_NEW_TRACK}")),
        format!("c:{}", ADD_VCA_TRACK.0)
    );
    assert_eq!(
        after("View", &format!("c:{}", SHOW_EVENT_LIST.0)),
        format!("c:{}", SHOW_PIANO_ROLL.0)
    );
    assert_eq!(merged.menus.len(), real.menus.len());
    // M10
    let merged = merge_menu_bar_defaults(
        one_menu("Track", vec![cmd(1)]),
        &one_menu("Track", vec![cmd(1), cmd(2)]),
    );
    assert_eq!(shape(&merged.menus[0].items), "1 2");
    assert!(!merged.known_defaults.is_empty(), "stamped with a baseline");
    // M11
    let mut saved = one_menu("Track", vec![cmd(1), cmd(77)]);
    saved.known_defaults = menu_bar_keys(&one_menu("Track", vec![cmd(1)]));
    let merged = merge_menu_bar_defaults(saved, &one_menu("Track", vec![cmd(1), cmd(2)]));
    assert_eq!(
        shape(&merged.menus[0].items),
        "1 2 77",
        "the user's own item untouched"
    );
}

fn bar(id: &str, n: i32) -> ToolbarSpec {
    ToolbarSpec {
        id: id.into(),
        items: (0..n).map(|i| cmd(100 + i)).collect(),
        ..ToolbarSpec::default()
    }
}
fn ids(t: &ToolbarSpec) -> String {
    shape(&t.items).replace(' ', ",")
}

#[test]
fn toolbars_merge_move_and_migrate() {
    let user = ToolbarSpec {
        items: vec![cmd(UNDO.0 as i32), cmd(REDO.0 as i32)],
        known_defaults: vec![format!("c:{}", UNDO.0), format!("c:{}", REDO.0)],
        ..ToolbarSpec::default()
    };
    let mut later = user.clone();
    later.items.push(cmd(AUTOMATION_LANES_SHORTER.0 as i32));
    later.items.push(cmd(AUTOMATION_LANES_TALLER.0 as i32));
    let merged = merge_toolbar_defaults(user, &later);
    assert_eq!(merged.items.len(), 4, "what the build added since arrives");
    let mut trimmed = merged.clone();
    trimmed.items.pop();
    assert_eq!(
        merge_toolbar_defaults(trimmed, &later).items.len(),
        3,
        "removed after being offered: stays removed"
    );

    let mut main = ToolbarSpec {
        items: vec![cmd(1), cmd(2)],
        ..ToolbarSpec::default()
    };
    main.known_defaults = toolbar_keys(&main);
    let mine = ToolbarSpec {
        id: "b2".into(),
        name: "Editing".into(),
        items: vec![cmd(9)],
        ..ToolbarSpec::default()
    };
    let back = toolbars_from_value(&toolbars_to_value(&[main.clone(), mine.clone()]));
    assert_eq!((back.len(), back[1].name.as_str()), (2, "Editing"));
    let old = ToolbarSpec {
        items: vec![cmd(7)],
        ..ToolbarSpec::default()
    };
    let mut obj = old.to_value();
    if let Some(o) = obj.as_object() {
        obj = o.clone().without("id").into();
    }
    let migrated = toolbars_from_value(&obj);
    assert_eq!(
        (
            migrated.len(),
            migrated[0].id.as_str(),
            migrated[0].items.len()
        ),
        (1, MAIN_TOOLBAR_ID, 1),
        "a bare old toolbar is the main one"
    );

    let defaults = ToolbarSpec {
        items: vec![cmd(1), cmd(2), cmd(3)],
        ..ToolbarSpec::default()
    };
    let mut known = vec![MAIN_TOOLBAR_ID.to_string()];
    let m = merge_toolbar_list_defaults(
        vec![main.clone(), mine.clone()],
        std::slice::from_ref(&defaults),
        &mut known,
    );
    assert_eq!(
        (m[0].items.len(), m[1].items.len()),
        (3, 1),
        "only the main toolbar takes new commands"
    );
    let mut known2 = vec![MAIN_TOOLBAR_ID.to_string()];
    let orphan = merge_toolbar_list_defaults(
        vec![mine.clone()],
        std::slice::from_ref(&defaults),
        &mut known2,
    );
    assert_eq!((orphan.len(), orphan[0].items.len()), (1, 1));
    let fresh =
        merge_toolbar_list_defaults(vec![], std::slice::from_ref(&defaults), &mut Vec::new());
    assert_eq!(fresh[0].items.len(), 3, "nothing saved: the defaults");
    let extra = ToolbarSpec {
        id: "transport".into(),
        items: vec![cmd(4)],
        ..ToolbarSpec::default()
    };
    let mut seen = vec![MAIN_TOOLBAR_ID.to_string()];
    assert_eq!(
        merge_toolbar_list_defaults(
            vec![main.clone()],
            &[defaults.clone(), extra.clone()],
            &mut seen
        )
        .len(),
        2,
        "a new default toolbar arrives"
    );
    assert_eq!(
        merge_toolbar_list_defaults(vec![main], &[defaults, extra], &mut seen).len(),
        1,
        "and once deleted stays deleted"
    );

    let mut v = vec![bar("main", 4)];
    assert!(move_toolbar_item(&mut v, "main", 0, "main", 3, false));
    assert_eq!(
        ids(&v[0]),
        "101,102,100,103",
        "forward within one bar lands where the marker was"
    );
    let mut v = vec![bar("main", 4)];
    assert!(move_toolbar_item(&mut v, "main", 3, "main", 1, false));
    assert_eq!(ids(&v[0]), "100,103,101,102");
    let mut v = vec![bar("main", 4)];
    assert!(
        !move_toolbar_item(&mut v, "main", 1, "main", 1, false)
            && !move_toolbar_item(&mut v, "main", 1, "main", 2, false)
    );
    assert_eq!(ids(&v[0]), "100,101,102,103");
    let mut v = vec![bar("main", 3), bar("other", 1)];
    assert!(move_toolbar_item(&mut v, "main", 0, "other", 1, false));
    assert_eq!(
        (ids(&v[0]), ids(&v[1])),
        ("101,102".into(), "100,100".into())
    );
    let mut v = vec![bar("main", 3), bar("other", 1)];
    assert!(move_toolbar_item(&mut v, "main", 0, "other", 0, true));
    assert_eq!(
        (ids(&v[0]), ids(&v[1])),
        ("100,101,102".into(), "100,100".into()),
        "a copy leaves the source"
    );
    let mut v = vec![bar("main", 2)];
    assert!(
        !move_toolbar_item(&mut v, "gone", 0, "main", 0, false)
            && !move_toolbar_item(&mut v, "main", 9, "main", 0, false)
    );

    let mut base = ToolbarSpec {
        items: vec![cmd(1)],
        ..ToolbarSpec::default()
    };
    base.known_defaults = toolbar_keys(&base);
    let grown = ToolbarSpec {
        items: vec![cmd(1), I::Widget("transport.tempo".into())],
        ..ToolbarSpec::default()
    };
    let once = merge_toolbar_defaults(base, &grown);
    assert_eq!(
        (
            once.items.len(),
            merge_toolbar_defaults(once.clone(), &grown).items.len()
        ),
        (2, 2),
        "a widget arrives once"
    );
    assert_eq!(
        toolbars_from_value(&toolbars_to_value(&[mine.clone(), mine])).len(),
        1,
        "a duplicate id dropped"
    );
}

#[test]
fn macros_never_reuse_an_id_never_run_themselves_and_run_as_one_undo_step() {
    let mut set = MacroSet::default();
    let a = set.add("").unwrap();
    assert_eq!(
        (a.0, set.find(a).unwrap().name.as_str()),
        (FIRST_MACRO_COMMAND_ID, "Macro 1")
    );
    let b = set.add(" Mix ").unwrap();
    assert_eq!(set.find(b).unwrap().name, "Mix");
    assert!(set.set_steps(a, vec![SPLIT_CLIPS, b]));
    assert!(
        !set.set_steps(b, vec![a]),
        "b inside a, so a inside b would be a cycle"
    );
    assert!(!set.can_contain(a, a) && !set.can_contain(a, CommandId(0)));
    assert!(set.set_steps(b, vec![DELETE_CLIPS, MUTE_CLIPS]));
    assert_eq!(
        set.expand(a),
        (vec![SPLIT_CLIPS, DELETE_CLIPS, MUTE_CLIPS], false),
        "a nested macro expanded"
    );
    let dup = set.duplicate(a, "Copy").unwrap();
    assert_eq!(set.find(dup).unwrap().steps, set.find(a).unwrap().steps);
    assert!(set.remove(b));
    assert_eq!(
        set.find(a).unwrap().steps,
        vec![SPLIT_CLIPS],
        "a step running a removed macro goes with it"
    );
    let c = set.add("").unwrap();
    assert!(c.0 > dup.0, "an id is never handed out twice");
    assert!(!set.rename(a, "  ") && set.rename(a, "Split"));

    let back = MacroSet::from_value(&set.to_value());
    assert_eq!(back, set, "round trip, the next id included");
    let messy: Value = Object::new()
        .with("next", 5)
        .with(
            "items",
            vec![
                Value::from(
                    Object::new()
                        .with("id", 0x100003)
                        .with("name", "")
                        .with("steps", vec![Value::from(0x2009), Value::from("x")]),
                ),
                Value::from(Object::new().with("id", 0x100003).with("name", "dup")),
                Value::from(Object::new().with("id", 12)),
            ],
        )
        .into();
    let m = MacroSet::from_value(&messy);
    assert_eq!(m.all().len(), 1, "a taken id and one out of range dropped");
    assert_eq!(
        (m.all()[0].name.as_str(), m.all()[0].steps.len()),
        ("Macro", 1)
    );
    let mut m2 = m.clone();
    assert_eq!(
        m2.add("x").unwrap().0,
        0x100004,
        "the next id is above the highest in use"
    );

    let mut graph = BoxGraph::new();
    let mut invoke = |g: &mut BoxGraph, s: CommandId| -> bool {
        if s == UNDO {
            return false;
        }
        g.transaction(|g| g.create_box("T"));
        true
    };
    let run = run_macro(
        &mut graph,
        &[SPLIT_CLIPS, DELETE_CLIPS, UNDO, MUTE_CLIPS],
        &mut invoke,
    );
    assert_eq!(
        (run.performed, run.stopped_at, run.one_undo_step),
        (2, Some((2, UNDO)), true),
        "stops at the step that could not run"
    );
    assert!(graph.can_undo());
    graph.undo();
    assert!(!graph.can_undo(), "both steps undo as one");

    let mut rec = MacroRecorder::default();
    assert!(!rec.on_invoked(SPLIT_CLIPS, true), "not recording");
    rec.start();
    assert!(rec.on_invoked(SPLIT_CLIPS, true));
    assert!(
        !rec.on_invoked(UNDO, true) && !rec.on_invoked(MUTE_CLIPS, false),
        "not undo; not a disabled command"
    );
    rec.begin_run();
    assert!(
        !rec.on_invoked(MUTE_CLIPS, true),
        "a running macro's own steps"
    );
    rec.end_run();
    assert_eq!(rec.stop(), vec![SPLIT_CLIPS]);
}
