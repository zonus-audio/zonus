//! The Export Audio dialog: the range and render targets, the tail rendered past the end
//! (0 to 30 s, a slider and a typed
//! read-out), with why it is there; the bit depth; Export... and Cancel. It reports the choice; the
//! app asks where to write it and renders it.

use std::cell::Cell;

use zonus_app_core::export_audio::{
    BIT_DEPTHS, ExportChoice, ExportOutput, ExportRange, ExportScene, MAX_TAIL_SECONDS,
};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Combo, ComboAction, Container, Label, NumberAction, NumberEntry,
    RadioAction, RadioGroup, Slider, Ui, ValueAction, ValueRange, WidgetId,
};

use crate::arrangement::{grow, grow_row};
use crate::fx_theme::tokens as t;

/// The dialog's size (C++ `preferredWidth`, `preferredHeight`).
pub const SIZE: (f32, f32) = (460.0, 420.0);

const DEPTHS: [&str; 3] = ["16-bit", "24-bit", "32-bit float"];
const LABEL_W: f32 = 70.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExportDialogAction {
    Export(ExportChoice, ExportOutput),
    Cancel,
}

pub struct ExportAudioView {
    range: WidgetId,
    region: Option<WidgetId>,
    output: WidgetId,
    tail: WidgetId,
    tail_entry: WidgetId,
    depth: WidgetId,
    export: WidgetId,
    cancel: WidgetId,
    loop_available: bool,
    selection: Option<ExportRange>,
    regions: Vec<ExportRange>,
    outputs: Vec<ExportOutput>,
    selected_region: Cell<usize>,
    selected_output: Cell<ExportOutput>,
    choice: Cell<ExportChoice>,
}

fn column() -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        padding: zonus_ui::taffy::Rect {
            left: length(20.0),
            right: length(20.0),
            top: length(16.0),
            bottom: length(16.0),
        },
        gap: zonus_ui::taffy::Size {
            width: length(0.0),
            height: length(4.0),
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

fn indented(left: f32) -> Style {
    Style {
        margin: zonus_ui::taffy::Rect {
            left: length(left),
            right: length(0.0),
            top: length(0.0),
            bottom: length(0.0),
        },
        ..Style::DEFAULT
    }
}

fn seconds(v: f64) -> String {
    format!("{v:.1} s")
}

fn parse_seconds(s: &str) -> Option<f64> {
    s.trim()
        .trim_end_matches('s')
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|seconds| seconds.is_finite())
}

impl ExportAudioView {
    /// The dialog in `parent` (a window's root).
    pub fn build(ui: &mut Ui, parent: WidgetId, scene: &ExportScene) -> Option<Self> {
        ui.set_style(parent, column());
        let c = scene.choice;
        let range = ui.add_child_styled(
            parent,
            RadioGroup::new(
                &["Whole project", "Loop region", "Selection", "Region"],
                match c.range {
                    ExportRange::Loop => 1,
                    ExportRange::Selection(..) => 2,
                    ExportRange::Region(..) => 3,
                    _ => 0,
                },
            )
            .with_details(&[
                &scene.whole_hint,
                &scene.loop_hint,
                scene
                    .selection
                    .as_ref()
                    .map_or("Select clips or comps in the arrangement", |s| {
                        s.label.as_str()
                    }),
                if scene.regions.is_empty() {
                    "No regions in this project"
                } else {
                    ""
                },
            ]),
            Style::DEFAULT,
        )?;
        // No loop region: its option is greyed and cannot be chosen.
        let available = scene.loop_available;
        ui.with_widget::<RadioGroup, _>(range, |r, ctx| {
            r.set_option_enabled(ctx, 0, scene.whole_available);
            r.set_option_enabled(ctx, 1, available);
            r.set_option_enabled(ctx, 2, scene.selection.is_some());
            r.set_option_enabled(ctx, 3, !scene.regions.is_empty());
        });
        let region = if scene.regions.is_empty() {
            None
        } else {
            let names: Vec<_> = scene.regions.iter().map(|r| r.label.as_str()).collect();
            Some(ui.add_child_styled(
                parent,
                Combo::new(&names, 0).with_label("Region"),
                fixed(320.0, 24.0),
            )?)
        };

        let output_row = ui.add_child_styled(parent, Container::new(), row(24.0))?;
        ui.add_child_styled(output_row, Label::new("Output"), fixed(LABEL_W, 24.0))?;
        let mut output_options = vec![("Master mix", ExportOutput::Master)];
        if scene.has_stems {
            output_options.push(("Stems", ExportOutput::Stems));
        }
        if scene.has_selected_tracks {
            output_options.push(("Selected tracks", ExportOutput::SelectedTracks));
        }
        let output_labels: Vec<_> = output_options.iter().map(|(label, _)| *label).collect();
        let output = ui.add_child_styled(
            output_row,
            Combo::new(&output_labels, 0).with_label("Output"),
            fixed(180.0, 24.0),
        )?;

        let tail_row = ui.add_child_styled(parent, Container::new(), row(24.0))?;
        ui.add_child_styled(tail_row, Label::new("Tail"), fixed(LABEL_W, 24.0))?;
        let tail = ui.add_child_styled(
            tail_row,
            Slider::horizontal(
                "Tail",
                ValueRange::new(0.0, MAX_TAIL_SECONDS, 2.0),
                c.tail_seconds,
            ),
            grow(),
        )?;
        let tail_entry = ui.add_child_styled(
            tail_row,
            NumberEntry::new(c.tail_seconds, 0.0, MAX_TAIL_SECONDS)
                .with_label("Tail")
                .with_key_step(0.1)
                .with_format(seconds)
                .with_parse(parse_seconds),
            fixed(64.0, 20.0),
        )?;
        ui.add_child_styled(
            parent,
            Label::new("Rendered past the end, so a reverb or a delay is not cut off mid-air")
                .with_token(t::SMALL),
            indented(LABEL_W + 8.0),
        )?;

        let depth_row = ui.add_child_styled(parent, Container::new(), row(24.0))?;
        ui.add_child_styled(depth_row, Label::new("Bit depth"), fixed(LABEL_W, 24.0))?;
        let selected = BIT_DEPTHS
            .iter()
            .position(|d| *d == c.bit_depth)
            .unwrap_or(1);
        let depth = ui.add_child_styled(
            depth_row,
            Combo::new(&DEPTHS, selected).with_label("Bit depth"),
            fixed(140.0, 24.0),
        )?;

        ui.add_child_styled(parent, Container::new(), grow())?;
        let buttons = ui.add_child_styled(
            parent,
            Container::new(),
            Style {
                justify_content: JustifyContent::FLEX_END,
                ..row(28.0)
            },
        )?;
        let cancel = ui.add_child_styled(buttons, Button::new("Cancel"), fixed(96.0, 28.0))?;
        let export = ui.add_child_styled(buttons, Button::new("Export..."), fixed(96.0, 28.0))?;
        Some(Self {
            range,
            region,
            output,
            tail,
            tail_entry,
            depth,
            export,
            cancel,
            loop_available: scene.loop_available,
            selection: scene.selection.as_ref().map(|s| s.range),
            regions: scene.regions.iter().map(|s| s.range).collect(),
            outputs: output_options
                .into_iter()
                .map(|(_, output)| output)
                .collect(),
            selected_region: Cell::new(0),
            selected_output: Cell::new(ExportOutput::Master),
            choice: Cell::new(c),
        })
    }

    /// The choice as the dialog shows it now.
    pub fn choice(&self) -> ExportChoice {
        self.choice.get()
    }

    fn set_tail(&self, ui: &mut Ui, v: f64, from_slider: bool) {
        let v = v.clamp(0.0, MAX_TAIL_SECONDS);
        let mut c = self.choice.get();
        c.tail_seconds = v;
        self.choice.set(c);
        if from_slider {
            ui.with_widget::<NumberEntry, _>(self.tail_entry, |n, ctx| n.set_value(ctx, v));
        } else {
            ui.with_widget::<Slider, _>(self.tail, |s, ctx| s.set_value(ctx, v));
        }
    }

    /// An action of the dialog's: a choice changed in place (None), or Export / Cancel.
    pub fn on_action(&self, ui: &mut Ui, action: &Action) -> Option<ExportDialogAction> {
        let s = action.source;
        if s == self.cancel && action.get::<ButtonAction>().is_some() {
            return Some(ExportDialogAction::Cancel);
        }
        if s == self.export && action.get::<ButtonAction>().is_some() {
            return Some(ExportDialogAction::Export(
                self.choice.get(),
                self.selected_output.get(),
            ));
        }
        if s == self.range
            && let Some(RadioAction::Selected(i)) = action.get::<RadioAction>()
        {
            let mut c = self.choice.get();
            c.range = match *i {
                1 if self.loop_available => ExportRange::Loop,
                2 => self.selection.unwrap_or(ExportRange::Whole),
                3 => self
                    .regions
                    .get(self.selected_region.get())
                    .copied()
                    .unwrap_or(ExportRange::Whole),
                _ => ExportRange::Whole,
            };
            self.choice.set(c);
        } else if Some(s) == self.region
            && let Some(ComboAction::Selected(i)) = action.get::<ComboAction>()
            && let Some(&range) = self.regions.get(*i)
        {
            self.selected_region.set(*i);
            let mut c = self.choice.get();
            if matches!(c.range, ExportRange::Region(..)) {
                c.range = range;
                self.choice.set(c);
            }
        } else if s == self.output
            && let Some(ComboAction::Selected(i)) = action.get::<ComboAction>()
            && let Some(&output) = self.outputs.get(*i)
        {
            self.selected_output.set(output);
        } else if s == self.tail {
            if let Some(ValueAction::Changed(v) | ValueAction::Committed(v)) =
                action.get::<ValueAction>()
            {
                self.set_tail(ui, *v, true);
            }
        } else if s == self.tail_entry {
            if let Some(NumberAction::Changed(v) | NumberAction::Committed(v)) =
                action.get::<NumberAction>()
            {
                self.set_tail(ui, *v, false);
            }
        } else if s == self.depth
            && let Some(ComboAction::Selected(i)) = action.get::<ComboAction>()
        {
            let mut c = self.choice.get();
            c.bit_depth = BIT_DEPTHS.get(*i).copied().unwrap_or(24);
            self.choice.set(c);
        }
        None
    }
}
