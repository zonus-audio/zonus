//! The mixer's layouts and separators (C++ `MixerView::handleLayoutMenu`, `typeLayoutName`,
//! `beginRenameLayout`, `newLayoutTyped`, `insertSeparator`, the header's layout name): the Layout
//! submenu -- the default (the project's own order), the saved layouts, save as new, save over,
//! rename, delete, add a separator -- and a layout's separator rows, narrow columns among the strips.
//!
//! A new layout's name and a rename are typed over the layout's name in the header, never in a
//! dialog. A separator is a row of a LAYOUT: the default layout is the project, which has no place
//! for one, so "Add separator" there first makes a layout (its name typed), then adds it.

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::track_layouts::{Entry, Scope, reconcile};

use crate::geometry::Rect;
use crate::menu_rows::{MenuRow, item_if};
use crate::mixer::Mixer;
use crate::track_layout_menu::{self as tlm, Choice};

/// A separator row's column (C++ `kSeparatorW`).
pub const SEPARATOR_W: i32 = 14;
/// The right of the header where the layout's name stands and is typed (`kLayoutNameSlotW`).
pub const NAME_SLOT_W: i32 = 170;

const BASE: u32 = 0xF300_0000;
pub const DEFAULT: u32 = BASE + 300;
/// A saved layout 301 + i.
pub const SAVED: u32 = BASE + 301;
pub const SAVE_NEW: u32 = BASE + 340;
pub const SAVE_OVER: u32 = BASE + 341;
pub const RENAME: u32 = BASE + 342;
pub const DELETE: u32 = BASE + 343;
pub const ADD_SEPARATOR: u32 = BASE + 344;

/// A separator in the mixer's row: before strip `before` (the strips' count: after the last).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Separator {
    pub before: usize,
    pub label: String,
    pub colour: u32,
}

/// A name being typed in the header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutTyping {
    /// A new layout's, captured from the screen; then a separator added to it, when that asked.
    New { then_separator: bool },
    /// The active layout's.
    Rename(String),
}

/// What a choice from the Layout submenu asks of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutChoice {
    /// The project changed (a layout switched, saved, deleted, a separator added).
    Done,
    /// A name to type in the header, holding `text`.
    Type(LayoutTyping, String),
    Nothing,
}

/// Whether `id` is the Layout submenu's.
pub fn is_layout_item(id: u32) -> bool {
    (DEFAULT..=ADD_SEPARATOR).contains(&id)
}

/// The header's caption for the layout in effect, and whether it is a named one (drawn in the
/// accent then, muted for the default).
pub fn label(p: &Project) -> (String, bool) {
    tlm::label(p, Scope::Mixer)
}

/// Where the layout's name stands: a slot at the right of the header band `header`.
pub fn name_slot(header: Rect) -> Rect {
    let slot = header.reduced(8, 3);
    let w = NAME_SLOT_W.min(slot.w / 2);
    Rect::new(slot.right() - w, slot.y, w, slot.h)
}

/// The Layout submenu, titled with the layout in effect.
pub fn layout_menu(p: &Project) -> MenuRow {
    let active = p.active_track_layout_name(Scope::Mixer);
    let named = !active.is_empty();
    let mut rows = tlm::rows(p, Scope::Mixer, DEFAULT);
    rows.push(MenuRow::Separator);
    rows.push(item_if(ADD_SEPARATOR, "Add separator", true));
    MenuRow::Submenu {
        title: if named {
            format!("Layout  -  {active}")
        } else {
            "Layout".into()
        },
        rows,
    }
}

/// A choice `id` from the Layout submenu; `selected` is the track a separator goes before.
pub fn perform(p: &mut Project, id: u32, selected: Option<Uuid>) -> LayoutChoice {
    let active = p.active_track_layout_name(Scope::Mixer);
    match id {
        ADD_SEPARATOR if active.is_empty() => {
            return LayoutChoice::Type(
                LayoutTyping::New {
                    then_separator: true,
                },
                new_name(p),
            );
        }
        ADD_SEPARATOR => insert_separator(p, selected),
        _ => {
            return match tlm::perform(p, Scope::Mixer, DEFAULT, id) {
                Choice::Done => LayoutChoice::Done,
                Choice::New(name) => LayoutChoice::Type(
                    LayoutTyping::New {
                        then_separator: false,
                    },
                    name,
                ),
                Choice::Rename(name) => {
                    LayoutChoice::Type(LayoutTyping::Rename(name.clone()), name)
                }
                Choice::Nothing => LayoutChoice::Nothing,
            };
        }
    }
    LayoutChoice::Done
}

/// The name a new layout is offered: "Mix", else the first "Mix n" free.
pub fn new_name(p: &Project) -> String {
    tlm::new_name(p, Scope::Mixer)
}

/// A name typed for `what`: trimmed, refused when empty or another layout's (saving over it would
/// replace that layout without asking). True when it was taken.
pub fn typed(p: &mut Project, what: &LayoutTyping, text: &str, selected: Option<Uuid>) -> bool {
    match what {
        LayoutTyping::Rename(from) => tlm::rename(p, Scope::Mixer, from, text),
        LayoutTyping::New { then_separator } => {
            if !tlm::save_new(p, Scope::Mixer, text) {
                return false;
            }
            if *then_separator {
                insert_separator(p, selected);
            }
            true
        }
    }
}

/// A separator before `selected`'s strip, or at the front when none is selected -- the one place
/// the person has pointed at.
pub fn insert_separator(p: &mut Project, selected: Option<Uuid>) {
    let Some(mut l) = p.active_track_layout(Scope::Mixer) else {
        return;
    };
    l.entries = reconcile(&l, &p.track_box_ids_in_order());
    let at = selected
        .and_then(|t| {
            l.entries
                .iter()
                .position(|e| !e.is_separator() && e.track == t)
        })
        .unwrap_or(0);
    l.entries.insert(at, Entry::separator("Group", 0));
    p.save_track_layout(&l);
}

/// The separators among `rows` (the mixer's rows, as `Project::mixer_rows`), each placed before
/// the strip that follows it among the tracks `shown` keeps.
pub fn separators_of(rows: &[Entry], shown: &dyn Fn(&Entry) -> bool) -> Vec<Separator> {
    let mut out = Vec::new();
    let mut strips = 0;
    for e in rows {
        if e.is_separator() {
            out.push(Separator {
                before: strips,
                label: e.label.clone(),
                colour: e.colour,
            });
        } else if shown(e) {
            strips += 1;
        }
    }
    out
}

impl Mixer {
    /// How many separator columns stand before strip `i`.
    pub fn separators_before(&self, i: usize) -> i32 {
        self.separators.iter().filter(|s| s.before <= i).count() as i32
    }

    /// The separators' columns as placed in the panel, with what they say.
    pub fn placed_separators(&self) -> Vec<(Rect, &Separator)> {
        let area = self.tracks_area();
        let mut x = area.x - self.scroll_x;
        let mut out = Vec::new();
        for i in 0..=self.strips.len() {
            for s in self.separators.iter().filter(|s| s.before == i) {
                if x + SEPARATOR_W > area.x && x < area.right() {
                    out.push((Rect::new(x, area.y, SEPARATOR_W, area.h), s));
                }
                x += SEPARATOR_W;
            }
            if let Some(t) = self.strips.get(i) {
                x += self.strip_width(t.id);
            }
        }
        out
    }
}
