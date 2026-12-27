//! A long job's progress window (C++ `runWithProgress`'s window): the bar, the line under it (the
//! file being written), and Cancel when the job can be cancelled. It shows `ProgressJob`; the app
//! drives the job and closes the window when it ends.

use zonus_app_core::progress::ProgressJob;
use zonus_ui::taffy::prelude::*;
use zonus_ui::{Action, Button, ButtonAction, Container, Label, Progress, Ui, WidgetId};

use crate::arrangement::grow_row;
use crate::fx_theme::tokens as t;

/// The window's size.
pub const SIZE: (f32, f32) = (360.0, 120.0);

pub struct ProgressView {
    bar: WidgetId,
    status: WidgetId,
    cancel: Option<WidgetId>,
}

impl ProgressView {
    /// The window's content in `parent` (its root), for `job`.
    pub fn build(ui: &mut Ui, parent: WidgetId, job: &ProgressJob) -> Option<Self> {
        ui.set_style(
            parent,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(16.0),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(8.0),
                },
                ..Style::DEFAULT
            },
        );
        let bar = ui.add_child_styled(
            parent,
            Progress::new(Some(job.progress())),
            Style {
                size: zonus_ui::taffy::Size {
                    width: percent(1.0),
                    height: length(8.0),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            },
        )?;
        let status = ui.add_child_styled(
            parent,
            Label::new(job.status()).with_token(t::SMALL),
            Style::DEFAULT,
        )?;
        let cancel = if job.can_cancel() {
            let row = ui.add_child_styled(
                parent,
                Container::new(),
                Style {
                    justify_content: JustifyContent::FLEX_END,
                    ..grow_row(Some(28.0))
                },
            )?;
            ui.add_child_styled(
                row,
                Button::new("Cancel"),
                Style {
                    size: zonus_ui::taffy::Size {
                        width: length(96.0),
                        height: length(28.0),
                    },
                    ..Style::DEFAULT
                },
            )
        } else {
            None
        };
        Some(Self {
            bar,
            status,
            cancel,
        })
    }

    /// The bar and the line as `job` is now.
    pub fn show(&self, ui: &mut Ui, job: &ProgressJob) {
        let (p, status) = (job.progress(), job.status().to_string());
        ui.with_widget::<Progress, _>(self.bar, |b, ctx| b.set_progress(ctx, Some(p)));
        ui.with_widget::<Label, _>(self.status, |l, ctx| l.set_text(ctx, status));
    }

    /// Whether `action` is the press of Cancel.
    pub fn cancel_pressed(&self, action: &Action) -> bool {
        Some(action.source) == self.cancel && action.get::<ButtonAction>().is_some()
    }
}
