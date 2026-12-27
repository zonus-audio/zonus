//! A plug-in's parameters as rows (shown where a plug-in has no editor of its own): its name, a slider over its range, the plug-in's text for the value.
//! The rows are `zonus_app_core::generic_params`; a drag reports its live value, the release the
//! one to keep.

use zonus_app_core::generic_params::ParamRow;
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Container, Label, ScrollView, Slider, Ui, ValueAction, ValueRange, WidgetId,
};

use crate::arrangement::{grow, grow_row};
use crate::fx_theme::tokens as t;

#[derive(Clone, Debug, PartialEq)]
pub enum GenericParamAction {
    /// While it drags: heard, not kept.
    Live { key: String, value: f64 },
    /// The release: kept, one undo step.
    Commit { key: String, value: f64 },
}

struct RowIds {
    key: String,
    slider: WidgetId,
    text: WidgetId,
}

pub struct GenericParamsView {
    content: WidgetId,
    rows: Vec<RowIds>,
}

fn fixed_w(w: f32) -> Style {
    Style {
        size: zonus_ui::taffy::Size {
            width: length(w),
            height: auto(),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

impl GenericParamsView {
    /// The view filling `parent`: a scrolling column.
    pub fn build(ui: &mut Ui, parent: WidgetId) -> Option<Self> {
        let scroll = ui.add_child_styled(
            parent,
            ScrollView::new(),
            Style {
                size: zonus_ui::taffy::Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                ..Style::DEFAULT
            },
        )?;
        let content = ui.add_child_styled(
            scroll,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(8.0),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(4.0),
                },
                size: zonus_ui::taffy::Size {
                    width: percent(1.0),
                    height: auto(),
                },
                ..Style::DEFAULT
            },
        )?;
        Some(Self {
            content,
            rows: Vec::new(),
        })
    }

    /// `rows` shown: made again when the parameters are others, their values and texts set
    /// otherwise.
    pub fn show(&mut self, ui: &mut Ui, rows: &[ParamRow]) {
        let same = self.rows.len() == rows.len()
            && self.rows.iter().zip(rows).all(|(a, b)| a.key == b.key);
        if !same {
            for id in ui.children(self.content).to_vec() {
                ui.remove(id);
            }
            self.rows = rows.iter().filter_map(|r| self.add_row(ui, r)).collect();
        }
        for (ids, r) in self.rows.iter().zip(rows) {
            let (v, text) = (r.value, r.text.clone());
            ui.with_widget::<Slider, _>(ids.slider, |s, ctx| s.set_value(ctx, v));
            ui.with_widget::<Label, _>(ids.text, |l, ctx| l.set_text(ctx, text));
        }
    }

    fn add_row(&self, ui: &mut Ui, r: &ParamRow) -> Option<RowIds> {
        let row = ui.add_child_styled(
            self.content,
            Container::new(),
            Style {
                align_items: AlignItems::CENTER,
                gap: zonus_ui::taffy::Size {
                    width: length(8.0),
                    height: length(0.0),
                },
                flex_shrink: 0.0,
                ..grow_row(Some(22.0))
            },
        )?;
        ui.add_child_styled(
            row,
            Label::new(r.name.as_str()).with_token(t::SMALL),
            fixed_w(140.0),
        )?;
        let slider = ui.add_child_styled(
            row,
            Slider::horizontal(
                r.name.as_str(),
                ValueRange::new(r.min, r.max, r.value),
                r.value,
            ),
            Style {
                min_size: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..grow()
            },
        )?;
        let text = ui.add_child_styled(
            row,
            Label::new(r.text.as_str()).with_token(t::SMALL),
            fixed_w(80.0),
        )?;
        Some(RowIds {
            key: r.key.clone(),
            slider,
            text,
        })
    }

    pub fn on_action(&self, action: &Action) -> Option<GenericParamAction> {
        let v = action.get::<ValueAction>()?;
        let row = self.rows.iter().find(|r| r.slider == action.source)?;
        let key = row.key.clone();
        match v {
            ValueAction::Changed(value) => Some(GenericParamAction::Live { key, value: *value }),
            ValueAction::Committed(value) => {
                Some(GenericParamAction::Commit { key, value: *value })
            }
            ValueAction::Touch(_) => None,
        }
    }
}
