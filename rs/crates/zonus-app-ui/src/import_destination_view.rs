//! The Import Audio dialog (C++ `ImportDestinationDialog`): a heading, three destinations each with
//! a hint under it, and Import / Cancel. Return imports and Escape cancels, as C++'s button
//! shortcuts did. It reports the choice; the app places the files and closes the window.

use zonus_app_core::import_questions::{DESTINATION_SIZE, DestinationScene};
use zonus_app_core::keymap::KeyMap;
use zonus_app_core::keymap_defaults::{DIALOG, DIALOG_CANCEL, DIALOG_CONFIRM};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Container, EventCtx, KeyEvent, Label, Phase, RadioAction,
    RadioGroup, Ui, Widget, WidgetId,
};

use crate::arrangement::{grow, grow_row};
use crate::convert::key_press;
use crate::fx_theme::tokens as t;

/// The dialog's size (C++ `preferredWidth`, `preferredHeight`).
pub const SIZE: (f32, f32) = DESTINATION_SIZE;

/// What the person did in the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DestinationAction {
    /// Import, with the index of the option chosen.
    Import(usize),
    Cancel,
}

/// A column that hears Return and Escape from whatever inside it has the focus.
struct DialogKeys(KeyMap);

/// The keys `DialogKeys` heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DialogKey {
    Confirm,
    Cancel,
}

impl Widget for DialogKeys {
    fn layout_with_taffy(&self) -> bool {
        true
    }

    fn on_key(&mut self, ctx: &mut EventCtx, e: &KeyEvent) {
        if ctx.phase() == Phase::Capture || !e.is_press() {
            return;
        }
        let action = match key_press(e).and_then(|key| self.0.action_for(DIALOG, &key)) {
            Some(DIALOG_CONFIRM) => DialogKey::Confirm,
            Some(DIALOG_CANCEL) => DialogKey::Cancel,
            _ => return,
        };
        ctx.set_handled();
        ctx.submit(action);
    }

    fn accessibility_role(&self) -> zonus_ui::accesskit::Role {
        zonus_ui::accesskit::Role::Group
    }
}

pub struct ImportDestinationView {
    keys: WidgetId,
    options: WidgetId,
    import: WidgetId,
    cancel: WidgetId,
    selected: std::cell::Cell<usize>,
}

fn column() -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        size: zonus_ui::taffy::Size {
            width: percent(1.0),
            height: percent(1.0),
        },
        padding: zonus_ui::taffy::Rect {
            left: length(20.0),
            right: length(20.0),
            top: length(16.0),
            bottom: length(16.0),
        },
        gap: zonus_ui::taffy::Size {
            width: length(0.0),
            height: length(8.0),
        },
        ..Style::DEFAULT
    }
}

fn fixed(w: f32, h: f32) -> Style {
    Style {
        size: zonus_ui::taffy::Size {
            width: length(w),
            height: length(h),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

impl ImportDestinationView {
    /// The dialog in `parent` (a window's root).
    pub fn build(
        ui: &mut Ui,
        parent: WidgetId,
        scene: &DestinationScene,
        keymap: &KeyMap,
    ) -> Option<Self> {
        let keys = ui.add_child_styled(parent, DialogKeys(keymap.clone()), column())?;
        ui.add_child_styled(
            keys,
            Label::new(&scene.heading).with_token(t::HEADING),
            fixed(DESTINATION_SIZE.0 - 40.0, 26.0),
        )?;
        let labels: Vec<&str> = scene.options.iter().map(|(l, _)| l.as_str()).collect();
        let hints: Vec<&str> = scene.options.iter().map(|(_, h)| h.as_str()).collect();
        let options = ui.add_child_styled(
            keys,
            RadioGroup::new(&labels, scene.selected).with_details(&hints),
            Style::DEFAULT,
        )?;
        ui.add_child_styled(keys, Container::new(), grow())?;
        let buttons = ui.add_child_styled(
            keys,
            Container::new(),
            Style {
                justify_content: JustifyContent::FLEX_END,
                align_items: AlignItems::CENTER,
                gap: zonus_ui::taffy::Size {
                    width: length(10.0),
                    height: length(0.0),
                },
                ..grow_row(Some(28.0))
            },
        )?;
        let cancel = ui.add_child_styled(buttons, Button::new("Cancel"), fixed(96.0, 28.0))?;
        let import = ui.add_child_styled(buttons, Button::new("Import"), fixed(96.0, 28.0))?;
        ui.focus(options);
        Some(Self {
            keys,
            options,
            import,
            cancel,
            selected: std::cell::Cell::new(scene.selected),
        })
    }

    /// The option chosen now.
    pub fn selected(&self) -> usize {
        self.selected.get()
    }

    /// An action of the dialog's: Import or Cancel (Return, Escape or the buttons), or None for a
    /// change of the choice in place or any other widget's.
    pub fn on_action(&self, action: &Action) -> Option<DestinationAction> {
        let s = action.source;
        if s == self.keys {
            return match action.get::<DialogKey>()? {
                DialogKey::Confirm => Some(DestinationAction::Import(self.selected.get())),
                DialogKey::Cancel => Some(DestinationAction::Cancel),
            };
        }
        if s == self.options
            && let Some(RadioAction::Selected(i)) = action.get::<RadioAction>()
        {
            self.selected.set(*i);
        } else if s == self.import && action.get::<ButtonAction>().is_some() {
            return Some(DestinationAction::Import(self.selected.get()));
        } else if s == self.cancel && action.get::<ButtonAction>().is_some() {
            return Some(DestinationAction::Cancel);
        }
        None
    }
}
