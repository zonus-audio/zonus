//! The Measure Latency window (the C++ `LatencyMeasureComponent`): what to patch, the output and
//! input channels, Measure and Apply offset, and the status. It shows `latency_measure`'s dialog
//! and reports [`LatencyAction`]s.

use zonus_app_core::latency_measure::LatencyMeasure;
use zonus_ui::taffy::prelude::*;
use zonus_ui::{Action, Button, ButtonAction, Combo, ComboAction, Container, Label, Ui, WidgetId};

use crate::arrangement::{fixed, grow_row};
use crate::settings_theme::tokens as t;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LatencyAction {
    Output(usize),
    Input(usize),
    Measure,
    Apply,
}

const PAD: f32 = 12.0;
const ROW: f32 = 26.0;
const GAP: f32 = 6.0;

pub struct LatencyMeasureView {
    output: WidgetId,
    input: WidgetId,
    measure: WidgetId,
    apply: WidgetId,
    status: WidgetId,
}

fn row() -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(GAP),
            height: length(0.0),
        },
        ..grow_row(Some(ROW))
    }
}

impl LatencyMeasureView {
    /// The window's content in `root`, showing `d`.
    pub fn build(ui: &mut Ui, root: WidgetId, d: &LatencyMeasure) -> Option<Self> {
        let page = ui.add_child_styled(
            root,
            Container::with_background(t::GROUND),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(PAD),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(GAP),
                },
                flex_grow: 1.0,
                ..Style::DEFAULT
            },
        )?;
        ui.add_child_styled(
            page,
            Label::new(d.instruction()).with_token(t::NAME),
            Style {
                min_size: zonus_ui::taffy::Size {
                    width: auto(),
                    height: length(54.0),
                },
                ..Style::DEFAULT
            },
        )?;
        let picker = |ui: &mut Ui, label: &str, items: &[String], chosen: usize| {
            let r = ui.add_child_styled(page, Container::new(), row())?;
            ui.add_child_styled(
                r,
                Label::new(label).with_token(t::NAME),
                fixed(length(120.0), auto()),
            )?;
            let names: Vec<&str> = items.iter().map(String::as_str).collect();
            ui.add_child_styled(
                r,
                Combo::new(&names, chosen).with_label(label),
                fixed(length(160.0), length(ROW)),
            )
        };
        let output = picker(ui, "Output channel", &d.outputs, d.out)?;
        let labels: Vec<String> = d.inputs.iter().map(|i| i.label.clone()).collect();
        let input = picker(ui, "Input channel", &labels, d.input)?;
        let r = ui.add_child_styled(page, Container::new(), row())?;
        let measure =
            ui.add_child_styled(r, Button::new("Measure"), fixed(length(110.0), length(ROW)))?;
        let apply = ui.add_child_styled(
            r,
            Button::new("Apply offset"),
            fixed(length(130.0), length(ROW)),
        )?;
        let status = ui.add_child(page, Label::new("").with_token(t::STATUS))?;
        let me = Self {
            output,
            input,
            measure,
            apply,
            status,
        };
        me.show(ui, d);
        Some(me)
    }

    pub fn show(&self, ui: &mut Ui, d: &LatencyMeasure) {
        ui.with_widget::<Button, _>(self.measure, |b, ctx| b.set_enabled(ctx, d.can_measure()));
        ui.with_widget::<Button, _>(self.apply, |b, ctx| b.set_enabled(ctx, d.can_apply()));
        ui.with_widget::<Label, _>(self.status, |l, ctx| l.set_text(ctx, d.status.clone()));
    }

    pub fn on_action(&self, action: &Action) -> Option<LatencyAction> {
        let s = action.source;
        if let Some(&ComboAction::Selected(i)) = action.get::<ComboAction>() {
            return match s {
                s if s == self.output => Some(LatencyAction::Output(i)),
                s if s == self.input => Some(LatencyAction::Input(i)),
                _ => None,
            };
        }
        if action.get::<ButtonAction>().is_some() {
            return match s {
                s if s == self.measure => Some(LatencyAction::Measure),
                s if s == self.apply => Some(LatencyAction::Apply),
                _ => None,
            };
        }
        None
    }
}
