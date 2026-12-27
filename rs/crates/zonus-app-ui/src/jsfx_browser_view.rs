//! Get JSFX Effects (C++ `JsfxBrowserComponent`): the repository, Fetch / Add / Remove, a filter,
//! the index's effects (several may be chosen), Select all, Install, and a status line. The model is
//! `zonus-app-core`'s `jsfx_repository`; this draws and reports.

use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Combo, ComboAction, Container, FieldAction, Label, TextField, Ui,
    WidgetId,
};

use crate::arrangement::{grow, grow_row};
use crate::browser_list::{BrowserList, BrowserListAction, ListRow};
use crate::fx_theme::tokens as t;

pub const TITLE: &str = "Get JSFX Effects";
pub const SIZE: (f32, f32) = (820.0, 520.0);

#[derive(Clone, Debug, PartialEq)]
pub enum JsfxAction {
    Repository(usize),
    Fetch,
    Add,
    Remove,
    Filter(String),
    List(BrowserListAction),
    SelectAll,
    Install,
}

pub struct JsfxBrowserView {
    repo: WidgetId,
    fetch: WidgetId,
    add: WidgetId,
    remove: WidgetId,
    filter: WidgetId,
    list: WidgetId,
    status: WidgetId,
    select_all: WidgetId,
    install: WidgetId,
}

fn row(h: f32) -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(6.0),
            height: length(0.0),
        },
        flex_shrink: 0.0,
        ..grow_row(Some(h))
    }
}

fn button(w: f32) -> Style {
    Style {
        size: zonus_ui::taffy::Size {
            width: length(w),
            height: length(24.0),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

impl JsfxBrowserView {
    pub fn build(ui: &mut Ui, root: WidgetId) -> Option<Self> {
        ui.set_style(
            root,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(10.0),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(8.0),
                },
                ..Style::DEFAULT
            },
        );
        let top = ui.add_child_styled(root, Container::new(), row(26.0))?;
        let repo = ui.add_child_styled(top, Combo::new(&[""], 0), grow())?;
        let fetch = ui.add_child_styled(top, Button::new("Fetch").compact(), button(80.0))?;
        let add = ui.add_child_styled(top, Button::new("Add\u{2026}").compact(), button(80.0))?;
        let remove = ui.add_child_styled(top, Button::new("Remove").compact(), button(80.0))?;
        let filter = ui.add_child_styled(
            root,
            TextField::new("").with_options(zonus_ui::FieldOptions {
                placeholder: Some("Filter by name, category or author".into()),
                ..zonus_ui::FieldOptions::default()
            }),
            Style {
                size: zonus_ui::taffy::Size {
                    width: auto(),
                    height: length(24.0),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            },
        )?;
        let list = ui.add_child_styled(root, BrowserList::new(22.0), grow())?;
        let bottom = ui.add_child_styled(root, Container::new(), row(26.0))?;
        let status = ui.add_child_styled(bottom, Label::new("").with_token(t::SMALL), grow())?;
        let select_all =
            ui.add_child_styled(bottom, Button::new("Select all").compact(), button(90.0))?;
        let install =
            ui.add_child_styled(bottom, Button::new("Install").compact(), button(100.0))?;
        Some(Self {
            repo,
            fetch,
            add,
            remove,
            filter,
            list,
            status,
            select_all,
            install,
        })
    }

    pub fn list(&self) -> WidgetId {
        self.list
    }

    /// The repositories' names, the chosen one, and whether it can be removed (a user's).
    pub fn show_repositories(&self, ui: &mut Ui, names: &[String], chosen: usize, removable: bool) {
        let items: Vec<&str> = names.iter().map(String::as_str).collect();
        ui.with_widget::<Combo, _>(self.repo, |c, ctx| c.set_items(ctx, &items, chosen));
        ui.with_widget::<Button, _>(self.remove, |b, ctx| b.set_enabled(ctx, removable));
    }

    pub fn show_rows(&self, ui: &mut Ui, rows: Vec<ListRow>, selected: Vec<usize>) {
        ui.with_widget::<BrowserList, _>(self.list, |l, ctx| {
            l.set_rows(ctx, rows);
            l.set_selected(ctx, selected);
        });
    }

    pub fn set_status(&self, ui: &mut Ui, text: &str) {
        let text = text.to_string();
        ui.with_widget::<Label, _>(self.status, |l, ctx| l.set_text(ctx, text));
    }

    /// The widget a prompt asking for a repository is opened from.
    pub fn add_button(&self) -> WidgetId {
        self.add
    }

    pub fn on_action(&self, action: &Action) -> Option<JsfxAction> {
        let s = action.source;
        if let Some(a) = action.get::<BrowserListAction>() {
            return (s == self.list).then(|| JsfxAction::List(a.clone()));
        }
        if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>() {
            return (s == self.repo).then_some(JsfxAction::Repository(*i));
        }
        if let Some(FieldAction::Edited(text)) = action.get::<FieldAction>() {
            return (s == self.filter).then(|| JsfxAction::Filter(text.clone()));
        }
        if action.get::<ButtonAction>().is_some() {
            return match s {
                s if s == self.fetch => Some(JsfxAction::Fetch),
                s if s == self.add => Some(JsfxAction::Add),
                s if s == self.remove => Some(JsfxAction::Remove),
                s if s == self.select_all => Some(JsfxAction::SelectAll),
                s if s == self.install => Some(JsfxAction::Install),
                _ => None,
            };
        }
        None
    }
}
