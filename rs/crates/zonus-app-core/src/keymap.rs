//! The shortcuts: each command's key presses, in the commands' order; the
//! actions' keys, each in its context; and the gesture roles' modifiers. The defaults come from
//! `keymap-default.json` (`keymap_defaults`), not from source.
//!
//! **Stored** as `keymap.json` beside `ui.json`, as the differences from the defaults (what was
//! added, what was taken away, the roles changed), so a default added in a later version reaches a
//! user who never touched it. An entry naming something this build does not know -- a newer build's
//! action, a role, a macro's command -- is kept and written back.

use std::collections::BTreeMap;
use std::path::Path;

use zonus_box::json::{self, Spacing};
use zonus_box::{Object, Value};

use crate::commands::{self, CommandId};
use crate::keymap_defaults::{self as defaults, ActionBinding, Entry, GLOBAL};
use crate::keys::{KeyPress, Mods};

/// The file the Rust app keeps its shortcuts in, beside `ui.json`.
pub const KEYMAP_FILE: &str = "keymap.json";

/// (command, key) pairs: what was added to the defaults, or taken from them.
type Bindings = Vec<(CommandId, KeyPress)>;

/// What a key press means where it was pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    Command(CommandId),
    /// An action of the context it was found in.
    Action(String),
}

#[derive(Clone, Debug, Default)]
pub struct KeyMap {
    /// The commands it knows, in order (a key press shared by two finds the first).
    commands: Vec<CommandId>,
    keys: Vec<Vec<KeyPress>>,
    /// The actions' keys, each in its context.
    actions: Vec<ActionBinding>,
    /// Each role's modifiers, the defaults' and any the user named.
    gestures: BTreeMap<String, Mods>,
    /// `keymap.json` entries this build does not know, kept as they were: (in `add`, the entry).
    unknown: Vec<(bool, Value)>,
}

/// `Value` has no equality; two unknown entries are equal when they write the same text.
impl PartialEq for KeyMap {
    fn eq(&self, other: &Self) -> bool {
        let text = |u: &[(bool, Value)]| -> Vec<(bool, String)> {
            u.iter()
                .map(|(a, v)| (*a, json::to_string(v, Spacing::Compact)))
                .collect()
        };
        self.commands == other.commands
            && self.keys == other.keys
            && self.actions == other.actions
            && self.gestures == other.gestures
            && text(&self.unknown) == text(&other.unknown)
    }
}

fn default_keys(id: CommandId) -> impl Iterator<Item = KeyPress> {
    defaults::defaults()
        .commands
        .iter()
        .filter(move |(c, _)| *c == id)
        .map(|(_, k)| *k)
}

impl KeyMap {
    /// Every command of `ids` with its default keys (a macro has none), the default actions and
    /// roles.
    pub fn with_defaults(ids: &[CommandId]) -> Self {
        let mut m = Self {
            commands: ids.to_vec(),
            keys: vec![Vec::new(); ids.len()],
            ..Self::default()
        };
        m.reset_to_defaults();
        m
    }

    /// Every command the app has, macros aside, with its default keys.
    pub fn app_defaults() -> Self {
        Self::with_defaults(commands::ALL)
    }

    fn slot(&self, id: CommandId) -> Option<usize> {
        self.commands.iter().position(|c| *c == id)
    }

    /// Everything back to the defaults; the entries this build does not know stay.
    pub fn reset_to_defaults(&mut self) {
        for k in &mut self.keys {
            k.clear();
        }
        for i in 0..self.commands.len() {
            for k in default_keys(self.commands[i]) {
                self.add(self.commands[i], k);
            }
        }
        let d = defaults::defaults();
        self.actions = d.actions.clone();
        self.gestures = d.gestures.iter().cloned().collect();
    }

    pub fn reset_command(&mut self, id: CommandId) {
        if let Some(i) = self.slot(id) {
            self.keys[i].clear();
            for k in default_keys(id) {
                self.add(id, k);
            }
        }
    }

    pub fn keys_for(&self, id: CommandId) -> &[KeyPress] {
        self.slot(id).map_or(&[], |i| &self.keys[i])
    }

    /// The command `key` runs: the first that has it.
    pub fn command_for(&self, key: &KeyPress) -> Option<CommandId> {
        self.commands
            .iter()
            .zip(&self.keys)
            .find(|(_, k)| k.contains(key))
            .map(|(c, _)| *c)
    }

    /// Give `id` the key `key`, at the end of its list; nothing if `key` already runs `id`, or `id`
    /// is not a command here. Another command with the same key keeps it (and wins, being first);
    /// the Shortcuts tab asks before it takes a key away.
    pub fn add(&mut self, id: CommandId, key: KeyPress) {
        if self.command_for(&key) == Some(id) {
            return;
        }
        if let Some(i) = self.slot(id) {
            self.keys[i].push(key);
        }
    }

    pub fn remove(&mut self, id: CommandId, key: &KeyPress) {
        if let Some(i) = self.slot(id) {
            self.keys[i].retain(|k| k != key);
        }
    }

    /// `id` known from now on, with no keys: a macro made after the start.
    pub fn know(&mut self, id: CommandId) {
        if self.slot(id).is_none() {
            self.commands.push(id);
            self.keys.push(Vec::new());
        }
    }

    /// Every command without keys (the actions and roles keep theirs).
    pub fn clear(&mut self) {
        for k in &mut self.keys {
            k.clear();
        }
    }

    // --- actions and contexts -----------------------------------------------------------------

    /// Every action binding, in its context.
    pub fn action_bindings(&self) -> &[ActionBinding] {
        &self.actions
    }

    /// The keys action `id` has in `context`.
    pub fn keys_for_action(&self, context: &str, id: &str) -> Vec<KeyPress> {
        self.actions
            .iter()
            .filter(|a| a.context == context && a.action == id)
            .map(|a| a.key)
            .collect()
    }

    /// The action `key` runs in `context`, if it is bound there.
    pub fn action_for(&self, context: &str, key: &KeyPress) -> Option<&str> {
        self.actions
            .iter()
            .find(|a| a.context == context && a.key == *key)
            .map(|a| a.action.as_str())
    }

    /// Bind `key` to action `id` in `context`; nothing when that binding is there already.
    pub fn add_action(&mut self, context: &str, id: &str, key: KeyPress) {
        let b = ActionBinding {
            context: context.to_string(),
            action: id.to_string(),
            key,
        };
        if !self.actions.contains(&b) {
            self.actions.push(b);
        }
    }

    pub fn remove_action(&mut self, context: &str, id: &str, key: &KeyPress) {
        self.actions
            .retain(|a| !(a.context == context && a.action == id && a.key == *key));
    }

    /// What `key` means in the stack of contexts `stack`, most specific first: the first context
    /// that binds it wins (an action), and `global` holds the commands. None when nothing binds it.
    pub fn resolve(&self, stack: &[&str], key: &KeyPress) -> Option<Resolved> {
        for context in stack {
            if *context == GLOBAL
                && let Some(c) = self.command_for(key)
            {
                return Some(Resolved::Command(c));
            }
            if let Some(a) = self.action_for(context, key) {
                return Some(Resolved::Action(a.to_string()));
            }
        }
        None
    }

    // --- gesture roles ------------------------------------------------------------------------

    /// The modifiers role `id` takes; none for a role nothing names.
    pub fn gesture(&self, id: &str) -> Mods {
        self.gestures.get(id).copied().unwrap_or(Mods::NONE)
    }

    /// Whether role `id` is active with `held` down: all of its modifiers are.
    pub fn gesture_active(&self, id: &str, held: Mods) -> bool {
        let m = self.gesture(id);
        m != Mods::NONE && held.contains(m)
    }

    pub fn set_gesture(&mut self, id: &str, mods: Mods) {
        self.gestures.insert(id.to_string(), mods);
    }

    /// Every role and its modifiers.
    pub fn gestures(&self) -> impl Iterator<Item = (&str, Mods)> {
        self.gestures.iter().map(|(r, m)| (r.as_str(), *m))
    }

    /// The `keymap.json` entries this build does not know, as they were (the Shortcuts tab lists
    /// them as "unknown in this version").
    pub fn unknown_entries(&self) -> impl Iterator<Item = &Value> {
        self.unknown.iter().map(|(_, v)| v)
    }

    /// Forget an unknown entry (the Shortcuts tab's Remove).
    pub fn remove_unknown(&mut self, entry: &Value) {
        let text = |v: &Value| json::to_string(v, Spacing::Compact);
        let gone = text(entry);
        self.unknown.retain(|(_, v)| text(v) != gone);
    }

    // --- the file -----------------------------------------------------------------------------

    /// The differences from the defaults: (added, removed), each a list of (command, key).
    fn differences(&self) -> (Bindings, Bindings) {
        let d = Self::with_defaults(&self.commands);
        let mut added = Vec::new();
        let mut removed = Vec::new();
        for (i, c) in self.commands.iter().enumerate() {
            added.extend(
                self.keys[i]
                    .iter()
                    .filter(|k| !d.keys[i].contains(k))
                    .map(|k| (*c, *k)),
            );
            removed.extend(
                d.keys[i]
                    .iter()
                    .filter(|k| !self.keys[i].contains(k))
                    .map(|k| (*c, *k)),
            );
        }
        (added, removed)
    }

    /// `keymap.json`: the differences from the defaults, the unknown entries where they were, and
    /// the roles that differ.
    pub fn to_json(&self) -> Value {
        let (added, removed) = self.differences();
        let command = |(c, k): (CommandId, KeyPress)| -> Value {
            Object::new()
                .with("command", i64::from(c.0))
                .with("key", k.description())
                .into()
        };
        let action = |a: &ActionBinding| -> Value {
            Object::new()
                .with("context", a.context.as_str())
                .with("action", a.action.as_str())
                .with("key", a.key.description())
                .into()
        };
        let d = defaults::defaults();
        let mut add: Vec<Value> = added.into_iter().map(command).collect();
        add.extend(
            self.actions
                .iter()
                .filter(|a| !d.actions.contains(a))
                .map(action),
        );
        let mut remove: Vec<Value> = removed.into_iter().map(command).collect();
        remove.extend(
            d.actions
                .iter()
                .filter(|a| !self.actions.contains(a))
                .map(action),
        );
        for (in_add, v) in &self.unknown {
            if *in_add {
                add.push(v.clone());
            } else {
                remove.push(v.clone());
            }
        }
        let mut gestures = Object::new();
        let default_of = |r: &str| d.gestures.iter().find(|(g, _)| g == r).map(|(_, m)| *m);
        for (role, mods) in &self.gestures {
            if default_of(role) != Some(*mods) {
                gestures = gestures.with(role.as_str(), mods.description());
            }
        }
        let mut o = Object::new()
            .with("add", Value::from(add))
            .with("remove", Value::from(remove));
        if !gestures.is_empty() {
            o = o.with("gestures", gestures);
        }
        o.into()
    }

    /// Whether this build knows what entry `e` names: a command of this keymap, or a declared
    /// action in a declared context.
    fn knows(&self, e: &Entry) -> bool {
        match e {
            Entry::Command(c, _) => self.slot(*c).is_some(),
            Entry::Action(a) => {
                defaults::is_action(&a.action)
                    && (a.context == GLOBAL || defaults::parent_of(&a.context).is_some())
            }
        }
    }

    /// The defaults with `keymap.json`'s differences applied; an entry this build does not know
    /// is kept, untouched, to be written back.
    pub fn from_json(&mut self, v: &Value) {
        self.reset_to_defaults();
        self.unknown.clear();
        let known = |name: &str, in_add: bool, me: &mut Self| -> Vec<Entry> {
            let mut out = Vec::new();
            for e in v.get(name).as_array().into_iter().flatten() {
                match defaults::entry(e) {
                    Some(entry) if me.knows(&entry) => out.push(entry),
                    _ => me.unknown.push((in_add, e.clone())),
                }
            }
            out
        };
        let removed = known("remove", false, self);
        let added = known("add", true, self);
        for e in removed {
            match e {
                Entry::Command(c, k) => self.remove(c, &k),
                Entry::Action(a) => self.remove_action(&a.context, &a.action, &a.key),
            }
        }
        for e in added {
            match e {
                Entry::Command(c, k) => self.add(c, k),
                Entry::Action(a) => self.add_action(&a.context, &a.action, a.key),
            }
        }
        if let Some(g) = v.get("gestures").as_object() {
            for (role, mods) in g.iter() {
                if let Some(m) = mods.as_str().and_then(Mods::from_description) {
                    self.gestures.insert(role.to_string(), m);
                }
            }
        }
    }

    /// Load the shortcuts from the settings folder `dir`: `keymap.json`, or else
    /// the defaults.
    pub fn load(dir: &Path, ids: &[CommandId]) -> Self {
        let mut m = Self::with_defaults(ids);
        if let Some(v) = std::fs::read_to_string(dir.join(KEYMAP_FILE))
            .ok()
            .and_then(|s| json::parse(&s).ok())
        {
            m.from_json(&v);
        }
        m
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::write(
            dir.join(KEYMAP_FILE),
            json::to_string(&self.to_json(), Spacing::Pretty),
        )
    }
}
