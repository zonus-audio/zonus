//! Settings > Menus and Settings > Context Menus (the C++ `MenusTab`, `ContextMenusTab`): "Menu"
//! and a picker of which one, and its list in the shared command-list editor under it. It shows
//! `surface_page`'s page and reports [`SurfaceAction`]s; `show_list` gives the list its rows again.

use zonus_app_core::command_list::{ListOptions, ListRow};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{Action, Combo, ComboAction, Container, Label, Ui, WidgetId};

use crate::arrangement::{fixed, grow_row};
use crate::command_list_view::{CommandListAction, CommandListView};
use crate::settings_theme::tokens as t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurfaceAction {
    /// The picker chose menu `index`.
    Select(usize),
    List(CommandListAction),
}

/// What the page shows: the menus to pick from, the one picked, its rows.
pub struct SurfaceShown<'a> {
    pub choices: &'a [String],
    pub scope: usize,
    pub rows: &'a [ListRow],
    /// The row chosen.
    pub selected: Option<usize>,
    pub options: ListOptions,
    pub reset_live: bool,
}

const ROW: f32 = 26.0;

pub struct SurfacePageView {
    page: WidgetId,
    picker: Option<WidgetId>,
    pub list: Option<CommandListView>,
}

impl SurfacePageView {
    pub fn build(ui: &mut Ui, page: WidgetId, v: &SurfaceShown) -> Option<Self> {
        ui.set_style(
            page,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(12.0),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(8.0),
                },
                ..Style::DEFAULT
            },
        );
        let mut me = Self {
            page,
            picker: None,
            list: None,
        };
        me.show(ui, v);
        Some(me)
    }

    /// The page made again.
    pub fn show(&mut self, ui: &mut Ui, v: &SurfaceShown) {
        for id in ui.children(self.page).to_vec() {
            ui.remove(id);
        }
        self.picker = None;
        self.list = None;
        let _ = self.fill(ui, v);
    }

    fn fill(&mut self, ui: &mut Ui, v: &SurfaceShown) -> Option<()> {
        let row = ui.add_child_styled(
            self.page,
            Container::new(),
            Style {
                align_items: AlignItems::CENTER,
                gap: zonus_ui::taffy::Size {
                    width: length(8.0),
                    height: length(0.0),
                },
                ..grow_row(Some(ROW))
            },
        )?;
        ui.add_child_styled(
            row,
            Label::new("Menu").with_token(t::LABEL),
            fixed(length(54.0), auto()),
        )?;
        let names: Vec<&str> = v.choices.iter().map(String::as_str).collect();
        self.picker = ui.add_child_styled(
            row,
            Combo::new(&names, v.scope).with_label("Menu"),
            fixed(length(160.0), length(ROW)),
        );
        self.list =
            CommandListView::build(ui, self.page, v.rows, v.selected, v.options, v.reset_live);
        Some(())
    }

    /// Only the list again, so an open picker stays open for the next pick.
    pub fn show_list(&mut self, ui: &mut Ui, rows: &[ListRow], selected: Option<usize>) {
        if let Some(l) = self.list.as_mut() {
            l.show(ui, rows, selected);
        }
    }

    pub fn owns(&self, action: &Action) -> bool {
        Some(action.source) == self.picker || self.list.as_ref().is_some_and(|l| l.owns(action))
    }

    pub fn on_action(&self, action: &Action) -> Option<SurfaceAction> {
        if let Some(a) = self.list.as_ref().and_then(|l| l.on_action(action)) {
            return Some(SurfaceAction::List(a));
        }
        match action.get::<ComboAction>() {
            Some(&ComboAction::Selected(i)) if Some(action.source) == self.picker => {
                Some(SurfaceAction::Select(i))
            }
            _ => None,
        }
    }
}
