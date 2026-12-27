//! Editing a toolbar on the toolbar (the C++ `ToolbarStripEditing`): a right press on an item or on
//! the bar opens the item menu -- Add Command (by category), Add Widget, Add Separator, Add Flexible
//! Space, Remove from Toolbar, the bar's button mode and Customize Toolbar... -- and an item dragged
//! with the `toolbar.edit` role's modifier moves to where it is dropped, or is copied there with
//! `drag.copy`'s. A drop outside every toolbar changes nothing.
//!
//! The view knows where its items are; this knows what they are. A strip shows only some of its
//! toolbar's items (`ShellModel::toolbar_entries_at`), so everything here is in the toolbar's own
//! item indices.

use crate::command_list::picker_entries;
use crate::command_surface_merge::move_toolbar_item;
use crate::command_surfaces::{CommandItem, DisplayMode};
use crate::commands::NameContext;
use crate::menu_rows::{MenuRow, item};
use crate::shell_model::ShellModel;
use crate::toolbar_page::TOOLBAR_WIDGETS;

/// What a toolbar item dragged carries (C++ `kDragKind`'s description): its toolbar and index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarItemDrag {
    pub toolbar: String,
    pub index: usize,
}

/// One edit made on a strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StripEdit {
    Insert {
        toolbar: String,
        at: usize,
        item: CommandItem,
    },
    Remove {
        toolbar: String,
        index: usize,
    },
    Mode {
        toolbar: String,
        mode: DisplayMode,
    },
    Move {
        from: ToolbarItemDrag,
        to_toolbar: String,
        to: usize,
        copy: bool,
    },
    /// Customize Toolbar...: Settings > Toolbar, on this toolbar.
    Customize {
        toolbar: String,
    },
}

/// Where an item placed at `pos` along the bar goes, as an index into the toolbar's items: before
/// the first shown item whose middle is past it, else after the toolbar's last item. `shown` holds
/// each shown item's toolbar index and its extent along the bar (start, end), in bar order.
pub fn insertion_index(shown: &[(usize, f32, f32)], items: usize, pos: f32) -> usize {
    shown
        .iter()
        .find(|(_, a, b)| pos < (a + b) / 2.0)
        .map_or(items, |(i, ..)| *i)
}

/// The shown item under `pos` along the bar, as a toolbar index.
pub fn item_at(shown: &[(usize, f32, f32)], pos: f32) -> Option<usize> {
    shown
        .iter()
        .find(|(_, a, b)| (*a..*b).contains(&pos))
        .map(|(i, ..)| *i)
}

// The menu's ids, its own (it is a popup of the strip's).
const SEPARATOR: u32 = 1;
const SPACER: u32 = 2;
const REMOVE: u32 = 3;
const MODE: u32 = 10;
const CUSTOMIZE: u32 = 20;
const WIDGET: u32 = 500;
const COMMAND: u32 = 0x1000_0000;

/// The modes in the menu's order, under "Toolbar buttons".
const MODES: [(DisplayMode, &str); 3] = [
    (DisplayMode::IconAndText, "Icon + Text"),
    (DisplayMode::Icon, "Icon"),
    (DisplayMode::Text, "Text"),
];

/// The item menu of toolbar `toolbar`; `on_item` says whether the press was on an item (then
/// Remove from Toolbar is offered).
pub fn item_menu(
    model: &ShellModel,
    ctx: &NameContext,
    toolbar: &str,
    on_item: bool,
) -> Vec<MenuRow> {
    let mut categories: Vec<(String, Vec<MenuRow>)> = Vec::new();
    for e in picker_entries(model, ctx, &|_| true) {
        let row = item(COMMAND + e.id.0, &e.name);
        match categories.iter_mut().find(|(c, _)| *c == e.category) {
            Some((_, rows)) => rows.push(row),
            None => categories.push((e.category, vec![row])),
        }
    }
    let commands = categories
        .into_iter()
        .map(|(title, rows)| MenuRow::Submenu { title, rows })
        .collect();
    let widgets = (TOOLBAR_WIDGETS.iter().enumerate())
        .map(|(i, (_, title))| item(WIDGET + i as u32, title))
        .collect();
    let mut rows = vec![
        MenuRow::Submenu {
            title: "Add Command".into(),
            rows: commands,
        },
        MenuRow::Submenu {
            title: "Add Widget".into(),
            rows: widgets,
        },
        item(SEPARATOR, "Add Separator"),
        item(SPACER, "Add Flexible Space"),
    ];
    if on_item {
        rows.push(MenuRow::Separator);
        rows.push(item(REMOVE, "Remove from Toolbar"));
    }
    rows.push(MenuRow::Separator);
    rows.push(MenuRow::Header("Toolbar buttons".into()));
    let mode = model.toolbar(toolbar).map(|t| t.display_mode);
    for (i, (m, label)) in MODES.iter().enumerate() {
        rows.push(MenuRow::Item {
            id: MODE + i as u32,
            label: (*label).into(),
            enabled: true,
            checked: Some(mode == Some(*m)),
            decor: None,
        });
    }
    rows.push(MenuRow::Separator);
    rows.push(item(CUSTOMIZE, "Customize Toolbar\u{2026}"));
    rows
}

/// What item-menu choice `id` does, the press having been on item `on` (None: the bar) with `at`
/// the insertion index under it.
pub fn menu_choice(toolbar: &str, on: Option<usize>, at: usize, id: u32) -> Option<StripEdit> {
    let toolbar = toolbar.to_string();
    let insert = |item| StripEdit::Insert {
        toolbar: toolbar.clone(),
        at,
        item,
    };
    Some(match id {
        SEPARATOR => insert(CommandItem::Separator),
        SPACER => insert(CommandItem::Spacer),
        REMOVE => StripEdit::Remove {
            toolbar,
            index: on?,
        },
        CUSTOMIZE => StripEdit::Customize { toolbar },
        _ if (MODE..MODE + 3).contains(&id) => StripEdit::Mode {
            toolbar,
            mode: MODES[(id - MODE) as usize].0,
        },
        _ if id >= COMMAND => insert(CommandItem::Command((id - COMMAND) as i32)),
        _ if id >= WIDGET => {
            let (w, _) = TOOLBAR_WIDGETS.get((id - WIDGET) as usize)?;
            insert(CommandItem::Widget((*w).to_string()))
        }
        _ => return None,
    })
}

/// `edit` made on the model's toolbars; whether they changed (the caller then stores them and
/// makes the strips again). Customize changes nothing here.
pub fn apply(model: &mut ShellModel, edit: &StripEdit) -> bool {
    let bar = |model: &mut ShellModel, id: &str| model.toolbars.iter().position(|t| t.id == id);
    match edit {
        StripEdit::Insert { toolbar, at, item } => {
            let Some(b) = bar(model, toolbar) else {
                return false;
            };
            let items = &mut model.toolbars[b].items;
            items.insert((*at).min(items.len()), item.clone());
            true
        }
        StripEdit::Remove { toolbar, index } => {
            let Some(b) = bar(model, toolbar) else {
                return false;
            };
            let items = &mut model.toolbars[b].items;
            if *index >= items.len() {
                return false;
            }
            items.remove(*index);
            true
        }
        StripEdit::Mode { toolbar, mode } => {
            let Some(b) = bar(model, toolbar) else {
                return false;
            };
            let t = &mut model.toolbars[b];
            let changed = t.display_mode != *mode;
            t.display_mode = *mode;
            changed
        }
        StripEdit::Move {
            from,
            to_toolbar,
            to,
            copy,
        } => move_toolbar_item(
            &mut model.toolbars,
            &from.toolbar,
            from.index,
            to_toolbar,
            *to,
            *copy,
        ),
        StripEdit::Customize { .. } => false,
    }
}
