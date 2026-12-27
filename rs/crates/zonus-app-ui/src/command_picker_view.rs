//! What Add Command opens (the C++ `CommandPicker`): a popup with a search field over the commands
//! the list allows, the matches with their category and shortcut, and a hint. Typing filters; Up
//! and Down move the highlight; Enter adds the highlighted match and the picker stays open for the
//! next, its text selected; a click or a double click on a match adds it; Escape or a click outside
//! closes it. It shows `command_list::CommandPicker` and reports [`PickerAction`]s.

use zonus_app_core::command_list::CommandPicker;
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Container, FieldAction, FieldOptions, Label, List, ListAction, Placement, Rect,
    TextField, Ui, WidgetId,
};

use crate::arrangement::grow;
use crate::convert::shortcut;
use crate::settings_theme::tokens as t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerAction {
    /// The text typed so far.
    Query(String),
    /// Enter: the highlighted match.
    Enter,
    /// Up (-1) or Down (+1) through the matches.
    Step(i32),
    /// A match clicked or double-clicked.
    Pick(usize),
    Close,
}

pub const SIZE: (f32, f32) = (400.0, 340.0);

pub struct CommandPickerView {
    pub popup: WidgetId,
    field: WidgetId,
    holder: WidgetId,
    list: Option<WidgetId>,
    hint: WidgetId,
}

/// A match as one line: its name, its category, its shortcut.
fn line(p: &CommandPicker, row: usize) -> String {
    let e = &p.entries[p.shown[row]];
    let keys = e
        .keys
        .first()
        .and_then(shortcut)
        .map(|s| format!("   {s}"))
        .unwrap_or_default();
    format!("{}   \u{2014} {}{keys}", e.name, e.category)
}

impl CommandPickerView {
    /// The picker opened under `anchor` (a widget's rectangle in its window), owned by `owner`.
    pub fn open(ui: &mut Ui, owner: WidgetId, anchor: Rect, p: &CommandPicker) -> Option<Self> {
        let popup = ui.open_popup(
            owner,
            Container::with_background(t::GROUND),
            anchor,
            Placement::Below,
        )?;
        ui.set_style(
            popup,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(8.0),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(6.0),
                },
                size: zonus_ui::taffy::Size {
                    width: length(SIZE.0),
                    height: length(SIZE.1),
                },
                ..Style::DEFAULT
            },
        );
        let field_holder = ui.add_child_styled(
            popup,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                size: zonus_ui::taffy::Size {
                    width: auto(),
                    height: length(26.0),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            },
        )?;
        let options = FieldOptions {
            navigation_keys: true,
            stay_open: true,
            ..FieldOptions::default()
        };
        let field = ui.add_child_styled(
            field_holder,
            TextField::new(p.query.as_str()).with_options(options),
            grow(),
        )?;
        ui.with_widget::<TextField, _>(field, |_, ctx| ctx.request_focus());
        let holder = ui.add_child_styled(
            popup,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                ..grow()
            },
        )?;
        let hint = ui.add_child(popup, Label::new(p.hint()).with_token(t::HINT))?;
        let mut me = Self {
            popup,
            field,
            holder,
            list: None,
            hint,
        };
        me.show(ui, p);
        Some(me)
    }

    /// The matches given to the list in place, the highlighted one chosen and in view.
    pub fn show(&mut self, ui: &mut Ui, p: &CommandPicker) {
        let lines: Vec<String> = (0..p.shown.len()).map(|r| line(p, r)).collect();
        let count = lines.len();
        let label = move |i: usize| lines.get(i).cloned().unwrap_or_default();
        let lit: Vec<usize> = p.highlighted.into_iter().collect();
        match self.list {
            Some(l) => {
                ui.with_widget::<List, _>(l, |list, ctx| {
                    list.set_labels(ctx, count, label);
                    list.set_selected(ctx, &lit);
                });
            }
            None => {
                self.list = ui.add_child_styled(self.holder, List::new(count, label), grow());
                if let Some(l) = self.list {
                    ui.with_widget::<List, _>(l, |list, ctx| list.set_selected(ctx, &lit));
                }
            }
        }
        ui.with_widget::<Label, _>(self.hint, |l, ctx| l.set_text(ctx, p.hint()));
    }

    pub fn owns(&self, action: &Action) -> bool {
        action.source == self.field
            || self.list == Some(action.source)
            || action.source == self.popup
    }

    pub fn on_action(&self, action: &Action) -> Option<PickerAction> {
        if action.source == self.field {
            return match action.get::<FieldAction>()? {
                FieldAction::Edited(text) => Some(PickerAction::Query(text.clone())),
                FieldAction::Committed { .. } => Some(PickerAction::Enter),
                FieldAction::Cancelled => Some(PickerAction::Close),
                FieldAction::Navigate(d) => Some(PickerAction::Step(*d)),
            };
        }
        if self.list == Some(action.source) {
            return match action.get::<ListAction>()? {
                ListAction::Selected(rows) => rows.first().map(|r| PickerAction::Pick(*r)),
                ListAction::Activated(r) => Some(PickerAction::Pick(*r)),
            };
        }
        None
    }
}
