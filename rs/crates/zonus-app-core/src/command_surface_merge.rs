//! A saved toolbar or menu bar brought up to date with this build's defaults (the C++
//! `model/CommandSurfaceMerge`).
//!
//! A customised layout is stored whole, so a build that adds an item would add it to nobody. The
//! merge inserts what is NEW and touches nothing else; what tells new from removed is the BASELINE
//! saved beside the layout (`known_defaults`): a default entry comes back only when it is missing
//! from the layout AND from the baseline. Separators and spacers have no identity and are never
//! merged. Only the main toolbar takes new commands: every other one is the user's alone.

use crate::command_surfaces::{
    CommandItem, MAIN_TOOLBAR_ID, MenuBarSpec, MenuSpec, ToolbarSpec, insert_item,
};
use zonus_box::Value;

/// Path-qualified keys of a list and everything in it: the same command in two menus is two entries.
fn collect_keys(items: &[CommandItem], path: &str, out: &mut Vec<String>) {
    for i in items {
        let k = i.key();
        if k.is_empty() {
            continue;
        }
        out.push(format!("{path}{k}"));
        if let CommandItem::Submenu { items, .. } = i {
            collect_keys(items, &format!("{path}{k}/"), out);
        }
    }
}

/// Where a new default goes in the user's list: after the nearest EARLIER default sibling they
/// still have, else before the nearest later one, else at the end -- which survives a reordered
/// list and keeps a run of new entries in their default order.
fn anchored_position<T>(
    user: &[T],
    defaults: &[T],
    def_index: usize,
    key: &dyn Fn(&T) -> String,
) -> usize {
    let index_of = |k: &str| user.iter().position(|u| key(u) == k);
    let found = |d: &T| {
        Some(key(d))
            .filter(|k| !k.is_empty())
            .and_then(|k| index_of(&k))
    };
    if let Some(at) = defaults[..def_index].iter().rev().find_map(found) {
        return at + 1;
    }
    defaults[def_index + 1..]
        .iter()
        .find_map(found)
        .unwrap_or(user.len())
}

fn merge_items(
    user: &mut Vec<CommandItem>,
    defaults: &[CommandItem],
    path: &str,
    known: &[String],
) {
    for (d, def) in defaults.iter().enumerate() {
        let key = def.key();
        if key.is_empty() {
            continue;
        }
        match user.iter().position(|u| u.key() == key) {
            Some(at) => {
                // A submenu the user still has may itself have gained children since.
                if let (
                    CommandItem::Submenu { items: mine, .. },
                    CommandItem::Submenu { items: theirs, .. },
                ) = (&mut user[at], def)
                {
                    merge_items(mine, theirs, &format!("{path}{key}/"), known);
                }
            }
            None if !known.contains(&format!("{path}{key}")) => {
                let at = anchored_position(user, defaults, d, &CommandItem::key);
                insert_item(user, at, def.clone());
            }
            None => {}
        }
    }
}

/// Every identifiable entry of a toolbar: the baseline written beside it.
pub fn toolbar_keys(bar: &ToolbarSpec) -> Vec<String> {
    let mut out = Vec::new();
    collect_keys(&bar.items, "", &mut out);
    out
}

/// A saved toolbar and whatever the defaults gained since; the result's baseline is the current
/// defaults. A layout from before the baseline gets every missing default back once.
pub fn merge_toolbar_defaults(mut user: ToolbarSpec, defaults: &ToolbarSpec) -> ToolbarSpec {
    let known = std::mem::take(&mut user.known_defaults);
    merge_items(&mut user.items, &defaults.items, "", &known);
    user.known_defaults = toolbar_keys(defaults);
    user
}

/// Every toolbar from `ui.json`'s value; a bare object (a file from before there could be more than
/// one) is a one-element list. Two with one id would fight over a dock panel: the later wins.
pub fn toolbars_from_value(v: &Value) -> Vec<ToolbarSpec> {
    let all: Vec<ToolbarSpec> = match v.as_array() {
        Some(a) => a.iter().filter_map(ToolbarSpec::from_value).collect(),
        None => ToolbarSpec::from_value(v).into_iter().collect(),
    };
    let mut seen: Vec<String> = Vec::new();
    let mut unique: Vec<ToolbarSpec> = Vec::new();
    for t in all.into_iter().rev() {
        if !seen.contains(&t.id) {
            seen.push(t.id.clone());
            unique.insert(0, t);
        }
    }
    unique
}

pub fn toolbars_to_value(toolbars: &[ToolbarSpec]) -> Value {
    toolbars
        .iter()
        .map(ToolbarSpec::to_value)
        .collect::<Vec<_>>()
        .into()
}

/// Move (or copy) an item between toolbars or within one. `to_index` is an INSERTION point read off
/// the bar before anything is removed, so within one bar a later target moves down by one after the
/// removal, and a drop where the item already is changes nothing. False (nothing changed) when an end
/// names a toolbar or an index that is not there.
pub fn move_toolbar_item(
    bars: &mut [ToolbarSpec],
    from_id: &str,
    from_index: usize,
    to_id: &str,
    to_index: usize,
    copy: bool,
) -> bool {
    let (Some(from), Some(to)) = (
        bars.iter().position(|b| b.id == from_id),
        bars.iter().position(|b| b.id == to_id),
    ) else {
        return false;
    };
    if from_index >= bars[from].items.len() {
        return false;
    }
    let item = bars[from].items[from_index].clone();
    let mut to_index = to_index.min(bars[to].items.len());
    if !copy {
        if from == to {
            if to_index == from_index || to_index == from_index + 1 {
                return false;
            }
            if to_index > from_index {
                to_index -= 1;
            }
        }
        bars[from].items.remove(from_index);
    }
    bars[to].items.insert(to_index, item);
    true
}

/// A saved set of toolbars brought up to date: the main one takes new default commands; a default
/// toolbar the set has never heard of (`known_ids`) is added, one it has heard of and no longer
/// holds was deleted on purpose and stays deleted. An empty set is the defaults.
pub fn merge_toolbar_list_defaults(
    mut saved: Vec<ToolbarSpec>,
    defaults: &[ToolbarSpec],
    known_ids: &mut Vec<String>,
) -> Vec<ToolbarSpec> {
    if saved.is_empty() {
        for d in defaults {
            if !known_ids.contains(&d.id) {
                known_ids.push(d.id.clone());
            }
        }
        return defaults.to_vec();
    }
    for t in &mut saved {
        for d in defaults {
            if t.id == d.id && d.id == MAIN_TOOLBAR_ID {
                *t = merge_toolbar_defaults(std::mem::take(t), d);
            }
        }
    }
    for d in defaults {
        if known_ids.contains(&d.id) {
            continue;
        }
        known_ids.push(d.id.clone());
        if !saved.iter().any(|t| t.id == d.id) {
            saved.push(d.clone());
        }
    }
    saved
}

/// Every identifiable entry of a menu bar, path-qualified.
pub fn menu_bar_keys(bar: &MenuBarSpec) -> Vec<String> {
    let mut out = Vec::new();
    for m in &bar.menus {
        let path = format!("m:{}", m.title);
        out.push(path.clone());
        collect_keys(&m.items, &format!("{path}/"), &mut out);
    }
    out
}

/// A saved menu bar and whatever the defaults gained since, menus included; the result's baseline
/// is the current defaults.
pub fn merge_menu_bar_defaults(mut user: MenuBarSpec, defaults: &MenuBarSpec) -> MenuBarSpec {
    let known = std::mem::take(&mut user.known_defaults);
    for (d, def) in defaults.menus.iter().enumerate() {
        let path = format!("m:{}", def.title);
        match user.menus.iter().position(|m| m.title == def.title) {
            Some(at) => merge_items(
                &mut user.menus[at].items,
                &def.items,
                &format!("{path}/"),
                &known,
            ),
            None if !known.contains(&path) => {
                let at = anchored_position(&user.menus, &defaults.menus, d, &|m: &MenuSpec| {
                    m.title.clone()
                });
                user.menus.insert(at, def.clone());
            }
            None => {}
        }
    }
    user.known_defaults = menu_bar_keys(defaults);
    user
}
