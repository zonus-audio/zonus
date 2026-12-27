//! Settings > Shortcuts, without its widgets. Every command by category, in
//! the order the commands are registered, then the user's macros; the actions, each in its context;
//! the gesture roles with their modifiers; the `keymap.json` entries this version does not know.
//! A search by every word in the name, the category or context, or a key (C++ `commandsearch`), and
//! a filter by context. Shadowing -- the same key in a context and in one of its parents -- is
//! allowed and shown on both rows. A key given, changed or taken away is asked about first when
//! another binding in the same context has it; a role's modifiers are never empty.
//! The whole keymap is exported and imported.

use zonus_box::json::{self, Spacing};

use crate::command_ids::ALL;
use crate::commands::{CommandId, NameContext, info, search_matches, search_words};
use crate::gestures::conflict;
use crate::keymap::KeyMap;
use crate::keymap_defaults::{ACTIONS, CONTEXTS, GLOBAL, ROLES, SCOPES, parent_of};
use crate::keys::{KeyPress, Mods};
use crate::shell_model::ShellModel;

/// What a row is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Command(CommandId),
    Action {
        context: String,
        id: String,
    },
    Gesture(String),
    /// An entry this version does not know, as `keymap.json` wrote it.
    Unknown(String),
}

/// One row: a section's header (no item), or an item with its keys or modifiers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutRow {
    pub item: Option<Item>,
    pub name: String,
    pub keys: Vec<KeyPress>,
    /// A role's modifiers.
    pub mods: Option<Mods>,
    /// The context it is bound in, as the column shows it; empty for a header.
    pub context: String,
    /// What a key of it shadows, or is shadowed by.
    pub notes: Vec<Note>,
    /// A role's: the gestures that read it, by name; none for one no ported view reads yet.
    pub scopes: Vec<String>,
}

/// A key's shadowing: "shadows Undo", "shadowed in Piano roll by Delete Notes".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub key: KeyPress,
    pub text: String,
}

/// A context's name as the tab shows it: "pianoRoll" is "Piano roll".
pub fn context_name(context: &str) -> String {
    let mut out = String::new();
    for (i, c) in context.chars().enumerate() {
        if i == 0 {
            out.extend(c.to_uppercase());
        } else if c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The context filter's choices: every context (None), then each.
pub fn context_choices() -> Vec<(Option<&'static str>, String)> {
    std::iter::once((None, "All contexts".to_string()))
        .chain(CONTEXTS.iter().map(|(c, _)| (Some(*c), context_name(c))))
        .collect()
}

fn action_name(id: &str) -> String {
    ACTIONS
        .iter()
        .find(|(a, _, _)| *a == id)
        .map_or_else(|| id.to_string(), |(_, n, _)| n.to_string())
}

/// What `key`, bound in `context`, shadows in the contexts above it.
fn shadows(model: &ShellModel, ctx: &NameContext, context: &str, key: &KeyPress) -> Option<Note> {
    let note = |text: String| Note { key: *key, text };
    let mut c = parent_of(context);
    while let Some(p) = c.filter(|p| !p.is_empty()) {
        if let Some(a) = model.keymap.action_for(p, key) {
            return Some(note(format!("shadows {}", action_name(a))));
        }
        if p == GLOBAL
            && let Some(id) = model.keymap.command_for(key)
        {
            let name = model
                .command_name(id, ctx)
                .map_or_else(String::new, |n| n.0);
            return Some(note(format!("shadows {name}")));
        }
        c = parent_of(p);
    }
    None
}

/// Where a command's `key` is shadowed: by an action of a context below `global`.
fn shadowed_by(model: &ShellModel, key: &KeyPress) -> Vec<Note> {
    model
        .keymap
        .action_bindings()
        .iter()
        .filter(|b| b.key == *key && b.context != GLOBAL)
        .map(|b| Note {
            key: *key,
            text: format!(
                "shadowed in {} by {}",
                context_name(&b.context),
                action_name(&b.action)
            ),
        })
        .collect()
}

/// The rows `query` finds in the context `filter` (None: every one); a section shows only when
/// something in it does. The gesture roles and the unknown entries belong to no context.
pub fn shortcut_rows(
    model: &ShellModel,
    ctx: &NameContext,
    query: &str,
    filter: Option<&str>,
) -> Vec<ShortcutRow> {
    let words = search_words(query);
    let found =
        |name: &str, section: &str, keys: &[String]| search_matches(&words, name, section, keys);
    let header = |name: String| ShortcutRow {
        item: None,
        name,
        keys: Vec::new(),
        mods: None,
        context: String::new(),
        notes: Vec::new(),
        scopes: Vec::new(),
    };
    let mut out = Vec::new();
    let section = |out: &mut Vec<ShortcutRow>, title: String, rows: Vec<ShortcutRow>| {
        if !rows.is_empty() {
            out.push(header(title));
            out.extend(rows);
        }
    };

    if filter.is_none_or(|f| f == GLOBAL) {
        let mut categories: Vec<&str> = Vec::new();
        for id in ALL {
            if let Some(i) = info(*id)
                && !categories.contains(&i.category)
            {
                categories.push(i.category);
            }
        }
        let mut groups: Vec<(String, Vec<CommandId>)> = categories
            .iter()
            .map(|c| {
                let ids = ALL
                    .iter()
                    .copied()
                    .filter(|id| info(*id).is_some_and(|i| i.category == *c))
                    .collect();
                (c.to_string(), ids)
            })
            .collect();
        groups.push((
            "Macros".into(),
            model.macros.all().iter().map(|m| m.id).collect(),
        ));
        for (category, ids) in groups {
            let rows = ids
                .into_iter()
                .filter_map(|id| {
                    let (name, _) = model.command_name(id, ctx)?;
                    let keys = model.keymap.keys_for(id).to_vec();
                    let described: Vec<String> = keys.iter().map(KeyPress::description).collect();
                    found(&name, &category, &described).then(|| ShortcutRow {
                        item: Some(Item::Command(id)),
                        notes: keys.iter().flat_map(|k| shadowed_by(model, k)).collect(),
                        name,
                        keys,
                        mods: None,
                        context: context_name(GLOBAL),
                        scopes: Vec::new(),
                    })
                })
                .collect();
            section(&mut out, category, rows);
        }
    }

    for (context, _) in CONTEXTS.iter().filter(|(c, _)| *c != GLOBAL) {
        if filter.is_some_and(|f| f != *context) {
            continue;
        }
        let rows = ACTIONS
            .iter()
            .filter(|(_, _, c)| c == context)
            .filter_map(|(id, name, _)| {
                let keys = model.keymap.keys_for_action(context, id);
                let described: Vec<String> = keys.iter().map(KeyPress::description).collect();
                let title = context_name(context);
                found(name, &title, &described).then(|| ShortcutRow {
                    item: Some(Item::Action {
                        context: context.to_string(),
                        id: id.to_string(),
                    }),
                    notes: keys
                        .iter()
                        .filter_map(|k| shadows(model, ctx, context, k))
                        .collect(),
                    name: name.to_string(),
                    keys,
                    mods: None,
                    context: title,
                    scopes: Vec::new(),
                })
            })
            .collect();
        section(
            &mut out,
            format!("Actions: {}", context_name(context)),
            rows,
        );
    }

    if filter.is_none() {
        let rows = ROLES
            .iter()
            .filter_map(|(id, name)| {
                let mods = model.keymap.gesture(id);
                found(name, "Gestures", &[mods.description()]).then(|| ShortcutRow {
                    item: Some(Item::Gesture(id.to_string())),
                    name: name.to_string(),
                    keys: Vec::new(),
                    mods: Some(mods),
                    context: String::new(),
                    notes: Vec::new(),
                    scopes: role_scopes(id),
                })
            })
            .collect();
        section(&mut out, "Gestures".into(), rows);
        let rows = model
            .keymap
            .unknown_entries()
            .map(|v| json::to_string(v, Spacing::Compact))
            .filter(|t| found(t, "Unknown in this version", &[]))
            .map(|t| ShortcutRow {
                item: Some(Item::Unknown(t.clone())),
                name: t,
                keys: Vec::new(),
                mods: None,
                context: String::new(),
                notes: Vec::new(),
                scopes: Vec::new(),
            })
            .collect();
        section(&mut out, "Unknown in this version".into(), rows);
    }
    out
}

/// What giving a key came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Assign {
    Done,
    /// The command already has it.
    Unchanged,
    /// Another command has it: ask, then give it again with `take`.
    Taken(CommandId),
    /// Another action of the same context has it (its id): ask, then give it again with `take`.
    TakenByAction(String),
}

/// `key` given to `id`, in place of `replacing` when that is one of its keys; `take` takes it from
/// the command that has it (after the question `Assign::Taken` asks).
pub fn assign(
    keymap: &mut KeyMap,
    id: CommandId,
    key: KeyPress,
    replacing: Option<KeyPress>,
    take: bool,
) -> Assign {
    keymap.know(id);
    match keymap.command_for(&key) {
        Some(c) if c == id => return Assign::Unchanged,
        Some(c) if !take => return Assign::Taken(c),
        Some(c) => keymap.remove(c, &key),
        None => {}
    }
    if let Some(old) = replacing {
        keymap.remove(id, &old);
    }
    keymap.add(id, key);
    Assign::Done
}

/// `key` given to action `id` in `context`, in place of `replacing`; `take` takes it from the
/// action of that context that has it. A key in a parent context is shadowed, not taken.
pub fn assign_action(
    keymap: &mut KeyMap,
    context: &str,
    id: &str,
    key: KeyPress,
    replacing: Option<KeyPress>,
    take: bool,
) -> Assign {
    match keymap.action_for(context, &key).map(str::to_string) {
        Some(a) if a == id => return Assign::Unchanged,
        Some(a) if !take => return Assign::TakenByAction(a),
        Some(a) => keymap.remove_action(context, &a, &key),
        None => {}
    }
    if let Some(old) = replacing {
        keymap.remove_action(context, id, &old);
    }
    keymap.add_action(context, id, key);
    Assign::Done
}

/// The gestures that read role `id`, by name (keymap_defaults' `SCOPES`).
pub fn role_scopes(id: &str) -> Vec<String> {
    SCOPES
        .iter()
        .filter(|(_, _, roles)| roles.contains(&id))
        .map(|(_, name, _)| name.to_string())
        .collect()
}

/// A role's name as the tab shows it.
pub fn role_name(id: &str) -> String {
    ROLES
        .iter()
        .find(|(r, _)| *r == id)
        .map_or_else(|| id.to_string(), |(_, n)| n.to_string())
}

/// What giving a role new modifiers came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GestureSet {
    Done,
    /// It has them already.
    Unchanged,
    /// None at all: the plain gesture would then always mean the role. Refused.
    Empty,
    /// Another role a gesture reads with it has exactly these (its id). Refused.
    Conflict(String),
}

/// A role's new modifiers, refused when empty or, with the other role's name, when a role read in
/// the same gesture has them.
pub fn set_gesture(keymap: &mut KeyMap, role: &str, mods: Mods) -> GestureSet {
    if mods == Default::default() {
        return GestureSet::Empty;
    }
    if keymap.gesture(role) == mods {
        return GestureSet::Unchanged;
    }
    if let Some(other) = conflict(keymap, role, mods) {
        return GestureSet::Conflict(other.to_string());
    }
    keymap.set_gesture(role, mods);
    GestureSet::Done
}

/// An action's name as the tab shows it.
pub fn action_display_name(id: &str) -> String {
    action_name(id)
}

/// The keymap as a file: `keymap.json`'s form, the differences from the defaults.
pub fn export_keymap(keymap: &KeyMap) -> String {
    json::to_string(&keymap.to_json(), Spacing::Pretty)
}

/// A keymap read from `text` (`keymap.json`'s form) over the commands
/// `current` knows; an error says why it is none.
pub fn import_keymap(text: &str, current: &KeyMap) -> Result<KeyMap, String> {
    let mut m = current.clone();
    let v = json::parse(text).map_err(|e| e.to_string())?;
    if !v.is_object() || !(v.has_property("add") || v.has_property("remove")) {
        return Err("not a keymap".into());
    }
    m.from_json(&v);
    Ok(m)
}
