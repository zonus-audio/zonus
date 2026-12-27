//! The shortcuts as data: `keymap-default.json` against the C++ defaults
//! and the code's declarations, and `keymap.json`'s contexts, actions,
//! roles and the entries a build does not know.

use zonus_app_core::commands::{CommandId, SAVE_PROJECT, TRANSPORT_PLAY_STOP};
use zonus_app_core::keymap::{KeyMap, Resolved};
use zonus_app_core::keymap_defaults::{self as defaults, ACTIONS, CONTEXTS, GLOBAL, ROLES};
use zonus_app_core::keys::{Key, KeyPress, Mods};
use zonus_box::json::{self, Spacing};

/// Every default command binding, as the command table held it before step 1h moved it to the
/// file: the C++ `getCommandInfo` defaults (parity §8), in table order.
const CPP_DEFAULTS: &[(u32, &str)] = &[
    (0x2000, "command + N"),
    (0x2001, "command + O"),
    (0x2002, "command + S"),
    (0x2003, "shift + command + S"),
    (0x2005, "shift + command + I"),
    (0x2079, "shift + command + E"),
    (0x2007, "command + Z"),
    (0x2008, "shift + command + Z"),
    (0x2009, "command + E"),
    (0x200a, "backspace"),
    (0x200a, "delete"),
    (0x200b, "command + D"),
    (0x200c, "command + X"),
    (0x200d, "command + C"),
    (0x200e, "command + V"),
    (0x200f, "command + J"),
    (0x2010, "shift + command + R"),
    (0x2011, "command + T"),
    (0x2015, "spacebar"),
    (0x2016, "command + R"),
    (0x2017, "home"),
    (0x2017, "return"),
    (0x2018, "cursor left"),
    (0x2019, "cursor right"),
    (0x201a, "option + cursor left"),
    (0x201b, "option + cursor right"),
    (0x201c, "option + command + M"),
    (0x2028, "shift + command + L"),
    (0x2029, "shift + command + G"),
    (0x202b, "command + cursor right"),
    (0x202b, "command + ="),
    (0x202c, "command + cursor left"),
    (0x202c, "command + -"),
    (0x202d, "command + cursor up"),
    (0x202d, "shift + command + ="),
    (0x202e, "command + cursor down"),
    (0x202e, "shift + command + -"),
    (0x202f, "command + 0"),
    (0x2030, "command + ,"),
    (0x2031, "shift + command + ,"),
    (0x2053, "end"),
    (0x207b, "shift + escape"),
    (0x2067, "command + A"),
    (0x2068, "shift + command + A"),
    (0x206c, "["),
    (0x206d, "]"),
    (0x206e, "1"),
    (0x206f, "2"),
    (0x2070, "3"),
    (0x2071, "4"),
    (0x2072, "5"),
    (0x2073, "6"),
    (0x2074, "7"),
    (0x2075, "8"),
    (0x2076, "9"),
];

#[test]
fn the_defaults_file_holds_the_cpp_bindings() {
    let got: Vec<(u32, String)> = defaults::defaults()
        .commands
        .iter()
        .map(|(c, k)| (c.0, k.description()))
        .collect();
    let want: Vec<(u32, String)> = CPP_DEFAULTS
        .iter()
        .map(|(c, k)| (*c, (*k).to_string()))
        .collect();
    assert_eq!(got, want);
    let esc = KeyPress::new(Key::Escape, Mods::NONE);
    let m = KeyMap::app_defaults();
    assert_eq!(m.action_for("drag", &esc), Some("drag.cancel"));
}

#[test]
fn the_defaults_file_and_the_declarations_agree() {
    let d = defaults::defaults();
    for (id, _, context) in ACTIONS {
        assert!(
            d.actions
                .iter()
                .any(|a| a.action == *id && a.context == *context),
            "declared action {id} has no default key in {context}"
        );
    }
    for a in &d.actions {
        assert!(
            defaults::is_action(&a.action),
            "{} is not declared",
            a.action
        );
        assert!(
            CONTEXTS.iter().any(|(c, _)| *c == a.context),
            "{} is not a context",
            a.context
        );
    }
    let roles: Vec<&str> = d.gestures.iter().map(|(r, _)| r.as_str()).collect();
    let declared: Vec<&str> = ROLES.iter().map(|(r, _)| *r).collect();
    assert_eq!(
        roles.len(),
        declared.len(),
        "{roles:?} against {declared:?}"
    );
    for r in &declared {
        assert!(roles.contains(r), "declared role {r} has no default");
    }
    for (c, parent) in CONTEXTS {
        assert!(
            parent.is_empty() || CONTEXTS.iter().any(|(p, _)| p == parent),
            "{c}'s parent {parent} is not a context"
        );
    }
    assert_eq!(defaults::parent_of(GLOBAL), None);
}

#[test]
fn a_key_resolves_in_the_most_specific_context_that_binds_it() {
    let mut m = KeyMap::app_defaults();
    let esc = KeyPress::new(Key::Escape, Mods::NONE);
    let space = KeyPress::new(Key::Space, Mods::NONE);
    assert_eq!(
        m.resolve(&["drag", GLOBAL], &esc),
        Some(Resolved::Action("drag.cancel".into()))
    );
    assert_eq!(m.resolve(&[GLOBAL], &esc), None, "no drag, no binding");
    assert_eq!(
        m.resolve(&["drag", GLOBAL], &space),
        Some(Resolved::Command(TRANSPORT_PLAY_STOP)),
        "a context that does not bind the key passes it on"
    );
    m.add_action("drag", "drag.cancel", space);
    assert_eq!(
        m.resolve(&["drag", GLOBAL], &space),
        Some(Resolved::Action("drag.cancel".into())),
        "and one that binds it shadows the global command"
    );
}

#[test]
fn gestures_are_modifier_sets() {
    let mut m = KeyMap::app_defaults();
    assert_eq!(m.gesture("snap.bypass"), Mods::COMMAND);
    assert!(m.gesture_active("snap.bypass", Mods::COMMAND.with(Mods::SHIFT)));
    assert!(!m.gesture_active("snap.bypass", Mods::SHIFT));
    assert!(
        !m.gesture_active("no.such", Mods::COMMAND),
        "an unknown role is never active"
    );
    m.set_gesture("snap.bypass", Mods::ALT);
    assert!(m.gesture_active("snap.bypass", Mods::ALT));
    assert_eq!(
        Mods::from_description(&Mods::COMMAND.with(Mods::SHIFT).description()),
        Some(Mods::COMMAND.with(Mods::SHIFT))
    );
    assert_eq!(Mods::from_description("command + hyper"), None);
}

#[test]
fn keymap_json_keeps_actions_roles_and_what_it_does_not_know() {
    let mut m = KeyMap::app_defaults();
    let f5 = KeyPress::new(Key::F(5), Mods::NONE);
    m.add_action("drag", "drag.cancel", f5);
    m.remove_action(
        "drag",
        "drag.cancel",
        &KeyPress::new(Key::Escape, Mods::NONE),
    );
    m.set_gesture("drag.copy", Mods::CTRL);
    m.remove(SAVE_PROJECT, &KeyPress::new(Key::Char('s'), Mods::COMMAND));
    let text = json::to_string(&m.to_json(), Spacing::Compact);
    assert!(
        text.contains("\"gestures\":{\"drag.copy\":\"ctrl\"}"),
        "{text}"
    );

    // What a newer build wrote: an action, a context and a role this one does not know.
    let mut v = json::parse(&text).unwrap();
    let newer = json::parse(
        r#"{"add": [{"context": "pianoRoll", "action": "notes.legato", "key": "L"},
                    {"command": 1048577, "key": "shift + F1"}],
            "remove": [{"context": "warp", "action": "warp.cancel", "key": "escape"}],
            "gestures": {"future.role": "option"}}"#,
    )
    .unwrap();
    let mut add = v.get("add").as_array().unwrap().to_vec();
    add.extend(newer.get("add").as_array().unwrap().iter().cloned());
    let mut remove = v.get("remove").as_array().unwrap().to_vec();
    remove.extend(newer.get("remove").as_array().unwrap().iter().cloned());
    v = zonus_box::Object::new()
        .with("add", zonus_box::Value::from(add))
        .with("remove", zonus_box::Value::from(remove))
        .with(
            "gestures",
            zonus_box::Object::new()
                .with("drag.copy", "ctrl")
                .with("future.role", "option"),
        )
        .into();

    let mut back = KeyMap::app_defaults();
    back.from_json(&v);
    assert_eq!(back.keys_for_action("drag", "drag.cancel"), vec![f5]);
    assert_eq!(back.gesture("drag.copy"), Mods::CTRL);
    assert!(back.keys_for(SAVE_PROJECT).is_empty());
    assert_eq!(
        back.unknown_entries().count(),
        3,
        "two in add, one in remove"
    );
    assert_eq!(
        back.command_for(&KeyPress::new(Key::F(1), Mods::SHIFT)),
        None
    );

    let written = json::to_string(&back.to_json(), Spacing::Compact);
    for kept in ["notes.legato", "1048577", "warp.cancel", "future.role"] {
        assert!(written.contains(kept), "{kept} written back: {written}");
    }
    let mut again = KeyMap::app_defaults();
    again.from_json(&back.to_json());
    assert_eq!(again, back, "and read again, the same");

    // A macro made later picks up its kept key once it is known.
    let mut later = KeyMap::with_defaults(&[CommandId(0x100001)]);
    later.from_json(&v);
    assert_eq!(later.keys_for(CommandId(0x100001)).len(), 1);
    let first = back.unknown_entries().next().unwrap().clone();
    back.remove_unknown(&first);
    assert_eq!(back.unknown_entries().count(), 2);
}

#[test]
fn the_scopes_read_declared_roles_and_the_defaults_never_clash() {
    use zonus_app_core::gestures::conflict;
    use zonus_app_core::keymap_defaults::{SCOPES, role, scopes_of};
    let m = KeyMap::app_defaults();
    for (scope, _, roles) in SCOPES {
        for r in *roles {
            assert!(defaults::is_role(r), "{scope} reads undeclared {r}");
            assert_eq!(conflict(&m, r, m.gesture(r)), None, "{r} in {scope}");
        }
    }
    let wheel: Vec<_> = scopes_of(role::WHEEL_ZOOM_V).collect();
    assert_eq!(wheel, ["wheel"]);
    assert_eq!(
        conflict(&m, role::WHEEL_ZOOM_V, Mods::COMMAND),
        Some(role::WHEEL_ZOOM_H),
        "⌘ is the horizontal zoom's"
    );
    assert_eq!(
        conflict(&m, role::DRAG_COPY, Mods::COMMAND),
        Some(role::TOOLBAR_EDIT),
        "a toolbar item is dragged with ⌘"
    );
    assert_eq!(
        conflict(&m, role::DRAG_FINE, Mods::COMMAND),
        None,
        "read alone"
    );
}

#[test]
fn held_modifiers_resolve_through_the_roles() {
    use zonus_app_core::gestures::{Held, Wheel};
    use zonus_app_core::keymap_defaults::role;
    let mut m = KeyMap::app_defaults();
    let cmd = Held::new(&m, Mods::COMMAND);
    assert_eq!(cmd.wheel(0.0, 3.0), Wheel::ZoomH);
    assert!(cmd.lane_click().select_toggle && cmd.lane_click().free_place);
    assert!(!cmd.lane_click().point_tool);
    assert!(cmd.adds_to_selection());
    assert_eq!(
        Held::new(&m, Mods::SHIFT).wheel(0.0, 3.0),
        Wheel::Scroll { dx: 3.0, dy: 0.0 },
        "⇧ turns the wheel sideways"
    );
    assert!(Held::new(&m, Mods::NONE).plain());
    m.set_gesture(role::WHEEL_ZOOM_H, Mods::CTRL);
    assert_eq!(
        Held::new(&m, Mods::COMMAND).wheel(0.0, 3.0),
        Wheel::Scroll { dx: 0.0, dy: 3.0 },
        "moved off ⌘, the wheel scrolls"
    );
    assert_eq!(Held::new(&m, Mods::CTRL).wheel(0.0, 3.0), Wheel::ZoomH);
}
