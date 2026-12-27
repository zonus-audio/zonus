//! A Settings page of choices, numbers and buttons, laid out with 16 px padding, 26 px rows
//! and a 160 px label followed by an 8 px gap. It shows `general_settings`' rows and reports
//! [`RowAction`]s; the page is made again on `show`.

use zonus_app_core::general_settings::{Row, RowValue};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Combo, ComboAction, Container, Label, NumberAction, NumberEntry,
    Ui, WidgetId,
};

use crate::arrangement::{fixed, grow_row};
use crate::settings_theme::tokens as t;

/// Row `.0` was given `.1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowAction(pub usize, pub RowValue);

const PAD: f32 = 16.0;
const ROW: f32 = 26.0;
const LABEL: f32 = 160.0;
const GAP: f32 = 8.0;
const FIELD: f32 = 240.0;

pub struct SettingsRowsView {
    page: WidgetId,
    controls: Vec<(WidgetId, usize)>,
}

impl SettingsRowsView {
    pub fn build(ui: &mut Ui, page: WidgetId, rows: &[Row]) -> Option<Self> {
        ui.set_style(
            page,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(PAD),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(10.0),
                },
                ..Style::DEFAULT
            },
        );
        let mut me = Self {
            page,
            controls: Vec::new(),
        };
        me.show(ui, rows);
        Some(me)
    }

    /// The rows made again.
    pub fn show(&mut self, ui: &mut Ui, rows: &[Row]) {
        for id in ui.children(self.page).to_vec() {
            ui.remove(id);
        }
        self.controls.clear();
        for (i, r) in rows.iter().enumerate() {
            let _ = self.add_row(ui, i, r);
        }
    }

    fn add_row(&mut self, ui: &mut Ui, i: usize, r: &Row) -> Option<()> {
        let row = ui.add_child_styled(
            self.page,
            Container::new(),
            Style {
                align_items: AlignItems::CENTER,
                gap: zonus_ui::taffy::Size {
                    width: length(GAP),
                    height: length(0.0),
                },
                ..grow_row(Some(ROW))
            },
        )?;
        if let Row::Choice { label, .. } | Row::Number { label, .. } = r {
            ui.add_child_styled(
                row,
                Label::new(label.as_str()).with_token(t::LABEL),
                fixed(length(LABEL), auto()),
            )?;
        }
        let id = match r {
            Row::Button { label } => ui.add_child_styled(
                row,
                Button::new(label.as_str()),
                Style {
                    margin: zonus_ui::taffy::Rect {
                        left: length(LABEL + GAP),
                        right: length(0.0),
                        top: length(0.0),
                        bottom: length(0.0),
                    },
                    ..fixed(length(FIELD), length(ROW))
                },
            )?,
            Row::Choice {
                label,
                items,
                selected,
            } => {
                let items: Vec<&str> = items.iter().map(String::as_str).collect();
                ui.add_child_styled(
                    row,
                    Combo::new(&items, *selected).with_label(label.as_str()),
                    fixed(length(FIELD), length(ROW)),
                )?
            }
            Row::Number {
                label,
                value,
                range,
                unit,
                note,
            } => {
                let (lo, hi, step) = *range;
                // The entry takes a plain function: one per unit there is.
                let format: fn(f64) -> String = match *unit {
                    "ms" => |v| format!("{} ms", v.round() as i64),
                    _ => |v| format!("{}", v.round() as i64),
                };
                let entry = NumberEntry::new(f64::from(*value), f64::from(lo), f64::from(hi))
                    .with_key_step(f64::from(step))
                    .with_drag_step(f64::from(step))
                    .with_format(format)
                    .with_label(label.as_str());
                let id = ui.add_child_styled(row, entry, fixed(length(110.0), length(ROW)))?;
                ui.add_child_styled(
                    self.page,
                    Label::new(note.as_str()).with_token(t::HINT),
                    Style {
                        margin: zonus_ui::taffy::Rect {
                            left: length(LABEL + GAP),
                            right: length(0.0),
                            top: length(-6.0),
                            bottom: length(0.0),
                        },
                        ..Style::DEFAULT
                    },
                )?;
                id
            }
        };
        self.controls.push((id, i));
        Some(())
    }

    pub fn owns(&self, action: &Action) -> bool {
        self.controls.iter().any(|(id, _)| *id == action.source)
    }

    pub fn on_action(&self, action: &Action) -> Option<RowAction> {
        let (_, i) = *self.controls.iter().find(|(id, _)| *id == action.source)?;
        if action.get::<ButtonAction>().is_some() {
            return Some(RowAction(i, RowValue::Pressed));
        }
        if let Some(&ComboAction::Selected(c)) = action.get::<ComboAction>() {
            return Some(RowAction(i, RowValue::Choice(c)));
        }
        match action.get::<NumberAction>()? {
            NumberAction::Committed(v) => Some(RowAction(i, RowValue::Number(v.round() as i32))),
            NumberAction::Changed(_) => None,
        }
    }
}
