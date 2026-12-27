//! Settings > Shortcuts, the commands by category, filtered by every word in the name, the category or a key;
//! a key given (asked first when another command has it), changed, taken away; Reset to defaults;
//! and the keymap exported and imported whole.

use zonus_app_core::commands::{self as ids, NameContext};
use zonus_app_core::keys::{Key, KeyPress, Mods};
use zonus_app_core::shell_model::ShellModel;
use zonus_app_core::shortcuts_page::*;

fn key(c: char, mods: Mods) -> KeyPress {
    KeyPress::new(Key::Char(c), mods)
}

#[test]
fn the_commands_are_listed_by_category_and_filtered_by_name_category_or_key() {
    let model = ShellModel::load(None);
    let ctx = NameContext::default();
    let all = shortcut_rows(&model, &ctx, "", None);
    let headers: Vec<&str> = all
        .iter()
        .filter(|r| r.item.is_none())
        .map(|r| r.name.as_str())
        .collect();
    println!("categories {headers:?}");
    assert!(headers.len() > 3 && all.len() > 100);

    let undo_keys = model.keymap.keys_for(ids::UNDO).to_vec();
    let rows = shortcut_rows(&model, &ctx, &undo_keys[0].description(), None);
    println!("by {:?}: {:?}", undo_keys[0].description(), names(&rows));
    assert!(
        rows.iter()
            .any(|r| r.item == Some(Item::Command(ids::UNDO))),
        "found by its key"
    );

    let rows = shortcut_rows(&model, &ctx, "split playhead", None);
    println!("split playhead: {:?}", names(&rows));
    assert!(
        rows.iter()
            .filter(|r| matches!(r.item, Some(Item::Command(_))))
            .all(|r| {
                let n = r.name.to_lowercase();
                n.contains("split") && n.contains("playhead")
            })
    );
    assert!(
        rows.iter().any(|r| r.item.is_none()),
        "its category shows above it"
    );
    assert!(shortcut_rows(&model, &ctx, "zzzz nothing", None).is_empty());
}

fn names(rows: &[ShortcutRow]) -> Vec<&str> {
    rows.iter().map(|r| r.name.as_str()).collect()
}

#[test]
fn a_key_another_command_has_is_asked_for_before_it_moves() {
    let mut model = ShellModel::load(None);
    let undo = model.keymap.keys_for(ids::UNDO)[0];
    let free = key('J', Mods::COMMAND.with(Mods::ALT).with(Mods::SHIFT));
    assert_eq!(
        model.keymap.command_for(&free),
        None,
        "a free key for the test"
    );

    assert_eq!(
        assign(&mut model.keymap, ids::REDO, free, None, false),
        Assign::Done
    );
    assert!(model.keymap.keys_for(ids::REDO).contains(&free));

    assert_eq!(
        assign(&mut model.keymap, ids::REDO, undo, None, false),
        Assign::Taken(ids::UNDO),
        "Undo has it: asked first"
    );
    assert!(
        model.keymap.keys_for(ids::UNDO).contains(&undo),
        "nothing moved yet"
    );
    assert_eq!(
        assign(&mut model.keymap, ids::REDO, undo, None, true),
        Assign::Done
    );
    assert!(
        !model.keymap.keys_for(ids::UNDO).contains(&undo),
        "taken from Undo"
    );
    assert_eq!(model.keymap.command_for(&undo), Some(ids::REDO));

    // Changed: the old key goes, the new one comes.
    let other = key('K', Mods::COMMAND.with(Mods::ALT).with(Mods::SHIFT));
    assert_eq!(
        assign(&mut model.keymap, ids::REDO, other, Some(free), false),
        Assign::Done
    );
    assert!(!model.keymap.keys_for(ids::REDO).contains(&free));
    assert!(model.keymap.keys_for(ids::REDO).contains(&other));
    assert_eq!(
        assign(&mut model.keymap, ids::REDO, other, None, false),
        Assign::Unchanged
    );

    model.keymap.remove(ids::REDO, &other);
    model.keymap.reset_to_defaults();
    assert!(
        model.keymap.keys_for(ids::UNDO).contains(&undo),
        "Reset hands it back"
    );
}

#[test]
fn a_keymap_goes_out_and_comes_back_whole() {
    let mut model = ShellModel::load(None);
    let free = key('J', Mods::COMMAND.with(Mods::ALT).with(Mods::SHIFT));
    let undo = model.keymap.keys_for(ids::UNDO)[0];
    model.keymap.add(ids::REDO, free);
    model.keymap.remove(ids::UNDO, &undo);
    let text = export_keymap(&model.keymap);
    println!("{text}");

    let fresh = ShellModel::load(None);
    let back = import_keymap(&text, &fresh.keymap).expect("a keymap");
    assert_eq!(back, model.keymap, "the same keys, added and taken away");
    assert!(import_keymap("not a keymap", &fresh.keymap).is_err());
    assert!(import_keymap("<KEYMAPPINGS/>", &fresh.keymap).is_err());
}

#[test]
fn a_macro_made_after_the_start_can_be_given_a_key() {
    let mut model = ShellModel::load(None);
    let mut set = model.macros.clone();
    let id = set.add("Mine").unwrap();
    model.macros = set;
    let free = key('J', Mods::COMMAND.with(Mods::ALT).with(Mods::SHIFT));
    assert_eq!(
        assign(&mut model.keymap, id, free, None, false),
        Assign::Done
    );
    assert_eq!(model.keymap.command_for(&free), Some(id));
    let rows = shortcut_rows(&model, &NameContext::default(), "mine", None);
    assert!(
        rows.iter()
            .any(|r| r.item == Some(Item::Command(id)) && r.keys == [free])
    );
}

#[test]
fn an_action_shadows_a_command_and_both_rows_say_so() {
    let mut model = ShellModel::load(None);
    let ctx = NameContext::default();
    // Backspace deletes clips globally; give the drag's Cancel the same key.
    let backspace = KeyPress::new(Key::Backspace, Mods::NONE);
    assert!(
        model.keymap.command_for(&backspace).is_some(),
        "a global command has it"
    );
    assert_eq!(
        assign_action(
            &mut model.keymap,
            "drag",
            "drag.cancel",
            backspace,
            None,
            false
        ),
        Assign::Done,
        "a parent's key is shadowed, not taken"
    );
    let rows = shortcut_rows(&model, &ctx, "", Some("drag"));
    println!("{:#?}", rows);
    assert_eq!(rows[0].name, "Actions: Drag");
    let cancel = &rows[1];
    assert_eq!(cancel.context, "Drag");
    assert!(
        cancel.notes.iter().any(|n| n.text.starts_with("shadows")),
        "{:?}",
        cancel.notes
    );
    assert!(
        rows.iter()
            .all(|r| !matches!(r.item, Some(Item::Command(_)))),
        "the filter shows the drag only"
    );

    let all = shortcut_rows(&model, &ctx, "", None);
    let owner = all
        .iter()
        .find(|r| matches!(r.item, Some(Item::Command(_))) && r.keys.contains(&backspace))
        .unwrap();
    println!("{}: {:?}", owner.name, owner.notes);
    assert!(
        owner
            .notes
            .iter()
            .any(|n| n.text == "shadowed in Drag by Cancel the drag")
    );

    // A second key in the same context is asked about first.
    let escape = KeyPress::new(Key::Escape, Mods::NONE);
    assert_eq!(
        assign_action(
            &mut model.keymap,
            "drag",
            "drag.cancel",
            escape,
            None,
            false
        ),
        Assign::Unchanged
    );
}

#[test]
fn a_role_takes_new_modifiers_never_none_and_unknown_entries_are_listed() {
    let mut model = ShellModel::load(None);
    let before = model.keymap.gesture("snap.bypass");
    assert!(
        set_gesture(&mut model.keymap, "snap.bypass", Mods::NONE) == GestureSet::Empty,
        "never none"
    );
    assert!(
        set_gesture(&mut model.keymap, "snap.bypass", before) == GestureSet::Unchanged,
        "unchanged"
    );
    let both = Mods::COMMAND.with(Mods::SHIFT);
    assert_eq!(
        set_gesture(&mut model.keymap, "snap.bypass", both),
        GestureSet::Done
    );
    let rows = shortcut_rows(&model, &NameContext::default(), "bypass snap", None);
    let row = rows
        .iter()
        .find(|r| r.item == Some(Item::Gesture("snap.bypass".into())))
        .unwrap();
    assert_eq!(row.mods, Some(both));

    let text = r#"{"add": [{"key": "F13", "context": "laterView", "action": "laterView.zap"}], "remove": []}"#;
    let mut m = import_keymap(text, &model.keymap).expect("a keymap");
    let unknown: Vec<String> = shortcut_rows(
        &{
            let mut x = ShellModel::load(None);
            x.keymap = m.clone();
            x
        },
        &NameContext::default(),
        "",
        None,
    )
    .into_iter()
    .filter_map(|r| match r.item {
        Some(Item::Unknown(t)) => Some(t),
        _ => None,
    })
    .collect();
    println!("unknown {unknown:?}");
    assert_eq!(unknown.len(), 1);
    let v = zonus_box::json::parse(&unknown[0]).unwrap();
    m.remove_unknown(&v);
    assert_eq!(m.unknown_entries().count(), 0);
}

#[test]
fn a_role_is_refused_the_modifiers_another_role_of_its_gesture_has() {
    let mut model = ShellModel::load(None);
    let point = model.keymap.gesture("lane.pointTool");
    println!("point tool {}", point.description());
    // A click in the tempo lane reads both: the selection's toggle cannot take the point tool's.
    assert_eq!(
        set_gesture(&mut model.keymap, "select.toggle", point),
        GestureSet::Conflict("lane.pointTool".into())
    );
    assert_eq!(role_name("lane.pointTool"), "Add or remove points");
    let rows = shortcut_rows(
        &model,
        &NameContext::default(),
        "add or remove points",
        None,
    );
    let row = rows
        .iter()
        .find(|r| r.item == Some(Item::Gesture("lane.pointTool".into())))
        .unwrap();
    println!("read by {:?}", row.scopes);
    assert!(
        row.scopes
            .iter()
            .any(|s| s == "A click in the tempo lane or an envelope")
    );
    // Every role is read by some gesture now (the piano roll's since lane J's K2, 2026-10-24).
    let erase = shortcut_rows(&model, &NameContext::default(), "erase notes", None);
    assert!(erase.iter().any(|r| {
        r.item == Some(Item::Gesture("pianoRoll.erase".into()))
            && r.scopes
                .iter()
                .any(|s| s == "A drag in the piano roll's controller lane")
    }));
}
