//! The command-list editor every tab that lists commands shares (the C++ `CommandItemListEditor`):
//! the list, and Add Command, Separator, Spacer, Widget, Remove, Up, Down, Icon... and Reset (at the
//! right) under it as the list's options allow (Reset dead when the list has no defaults to go back
//! to). It shows `command_list`'s rows and their selection, given in place on `show` (the list
//! keeps its focus and scroll), with each row's icon in a gutter where the options show icons,
//! and reports [`CommandListAction`]s.

use zonus_app_core::command_list::{ListOptions, ListRow};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{Action, Button, ButtonAction, Container, ImageId, List, ListAction, Ui, WidgetId};

use crate::arrangement::{fixed, grow, grow_row};
use crate::icons::IconStore;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandListAction {
    /// The row chosen (None: none).
    Selected(Option<usize>),
    /// "Add Command": the picker opens under this button.
    AddCommand(WidgetId),
    AddSeparator,
    AddSpacer,
    /// "Widget": the live controls' menu opens under this button.
    AddWidget(WidgetId),
    Remove,
    Up,
    Down,
    /// "Icon...": the selected command's icon menu opens under this button.
    Icon(WidgetId),
    Reset,
}

const ROW: f32 = 24.0;

pub struct CommandListView {
    holder: WidgetId,
    list: Option<WidgetId>,
    buttons: Vec<(WidgetId, CommandListAction)>,
    /// The rows' icons, where the options show them.
    icons: Option<IconStore>,
}

/// A row as one line: its number, its text and its note.
fn line(r: &ListRow) -> String {
    let mut s = match r.number {
        Some(n) => format!("{n:>3}   {}", r.text),
        None => r.text.clone(),
    };
    if !r.note.is_empty() {
        s += &format!("   ({})", r.note);
    }
    s
}

impl CommandListView {
    /// The editor appended to the column `parent`, growing to fill it.
    pub fn build(
        ui: &mut Ui,
        parent: WidgetId,
        rows: &[ListRow],
        selected: Option<usize>,
        options: ListOptions,
        reset_live: bool,
    ) -> Option<Self> {
        let holder = ui.add_child_styled(
            parent,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                min_size: zonus_ui::taffy::Size {
                    width: auto(),
                    height: length(120.0),
                },
                ..grow()
            },
        )?;
        let bar = ui.add_child_styled(
            parent,
            Container::new(),
            Style {
                align_items: AlignItems::CENTER,
                gap: zonus_ui::taffy::Size {
                    width: length(4.0),
                    height: length(0.0),
                },
                ..grow_row(Some(ROW))
            },
        )?;
        let mut buttons = Vec::new();
        let mut add = |ui: &mut Ui, text: &str, w: f32, a: fn(WidgetId) -> CommandListAction| {
            let mut b = Button::new(text).compact();
            if a(bar) == CommandListAction::Reset && !reset_live {
                b = b.disabled();
            }
            let id = ui.add_child_styled(bar, b, fixed(length(w), length(ROW)))?;
            buttons.push((id, a(id)));
            Some(())
        };
        add(ui, "Add Command", 100.0, CommandListAction::AddCommand)?;
        if options.separators {
            add(ui, "Separator", 78.0, |_| CommandListAction::AddSeparator)?;
        }
        if options.spacers {
            add(ui, "Spacer", 66.0, |_| CommandListAction::AddSpacer)?;
        }
        if options.widgets {
            add(ui, "Widget", 66.0, CommandListAction::AddWidget)?;
        }
        add(ui, "Remove", 70.0, |_| CommandListAction::Remove)?;
        add(ui, "Up", 48.0, |_| CommandListAction::Up)?;
        add(ui, "Down", 56.0, |_| CommandListAction::Down)?;
        if options.icons {
            add(ui, "Icon...", 64.0, CommandListAction::Icon)?;
        }
        if options.reset {
            // At the right, as C++ puts it.
            ui.add_child_styled(bar, Container::new(), grow())?;
            add(ui, "Reset", 60.0, |_| CommandListAction::Reset)?;
        }
        let mut me = Self {
            holder,
            list: None,
            buttons,
            icons: options.icons.then(IconStore::default),
        };
        me.show(ui, rows, selected);
        Some(me)
    }

    /// `rows` given to the list in place, row `selected` chosen and in view (the app's choice, so
    /// no `Selected` comes back).
    pub fn show(&mut self, ui: &mut Ui, rows: &[ListRow], selected: Option<usize>) {
        let lines: Vec<String> = rows.iter().map(line).collect();
        let count = lines.len();
        let label = move |i: usize| lines.get(i).cloned().unwrap_or_default();
        let images: Option<Vec<Option<ImageId>>> = self.icons.as_mut().map(|store| {
            rows.iter()
                .map(|r| r.icon.as_deref().and_then(|k| store.image(ui, k)))
                .collect()
        });
        let icon = images.map(|images| move |i: usize| images.get(i).copied().flatten());
        match self.list {
            Some(l) => {
                ui.with_widget::<List, _>(l, |list, ctx| {
                    list.set_labels(ctx, count, label);
                    if let Some(icon) = icon {
                        list.set_icons(ctx, Some(Box::new(icon)));
                    }
                    list.set_selected(ctx, selected.as_slice());
                });
            }
            None => {
                let mut list = List::new(count, label);
                if let Some(icon) = icon {
                    list = list.with_icons(icon);
                }
                self.list = ui.add_child_styled(self.holder, list, grow());
                if let Some(l) = self.list {
                    ui.with_widget::<List, _>(l, |list, ctx| {
                        list.set_selected(ctx, selected.as_slice())
                    });
                }
            }
        }
    }

    pub fn owns(&self, action: &Action) -> bool {
        self.list == Some(action.source) || self.buttons.iter().any(|(id, _)| *id == action.source)
    }

    pub fn on_action(&self, action: &Action) -> Option<CommandListAction> {
        if let Some(ListAction::Selected(rows)) = action.get::<ListAction>()
            && self.list == Some(action.source)
        {
            return Some(CommandListAction::Selected(rows.first().copied()));
        }
        if action.get::<ButtonAction>().is_some() {
            return self
                .buttons
                .iter()
                .find(|(id, _)| *id == action.source)
                .map(|(_, a)| *a);
        }
        None
    }
}
