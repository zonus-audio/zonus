//! The Save Chain and Save Track as Template dialog (C++ `SavePresetDialog`): a name, a line under
//! it on what saving does (the app's: whether it replaces one), the lines on what is saved (a
//! template's), the tag chips, and Save / Cancel. Return in the name saves,
//! Escape gives up, as the field's own keys do. It reports; the app writes the file and closes it.

use zonus_app_core::preset_catalog::TagGroup;
use zonus_app_core::track_template_commands::InfoTone;
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, CommitBy, Container, FieldAction, Label, TextField, Ui, WidgetId,
};

use crate::arrangement::{grow, grow_row};
use crate::fx_theme::tokens as t;
use crate::tag_chips_view::{TagChipsView, TagSelection};

/// What the person did in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SavePresetAction {
    /// The name as it is typed, for the hint under it.
    Named(String),
    Save {
        name: String,
        tags: Vec<String>,
    },
    Cancel,
}

/// The dialog's size, before the chips say how tall they are.
pub const SIZE: (f32, f32) = (380.0, 260.0);

pub struct SavePresetView {
    name: WidgetId,
    hint: WidgetId,
    chips: WidgetId,
    save: WidgetId,
    cancel: WidgetId,
    /// The name as last typed.
    typed: std::cell::RefCell<String>,
}

fn column() -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        padding: zonus_ui::taffy::Rect::length(12.0),
        gap: zonus_ui::taffy::Size {
            width: length(0.0),
            height: length(6.0),
        },
        ..Style::DEFAULT
    }
}

fn row(h: f32) -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(8.0),
            height: length(0.0),
        },
        ..grow_row(Some(h))
    }
}

fn wide(w: f32, h: f32) -> Style {
    Style {
        size: zonus_ui::taffy::Size {
            width: length(w),
            height: length(h),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

impl SavePresetView {
    /// The dialog in `parent` (a window's root), named `name` to start with, offering `vocabulary`,
    /// with `info`'s lines on what it saves.
    pub fn build(
        ui: &mut Ui,
        parent: WidgetId,
        name: &str,
        vocabulary: Vec<TagGroup>,
        info: &[(String, InfoTone)],
    ) -> Option<Self> {
        ui.set_style(parent, column());
        let name_row = ui.add_child_styled(parent, Container::new(), row(24.0))?;
        ui.add_child_styled(
            name_row,
            Label::new("Name").with_token(t::SMALL),
            wide(40.0, 24.0),
        )?;
        let field = ui.add_child_styled(
            name_row,
            TextField::new(name).with_options(zonus_ui::FieldOptions {
                stay_open: true,
                ..zonus_ui::FieldOptions::default()
            }),
            grow(),
        )?;
        let hint = ui.add_child_styled(
            parent,
            Label::new("").with_token(t::SMALL),
            Style {
                margin: zonus_ui::taffy::Rect {
                    left: length(48.0),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..Style::DEFAULT
            },
        )?;
        for (text, tone) in info {
            let label = Label::new(text.clone());
            let label = match tone {
                InfoTone::Bright => label,
                InfoTone::Warning => label.with_token(t::CAPTION_MISSING),
                InfoTone::Muted => label.with_token(t::SMALL),
            };
            ui.add_child_styled(parent, label, Style::DEFAULT)?;
        }
        let chips = ui.add_child_styled(parent, TagChipsView::new(), grow())?;
        ui.with_widget::<TagChipsView, _>(chips, |c, ctx| c.set_vocabulary(ctx, vocabulary));
        let buttons = ui.add_child_styled(
            parent,
            Container::new(),
            Style {
                justify_content: JustifyContent::FLEX_END,
                ..row(26.0)
            },
        )?;
        let save = ui.add_child_styled(buttons, Button::new("Save"), wide(80.0, 26.0))?;
        let cancel = ui.add_child_styled(buttons, Button::new("Cancel"), wide(80.0, 26.0))?;
        ui.focus(field);
        Some(Self {
            name: field,
            hint,
            chips,
            save,
            cancel,
            typed: std::cell::RefCell::new(name.to_string()),
        })
    }

    /// The line under the name.
    /// The tag groups the dialog offers.
    pub fn tag_groups(&self, ui: &mut Ui) -> Vec<TagGroup> {
        ui.with_widget::<TagChipsView, _>(self.chips, |c, _| c.vocabulary().to_vec())
            .unwrap_or_default()
    }

    pub fn set_hint(&self, ui: &mut Ui, text: &str) {
        let text = text.to_string();
        ui.with_widget::<Label, _>(self.hint, |l, ctx| l.set_text(ctx, text));
    }

    fn tags(&self, ui: &mut Ui) -> Vec<String> {
        ui.with_widget::<TagChipsView, _>(self.chips, |c, _| flatten(c.selection()))
            .unwrap_or_default()
    }

    /// An action of the dialog's, if `action` is one.
    pub fn on_action(&self, ui: &mut Ui, action: &Action) -> Option<SavePresetAction> {
        let s = action.source;
        if s == self.cancel && action.get::<ButtonAction>().is_some() {
            return Some(SavePresetAction::Cancel);
        }
        let save = |name: String, ui: &mut Ui| {
            let name = name.trim().to_string();
            (!name.is_empty()).then(|| SavePresetAction::Save {
                name,
                tags: self.tags(ui),
            })
        };
        if s == self.save && action.get::<ButtonAction>().is_some() {
            let name = self.typed.borrow().clone();
            return save(name, ui);
        }
        if s != self.name {
            return None;
        }
        match action.get::<FieldAction>()? {
            FieldAction::Edited(text) => {
                *self.typed.borrow_mut() = text.clone();
                Some(SavePresetAction::Named(text.trim().to_string()))
            }
            FieldAction::Committed {
                text,
                by: CommitBy::Enter,
            } => save(text.clone(), ui),
            FieldAction::Cancelled => Some(SavePresetAction::Cancel),
            _ => None,
        }
    }
}

/// The chosen tags, group after group.
fn flatten(selection: &TagSelection) -> Vec<String> {
    selection.values().flatten().cloned().collect()
}
