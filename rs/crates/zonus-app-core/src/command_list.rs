//! The command-list editor every settings tab that lists commands shares (the C++
//! `CommandItemListEditor`: Toolbar, Menus, Context Menus, Macros) and the search it adds from (the
//! C++ `CommandPicker`), without their widgets.
//!
//! The editor holds an ordered list of `CommandItem`s and a selection; every change goes through
//! the tested helpers of `command_surfaces` and is reported back so the caller applies and stores
//! it at once. The picker lists the commands the caller allows -- by category, in the order the
//! commands are registered -- filtered by words that must all appear in the name, the category or a
//! shortcut; Enter adds the highlighted one and the picker stays open for the next.

use crate::command_ids::{ALL, CommandId};
use crate::command_surfaces::{CommandItem, insert_item, move_item, remove_item};
use crate::commands::{NameContext, info, search_matches, search_words};
use crate::keys::KeyPress;
use crate::shell_model::ShellModel;

/// One command the picker can add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerEntry {
    pub id: CommandId,
    pub name: String,
    pub category: String,
    pub keys: Vec<KeyPress>,
}

/// Every command `can_add` allows, grouped by category in the order categories first appear among
/// the registered commands, then the user's macros under "Macros".
pub fn picker_entries(
    model: &ShellModel,
    ctx: &NameContext,
    can_add: &dyn Fn(CommandId) -> bool,
) -> Vec<PickerEntry> {
    let mut categories: Vec<&str> = Vec::new();
    for id in ALL {
        if let Some(i) = info(*id)
            && !categories.contains(&i.category)
        {
            categories.push(i.category);
        }
    }
    let entry = |id: CommandId, category: &str| {
        let (name, _) = model.command_name(id, ctx)?;
        Some(PickerEntry {
            id,
            name,
            category: category.to_string(),
            keys: model.keymap.keys_for(id).to_vec(),
        })
    };
    let mut out = Vec::new();
    for c in categories {
        for id in ALL {
            if info(*id).is_some_and(|i| i.category == c)
                && can_add(*id)
                && let Some(e) = entry(*id, c)
            {
                out.push(e);
            }
        }
    }
    for m in model.macros.all() {
        if can_add(m.id)
            && let Some(e) = entry(m.id, "Macros")
        {
            out.push(e);
        }
    }
    out
}

/// The picker's state: the entries, what is typed, the matches and the highlighted one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandPicker {
    pub entries: Vec<PickerEntry>,
    pub query: String,
    /// Indices into `entries`, in order.
    pub shown: Vec<usize>,
    /// The highlighted match (an index into `shown`): the first, which is what Enter takes.
    pub highlighted: Option<usize>,
}

impl CommandPicker {
    pub const HINT: &'static str = "Enter adds and stays open. Esc closes.";
    pub const NO_MATCH: &'static str = "No command matches";

    pub fn new(entries: Vec<PickerEntry>) -> Self {
        let mut p = Self {
            entries,
            ..Self::default()
        };
        p.set_query("");
        p
    }

    /// The matches for `text`: every word in the name, the category or a shortcut.
    pub fn set_query(&mut self, text: &str) {
        self.query = text.to_string();
        let words = search_words(text);
        self.shown = (0..self.entries.len())
            .filter(|&i| {
                let e = &self.entries[i];
                let keys: Vec<String> = e.keys.iter().map(KeyPress::description).collect();
                search_matches(&words, &e.name, &e.category, &keys)
            })
            .collect();
        self.highlighted = (!self.shown.is_empty()).then_some(0);
    }

    pub fn hint(&self) -> &'static str {
        if self.shown.is_empty() {
            Self::NO_MATCH
        } else {
            Self::HINT
        }
    }

    /// Up (-1) or Down (+1) through the matches, held at the ends.
    pub fn step(&mut self, delta: i32) {
        if let Some(h) = self.highlighted {
            let last = self.shown.len().saturating_sub(1) as i32;
            self.highlighted = Some((h as i32 + delta).clamp(0, last) as usize);
        }
    }

    /// The command at match `row` (the highlighted one for None).
    pub fn pick(&self, row: Option<usize>) -> Option<CommandId> {
        let r = row.or(self.highlighted)?;
        self.shown.get(r).map(|&i| self.entries[i].id)
    }
}

/// How a list is edited: a toolbar's layout, a menu, or a macro's sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListOptions {
    pub separators: bool,
    pub spacers: bool,
    pub reset: bool,
    /// Rows numbered 1, 2, 3: the order is the meaning.
    pub numbered: bool,
    /// The live controls offered beside the commands (a toolbar's).
    pub widgets: bool,
    /// A command row's icon chosen (a toolbar's).
    pub icons: bool,
}

impl ListOptions {
    /// A macro's steps: a plain sequence of commands.
    pub const SEQUENCE: Self = Self {
        separators: false,
        spacers: false,
        reset: false,
        numbered: true,
        widgets: false,
        icons: false,
    };

    /// A menu or a context menu's section: commands and separators, Reset to its defaults.
    pub const MENU: Self = Self {
        separators: true,
        spacers: false,
        reset: true,
        numbered: false,
        widgets: false,
        icons: false,
    };
}

/// One edit of a list, as its buttons and the picker ask for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListEdit {
    AddCommand(CommandId),
    AddSeparator,
    AddSpacer,
    /// A live control by widget id (a toolbar's).
    AddWidget(String),
    Remove,
    Up,
    Down,
    /// Back to the list's defaults.
    Reset,
}

/// One row as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRow {
    pub number: Option<usize>,
    pub text: String,
    /// A short note at the row's right ("opens a dialog"), or empty.
    pub note: String,
    /// The icon a command's button shows, by key, in a list that shows icons; None elsewhere.
    pub icon: Option<String>,
}

/// The editor's list and selection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandList {
    pub items: Vec<CommandItem>,
    pub selected: Option<usize>,
}

impl CommandList {
    pub fn new(items: Vec<CommandItem>) -> Self {
        Self {
            items,
            selected: None,
        }
    }

    /// The rows, `name` naming a command (None: one this build does not know) and `note` noting it.
    pub fn rows(
        &self,
        options: ListOptions,
        name: &dyn Fn(CommandId) -> Option<String>,
        note: &dyn Fn(CommandId) -> String,
    ) -> Vec<ListRow> {
        self.items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let (text, n) = match it {
                    CommandItem::Command(raw) => {
                        let id = CommandId(*raw as u32);
                        (
                            name(id).unwrap_or_else(|| format!("(unknown command {raw})")),
                            note(id),
                        )
                    }
                    CommandItem::Separator => {
                        ("\u{2014}\u{2014}\u{2014} separator".into(), String::new())
                    }
                    CommandItem::Spacer => ("<flexible spacer>".into(), String::new()),
                    CommandItem::Widget(w) => (crate::toolbar_page::widget_title(w), String::new()),
                    CommandItem::Submenu { title, .. } => {
                        (format!("Submenu: {title}"), String::new())
                    }
                    CommandItem::Placeholder(k) => (format!("[dynamic: {k}]"), String::new()),
                };
                ListRow {
                    number: options.numbered.then_some(i + 1),
                    text,
                    note: n,
                    icon: None,
                }
            })
            .collect()
    }

    /// Where an added item goes: after the selected row, else at the end.
    fn insert_pos(&self) -> usize {
        self.selected.map_or(self.items.len(), |r| r + 1)
    }

    /// A command added after the selection, which it becomes, so a run of picks lands in order.
    pub fn add_command(&mut self, id: CommandId) {
        let pos = self.insert_pos();
        insert_item(&mut self.items, pos, CommandItem::Command(id.0 as i32));
        self.selected = Some(pos.min(self.items.len() - 1));
    }

    pub fn add_separator(&mut self) {
        let pos = self.insert_pos();
        insert_item(&mut self.items, pos, CommandItem::Separator);
    }

    pub fn add_spacer(&mut self) {
        let pos = self.insert_pos();
        insert_item(&mut self.items, pos, CommandItem::Spacer);
    }

    /// `edit` carried out, `defaults` being what Reset hands back (None: Reset does nothing). True
    /// when the list changed.
    pub fn apply(&mut self, edit: ListEdit, defaults: Option<Vec<CommandItem>>) -> bool {
        match edit {
            ListEdit::AddCommand(id) => self.add_command(id),
            ListEdit::AddSeparator => self.add_separator(),
            ListEdit::AddSpacer => self.add_spacer(),
            ListEdit::AddWidget(w) => {
                let pos = self.insert_pos();
                insert_item(&mut self.items, pos, CommandItem::Widget(w));
            }
            ListEdit::Remove => return self.remove(),
            ListEdit::Up => return self.move_selected(-1),
            ListEdit::Down => return self.move_selected(1),
            ListEdit::Reset => {
                let Some(d) = defaults else {
                    return false;
                };
                self.items = d;
                self.selected = None;
            }
        }
        true
    }

    /// The selected row removed; false with none.
    pub fn remove(&mut self) -> bool {
        let Some(r) = self.selected.filter(|r| *r < self.items.len()) else {
            return false;
        };
        remove_item(&mut self.items, r);
        self.selected = None;
        true
    }

    /// The selected row moved up (-1) or down (+1), the selection with it.
    pub fn move_selected(&mut self, delta: i64) -> bool {
        let Some(r) = self.selected else {
            return false;
        };
        if !move_item(&mut self.items, r, delta) {
            return false;
        }
        self.selected = Some((r as i64 + delta) as usize);
        true
    }
}
