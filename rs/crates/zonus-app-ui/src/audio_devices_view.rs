//! The Audio Settings window's Devices tab (the C++ `DevicesTableComponent`): the driver, the table
//! of audio devices and MIDI ports with their In, Out, Main, buffer and latency cells, the
//! project's sample rate and record bit depth, Export, Import and Measure latency, and the status.
//! It shows `audio_devices_page`'s rows and reports [`DevicesAction`]s; the table's rows are
//! rebuilt on each `show`, since a change can add, drop or reorder them.

use zonus_app_core::audio_device_table::RowKind;
use zonus_app_core::audio_devices_page::{Column, RowView};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, CheckAction, CheckState, Checkbox, Combo, ComboAction, Container,
    ImageId, Label, NumberAction, NumberEntry, ScrollView, Ui, WidgetId,
};

use crate::arrangement::{fixed, grow, grow_row};
use crate::asio_logo;
use crate::elided_label::ElidedLabel;
use crate::settings_theme::tokens as t;

/// What the user did on the tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DevicesAction {
    Driver(usize),
    /// A click on a row's In, Out or Main box.
    Click(usize, Column),
    /// A row's buffer size, by its index in the row's list.
    Buffer(usize, usize),
    /// A row's latency offset typed: (row, input, samples).
    Latency(usize, bool, i32),
    SampleRate(usize),
    BitDepth(usize),
    /// How many threads render the tracks, by its index in the list.
    RenderThreads(usize),
    /// How far ahead the chains are rendered, by its index in the list.
    Lookahead(usize),
    Export,
    Import,
    MeasureLatency,
}

/// What the tab shows besides the rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DevicesShown {
    pub drivers: (Vec<String>, usize),
    pub rows: Vec<RowView>,
    pub sample_rates: (Vec<String>, usize),
    pub bit_depths: (Vec<String>, usize),
    pub render_threads: (Vec<String>, usize),
    pub lookahead: (Vec<String>, usize),
    pub status: String,
    pub can_measure: bool,
}

const PAD: f32 = 12.0;
const ROW: f32 = 26.0;
const GAP: f32 = 6.0;
const LABEL: f32 = 180.0;

/// A cell's widget and what it stands for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cell {
    Box(usize, Column),
    Buffer(usize),
    Latency(usize, bool),
}

pub struct DevicesView {
    driver: WidgetId,
    rows: WidgetId,
    sample_rate: WidgetId,
    bit_depth: WidgetId,
    render_threads: WidgetId,
    lookahead: WidgetId,
    export: WidgetId,
    import: WidgetId,
    measure: WidgetId,
    status: WidgetId,
    /// Where the ASIO logo and notice stand while ASIO is the driver, what is there now, and the
    /// logo's image, to be taken from the toolkit when the window closes.
    asio_place: WidgetId,
    asio: Vec<WidgetId>,
    pub logo: Option<ImageId>,
    cells: Vec<(WidgetId, Cell)>,
    row_ids: Vec<WidgetId>,
}

fn row(height: f32) -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(GAP),
            height: length(0.0),
        },
        ..grow_row(Some(height))
    }
}

/// Columns side by side, as high as the highest.
fn row_of_columns() -> Style {
    Style {
        display: Display::Flex,
        flex_shrink: 0.0,
        gap: zonus_ui::taffy::Size {
            width: length(PAD),
            height: length(0.0),
        },
        ..Style::DEFAULT
    }
}

/// One of them: its rows under each other, an equal share of the width.
fn column() -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        flex_basis: length(0.0),
        gap: zonus_ui::taffy::Size {
            width: length(0.0),
            height: length(GAP),
        },
        ..Style::DEFAULT
    }
}

fn cell(w: f32) -> Style {
    Style {
        justify_content: JustifyContent::CENTER,
        align_items: AlignItems::CENTER,
        ..fixed(length(w), length(ROW))
    }
}

fn labelled(ui: &mut Ui, parent: WidgetId, label: &str) -> Option<WidgetId> {
    let r = ui.add_child_styled(parent, Container::new(), row(ROW))?;
    ui.add_child_styled(
        r,
        Label::new(label).with_token(t::NAME),
        fixed(length(LABEL), auto()),
    )?;
    Some(r)
}

fn whole(v: f64) -> String {
    format!("{}", v.round() as i64)
}

fn whole_parse(text: &str) -> Option<f64> {
    text.trim().parse::<i64>().ok().map(|v| v as f64)
}

fn items(list: &(Vec<String>, usize)) -> Vec<&str> {
    list.0.iter().map(String::as_str).collect()
}

impl DevicesView {
    /// The tab inside `parent`, which becomes a column.
    pub fn build(ui: &mut Ui, parent: WidgetId, shown: &DevicesShown) -> Option<Self> {
        ui.set_style(
            parent,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(PAD),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(GAP),
                },
                ..Style::DEFAULT
            },
        );
        let r = labelled(ui, parent, "Driver")?;
        let driver = ui.add_child_styled(
            r,
            Combo::new(&items(&shown.drivers), shown.drivers.1).with_label("Driver"),
            fixed(length(220.0), length(ROW)),
        )?;

        // The table: its header, then its rows in a scroll view.
        let header =
            ui.add_child_styled(parent, Container::with_background(t::SECTION), row(24.0))?;
        for c in Column::ALL {
            let place = ui.add_child_styled(header, Container::new(), cell_or_left(c))?;
            ui.add_child(place, Label::new(c.title()).with_token(t::SECTION_TEXT))?;
        }
        let scroll = ui.add_child_styled(
            parent,
            ScrollView::new(),
            Style {
                min_size: zonus_ui::taffy::Size {
                    width: auto(),
                    height: length(0.0),
                },
                ..grow()
            },
        )?;
        let rows = ui.add_child_styled(
            scroll,
            Container::with_background(t::ROW),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                ..Style::DEFAULT
            },
        )?;

        // The options on the left; on the right, while ASIO is the driver, its logo.
        let options = ui.add_child_styled(parent, Container::new(), row_of_columns())?;
        let left = ui.add_child_styled(options, Container::new(), column())?;
        let asio_place = ui.add_child_styled(options, Container::new(), column())?;
        let r = labelled(ui, left, "Sample rate (project)")?;
        let sample_rate = ui.add_child_styled(
            r,
            Combo::new(&items(&shown.sample_rates), shown.sample_rates.1)
                .with_label("Sample rate (project)"),
            fixed(length(140.0), length(ROW)),
        )?;
        let r = labelled(ui, left, "Record bit depth (project)")?;
        let bit_depth = ui.add_child_styled(
            r,
            Combo::new(&items(&shown.bit_depths), shown.bit_depths.1)
                .with_label("Record bit depth (project)"),
            fixed(length(140.0), length(ROW)),
        )?;
        let r = labelled(ui, left, "Audio threads")?;
        let render_threads = ui.add_child_styled(
            r,
            Combo::new(&items(&shown.render_threads), shown.render_threads.1)
                .with_label("Audio threads")
                .with_tooltip(
                    "How many processor cores render the tracks at once. Auto uses the \
                     performance cores less one; 1 renders every track on the audio thread alone",
                ),
            fixed(length(140.0), length(ROW)),
        )?;
        let r = labelled(ui, left, "Render ahead")?;
        let lookahead = ui.add_child_styled(
            r,
            Combo::new(&items(&shown.lookahead), shown.lookahead.1)
                .with_label("Render ahead")
                .with_tooltip(
                    "How far ahead the FX of tracks that play from the timeline are rendered, so                      a heavy chain does not have to fit in one buffer. A plug-in's knob is heard                      that much later on such a track; faders, mute, solo and sends act at once.                      Off renders every track on the audio thread",
                ),
            fixed(length(140.0), length(ROW)),
        )?;
        let r = ui.add_child_styled(parent, Container::new(), row(ROW))?;
        let button = || fixed(length(150.0), length(ROW));
        let export = ui.add_child_styled(r, Button::new("Export settings..."), button())?;
        let import = ui.add_child_styled(r, Button::new("Import settings..."), button())?;
        let measure = ui.add_child_styled(
            r,
            Button::new("Measure latency...").with_tooltip(
                "Play a chirp and capture it back through a cable loopback to measure the main \
                 device's round-trip latency",
            ),
            button(),
        )?;
        let status = ui.add_child_styled(
            parent,
            Label::new("").with_token(t::STATUS),
            Style {
                min_size: zonus_ui::taffy::Size {
                    width: auto(),
                    height: length(44.0),
                },
                ..Style::DEFAULT
            },
        )?;
        let mut me = Self {
            driver,
            rows,
            sample_rate,
            bit_depth,
            render_threads,
            lookahead,
            export,
            import,
            measure,
            status,
            asio_place,
            asio: Vec::new(),
            logo: None,
            cells: Vec::new(),
            row_ids: Vec::new(),
        };
        me.show(ui, shown);
        Some(me)
    }

    /// The tab as `shown` says.
    pub fn show(&mut self, ui: &mut Ui, shown: &DevicesShown) {
        for (id, list) in [
            (self.driver, &shown.drivers),
            (self.sample_rate, &shown.sample_rates),
            (self.bit_depth, &shown.bit_depths),
            (self.render_threads, &shown.render_threads),
            (self.lookahead, &shown.lookahead),
        ] {
            let names = items(list);
            ui.with_widget::<Combo, _>(id, |c, ctx| c.set_items(ctx, &names, list.1));
        }
        ui.with_widget::<Label, _>(self.status, |l, ctx| l.set_text(ctx, shown.status.clone()));
        ui.with_widget::<Button, _>(self.measure, |b, ctx| b.set_enabled(ctx, shown.can_measure));
        let driver = shown.drivers.0.get(shown.drivers.1);
        self.show_asio(ui, driver.is_some_and(|d| d == asio_logo::DRIVER));
        for id in self.row_ids.drain(..) {
            ui.remove(id);
        }
        self.cells.clear();
        for (i, r) in shown.rows.iter().enumerate() {
            self.add_row(ui, i, r);
        }
    }

    /// The ASIO logo and Steinberg's notice, while ASIO is the driver.
    fn show_asio(&mut self, ui: &mut Ui, on: bool) {
        if on != self.asio.is_empty() {
            return;
        }
        for id in self.asio.drain(..) {
            ui.remove(id);
        }
        if let Some(image) = self.logo.take() {
            ui.remove_image(image);
        }
        if on && let Some(logo) = asio_logo::picture(ui) {
            self.logo = Some(logo.image());
            let notice = Label::new(asio_logo::NOTICE).with_token(t::HINT);
            self.asio.extend(ui.add_child(self.asio_place, logo));
            self.asio.extend(ui.add_child(self.asio_place, notice));
        }
    }

    fn add_row(&mut self, ui: &mut Ui, i: usize, r: &RowView) -> Option<()> {
        let ground = match r.kind {
            RowKind::Section => t::SECTION,
            _ if i % 2 == 1 => t::ROW_ALT,
            _ => t::ROW,
        };
        let line = ui.add_child_styled(self.rows, Container::with_background(ground), row(ROW))?;
        self.row_ids.push(line);
        let (name, token) = match r.kind {
            RowKind::Section => (r.name.to_uppercase(), t::SECTION_TEXT),
            _ if r.main => (r.name.clone(), t::NAME_MAIN),
            _ => (r.name.clone(), t::NAME),
        };
        let place = ui.add_child_styled(line, Container::new(), cell_or_left(Column::Device))?;
        ui.add_child(place, ElidedLabel::new(name, token))?;
        if r.kind == RowKind::Section {
            return Some(());
        }
        let checkbox = |on: bool, label: String| {
            let state = if on { CheckState::On } else { CheckState::Off };
            Checkbox::new(label, state)
        };
        for (column, value) in [
            (Column::In, r.input),
            (Column::Out, r.output),
            (Column::Main, r.main_mark.map(|(on, _)| on)),
        ] {
            let place = ui.add_child_styled(line, Container::new(), cell(column.width()))?;
            if let Some(on) = value {
                let id = ui.add_child(place, checkbox(on, String::new()))?;
                self.cells.push((id, Cell::Box(i, column)));
            }
        }
        let place = ui.add_child_styled(line, Container::new(), cell(Column::Buffer.width()))?;
        if let Some((sizes, chosen)) = &r.buffer {
            let names: Vec<&str> = sizes.iter().map(String::as_str).collect();
            let id = ui.add_child_styled(
                place,
                Combo::new(&names, *chosen).with_label(format!("Buffer of {}", r.name)),
                fixed(length(Column::Buffer.width() - 4.0), length(ROW - 4.0)),
            )?;
            self.cells.push((id, Cell::Buffer(i)));
        }
        for (column, value, input) in [
            (Column::InLat, r.input_latency, true),
            (Column::OutLat, r.output_latency, false),
        ] {
            let place = ui.add_child_styled(line, Container::new(), cell(column.width()))?;
            if let Some(v) = value {
                let label = format!(
                    "{} latency offset of {}",
                    if input { "Input" } else { "Output" },
                    r.name
                );
                let id = ui.add_child_styled(
                    place,
                    NumberEntry::new(v as f64, -100_000.0, 100_000.0)
                        .with_format(whole)
                        .with_parse(whole_parse)
                        .with_drag_step(1.0)
                        .with_label(label),
                    fixed(length(column.width() - 8.0), length(ROW - 4.0)),
                )?;
                self.cells.push((id, Cell::Latency(i, input)));
            }
        }
        Some(())
    }

    /// The tab's own actions, as what the user did.
    pub fn on_action(&self, action: &Action) -> Option<DevicesAction> {
        let s = action.source;
        let cell = self.cells.iter().find(|(id, _)| *id == s).map(|(_, c)| *c);
        if let Some(&ComboAction::Selected(i)) = action.get::<ComboAction>() {
            return match (s, cell) {
                (s, _) if s == self.driver => Some(DevicesAction::Driver(i)),
                (s, _) if s == self.sample_rate => Some(DevicesAction::SampleRate(i)),
                (s, _) if s == self.bit_depth => Some(DevicesAction::BitDepth(i)),
                (s, _) if s == self.render_threads => Some(DevicesAction::RenderThreads(i)),
                (s, _) if s == self.lookahead => Some(DevicesAction::Lookahead(i)),
                (_, Some(Cell::Buffer(row))) => Some(DevicesAction::Buffer(row, i)),
                _ => None,
            };
        }
        if action.get::<CheckAction>().is_some()
            && let Some(Cell::Box(row, column)) = cell
        {
            return Some(DevicesAction::Click(row, column));
        }
        if let Some(&NumberAction::Committed(v)) = action.get::<NumberAction>()
            && let Some(Cell::Latency(row, input)) = cell
        {
            return Some(DevicesAction::Latency(row, input, v.round() as i32));
        }
        if action.get::<ButtonAction>().is_some() {
            return match s {
                s if s == self.export => Some(DevicesAction::Export),
                s if s == self.import => Some(DevicesAction::Import),
                s if s == self.measure => Some(DevicesAction::MeasureLatency),
                _ => None,
            };
        }
        None
    }
}

/// The Device column is left-aligned and padded; the others centred.
fn cell_or_left(c: Column) -> Style {
    match c {
        Column::Device => Style {
            align_items: AlignItems::CENTER,
            padding: zonus_ui::taffy::Rect {
                left: length(8.0),
                right: length(4.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            ..fixed(length(c.width()), length(ROW))
        },
        _ => cell(c.width()),
    }
}
