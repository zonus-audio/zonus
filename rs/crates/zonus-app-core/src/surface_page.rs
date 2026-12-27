//! Settings > Menus and Settings > Context Menus (the C++ `MenusTab` and `ContextMenusTab`),
//! without their widgets: which menu is edited -- a menu of the bar, or the command section the
//! user appends to the Clip, Comp, Track or Mixer menu -- and its list in the shared command-list
//! editor. Every edit is written into the shell model at once, cleaned of commands this build does
//! not know (C++ `applyMenuBarSpec`, `applyContextMenus`); the menus are made from the model each
//! time they open, so nothing else needs refreshing. The menu bar's menus are not added, renamed
//! or removed here, as in C++.

use zonus_box::Value;

use crate::command_list::{CommandList, ListEdit, ListOptions};
use crate::command_surface_defaults::{default_context_menus, default_menu_bar};
use crate::command_surfaces::{CommandItem, ContextMenus, MenuBarSpec, sanitize_items};
use crate::commands::{CommandId, NameContext};
use crate::shell_model::ShellModel;

/// Which surface a page edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    MenuBar,
    ContextMenus,
}

/// The context menus' sections, in the order the picker lists them.
pub const CONTEXT_SCOPES: [&str; 4] = ["Clip", "Comp", "Track", "Mixer"];

/// A Menus or Context Menus page: the menu chosen and its list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurfacePage {
    pub surface: Surface,
    /// The menu chosen (an index into `choices`).
    pub scope: usize,
    pub list: CommandList,
}

fn section(c: &mut ContextMenus, scope: usize) -> &mut Vec<CommandItem> {
    match scope {
        1 => &mut c.comp,
        2 => &mut c.track,
        3 => &mut c.mixer,
        _ => &mut c.clip,
    }
}

impl SurfacePage {
    /// The page on the first menu, as the model holds it.
    pub fn new(surface: Surface, model: &ShellModel) -> Self {
        let mut p = Self {
            surface,
            scope: 0,
            list: CommandList::default(),
        };
        p.select(model, 0);
        p
    }

    pub fn options(&self) -> ListOptions {
        ListOptions::MENU
    }

    /// What the picker beside "Menu" offers.
    pub fn choices(&self, model: &ShellModel) -> Vec<String> {
        match self.surface {
            Surface::MenuBar => model
                .menu_bar
                .menus
                .iter()
                .map(|m| m.title.clone())
                .collect(),
            Surface::ContextMenus => CONTEXT_SCOPES.iter().map(|s| s.to_string()).collect(),
        }
    }

    /// Menu `i` chosen: its list as the model holds it, nothing selected.
    pub fn select(&mut self, model: &ShellModel, i: usize) {
        let count = self.choices(model).len();
        self.scope = i.min(count.saturating_sub(1));
        self.list = CommandList::new(self.items(model));
    }

    fn items(&self, model: &ShellModel) -> Vec<CommandItem> {
        match self.surface {
            Surface::MenuBar => model
                .menu_bar
                .menus
                .get(self.scope)
                .map(|m| m.items.clone())
                .unwrap_or_default(),
            Surface::ContextMenus => section(&mut model.context_menus.clone(), self.scope).clone(),
        }
    }

    /// What Reset hands back: the shipped menu of the same title, or an empty section.
    fn defaults(&self, model: &ShellModel) -> Option<Vec<CommandItem>> {
        match self.surface {
            Surface::MenuBar => {
                let title = &model.menu_bar.menus.get(self.scope)?.title;
                let shipped = default_menu_bar()
                    .menus
                    .into_iter()
                    .find(|m| &m.title == title);
                Some(shipped.map(|m| m.items).unwrap_or_default())
            }
            Surface::ContextMenus => Some(Vec::new()),
        }
    }

    pub fn reset_enabled(&self) -> bool {
        true
    }

    /// `edit` carried out and written into the model, cleaned of unknown commands; true when the
    /// model changed (the caller stores it).
    pub fn edit(&mut self, model: &mut ShellModel, edit: ListEdit) -> bool {
        let defaults = self.defaults(model);
        if !self.list.apply(edit, defaults) {
            return false;
        }
        let known = |raw: i32| {
            model
                .command_name(CommandId(raw as u32), &NameContext::default())
                .is_some()
        };
        let mut items = self.list.items.clone();
        sanitize_items(&mut items, &known);
        if items.len() != self.list.items.len() {
            self.list.items = items.clone();
            self.list.selected = None;
        }
        match self.surface {
            Surface::MenuBar => {
                let Some(m) = model.menu_bar.menus.get_mut(self.scope) else {
                    return false;
                };
                m.items = items;
            }
            Surface::ContextMenus => *section(&mut model.context_menus, self.scope) = items,
        }
        true
    }
}

/// The menu bar as `ui.json` keeps it: nothing when it is the shipped one, so a later build's new
/// commands still reach it (C++ `persistMenuBar`).
pub fn menu_bar_value(bar: &MenuBarSpec) -> Value {
    if *bar == default_menu_bar() {
        Value::Void
    } else {
        bar.to_value()
    }
}

/// The context menus' sections as `ui.json` keeps them: nothing when all are empty.
pub fn context_menus_value(c: &ContextMenus) -> Value {
    if *c == default_context_menus() {
        Value::Void
    } else {
        c.to_value()
    }
}
