//! A view's track layouts as a menu, shared by the mixer and the arrangement (C++
//! `MixerView::handleLayoutMenu`, `ArrangementPanel::showLayoutMenu`): the default (the project's
//! own order), the saved layouts, save as new, save over, rename, delete -- and a new layout's
//! name or a rename typed in place, refused when empty or another layout's. Each view gives its
//! own id base and adds its own items around these.

use zonus_model::project::Project;
use zonus_model::track_layouts::Scope;

use crate::menu_rows::{MenuRow, item_if, ticked};
use crate::name_edit::{accepted, first_free};

/// The ids, from a view's base: the default, a saved layout `SAVED + i`, and the verbs.
pub const DEFAULT: u32 = 0;
pub const SAVED: u32 = 1;
pub const SAVE_NEW: u32 = 40;
pub const SAVE_OVER: u32 = 41;
pub const RENAME: u32 = 42;
pub const DELETE: u32 = 43;

/// What a choice asks of the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The project changed: a layout switched, saved over or deleted.
    Done,
    /// A new layout's name to type, offered as this.
    New(String),
    /// The active layout's name to type over.
    Rename(String),
    Nothing,
}

/// What the default is called, and the name a new layout is offered (C++: the mixer's header
/// "Default layout" and "Mix", the arrangement's corner "Tracks" and "Tracking").
fn words(scope: Scope) -> (&'static str, &'static str) {
    match scope {
        Scope::Mixer => ("Default layout", "Mix"),
        Scope::Arrangement => ("Tracks", "Tracking"),
    }
}

/// The caption for the layout in effect, and whether it is a named one (drawn in the accent then,
/// muted for the default).
pub fn label(p: &Project, scope: Scope) -> (String, bool) {
    let active = p.active_track_layout_name(scope);
    if active.is_empty() {
        (words(scope).0.into(), false)
    } else {
        (active, true)
    }
}

/// The layouts' rows, ids from `base`.
pub fn rows(p: &Project, scope: Scope, base: u32) -> Vec<MenuRow> {
    let active = p.active_track_layout_name(scope);
    let named = !active.is_empty();
    let mut rows = vec![ticked(
        base + DEFAULT,
        "Default (the project's own order)",
        !named,
    )];
    rows.extend(
        p.track_layouts_of(scope)
            .iter()
            .enumerate()
            .map(|(i, l)| ticked(base + SAVED + i as u32, &l.name, l.name == active)),
    );
    rows.push(MenuRow::Separator);
    rows.push(item_if(base + SAVE_NEW, "Save as new layout", true));
    rows.push(item_if(
        base + SAVE_OVER,
        &format!("Save over \"{active}\""),
        named,
    ));
    rows.push(item_if(
        base + RENAME,
        &format!("Rename \"{active}\""),
        named,
    ));
    rows.push(item_if(
        base + DELETE,
        &format!("Delete \"{active}\""),
        named,
    ));
    rows
}

/// A choice `id` from the rows built at `base`.
pub fn perform(p: &mut Project, scope: Scope, base: u32, id: u32) -> Choice {
    let Some(x) = id.checked_sub(base) else {
        return Choice::Nothing;
    };
    let active = p.active_track_layout_name(scope);
    let saved = p.track_layouts_of(scope);
    match x {
        DEFAULT => p.set_active_track_layout(scope, ""),
        x if x >= SAVED && ((x - SAVED) as usize) < saved.len() => {
            p.set_active_track_layout(scope, &saved[(x - SAVED) as usize].name)
        }
        SAVE_NEW => return Choice::New(new_name(p, scope)),
        RENAME if !active.is_empty() => return Choice::Rename(active),
        SAVE_OVER if !active.is_empty() => {
            let l = p.capture_track_layout(scope, &active);
            p.save_track_layout(&l);
        }
        DELETE if !active.is_empty() => p.remove_track_layout(scope, &active),
        _ => return Choice::Nothing,
    }
    Choice::Done
}

/// The name a new layout is offered: the view's word, else the first "word n" free.
pub fn new_name(p: &Project, scope: Scope) -> String {
    let taken: Vec<String> = p
        .track_layouts_of(scope)
        .into_iter()
        .map(|l| l.name)
        .collect();
    first_free(words(scope).1, &taken)
}

/// A new layout's name typed: captured from what is on screen now and made active (a layout saved
/// and not looked at is not what "save as" means). Refused when empty or another layout's -- saving
/// over it would replace that layout without asking. True when it was taken.
pub fn save_new(p: &mut Project, scope: Scope, text: &str) -> bool {
    let Some(name) = accepted(text) else {
        return false;
    };
    if p.track_layouts_of(scope).iter().any(|l| l.name == name) {
        return false;
    }
    let l = p.capture_track_layout(scope, &name);
    p.save_track_layout(&l);
    p.set_active_track_layout(scope, &name);
    true
}

/// The active layout renamed to `text`: refused when empty or another layout's.
pub fn rename(p: &mut Project, scope: Scope, from: &str, text: &str) -> bool {
    accepted(text).is_some_and(|name| p.rename_track_layout(scope, from, &name))
}
