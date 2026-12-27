//! The Audio Settings window's Channels & Busses tab (the C++ `ChannelBusComponent`): for input,
//! then output, the channel names of the devices open now with the driver's own name beside each,
//! the busses with a channel picker per channel (wrapping), their width and a remove button, the
//! buttons that add busses, and the master's and the click's output bus. It shows
//! `channel_busses_page`'s rows and reports [`BussesAction`]s; its content is rebuilt on each
//! `show`, inside a scroll view.

use zonus_app_core::channel_busses_page::{BusRow, ChannelRow, MAX_BUS_WIDTH};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Combo, ComboAction, Container, FieldAction, FieldOptions, Label,
    NumberAction, NumberEntry, ScrollView, TextField, Ui, WidgetId,
};

use crate::arrangement::{fixed, grow, grow_row};
use crate::settings_theme::tokens as t;

/// What the user did on the tab; `output` says which side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BussesAction {
    RenameChannel {
        output: bool,
        channel: usize,
        name: String,
    },
    RenameBus {
        output: bool,
        bus: usize,
        name: String,
    },
    /// Bus `bus`'s `k`th picker chose item `item` (None: nothing chosen).
    Pick {
        output: bool,
        bus: usize,
        k: usize,
        item: Option<usize>,
    },
    /// The width typed or dragged on its "N ch" field.
    Width {
        output: bool,
        bus: usize,
        width: i32,
    },
    Remove {
        output: bool,
        bus: usize,
    },
    AddMono(bool),
    AddStereo(bool),
    AddMultichannel(bool),
    Master(usize),
    Metronome(usize),
}

/// One side of the tab as it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SideShown {
    pub channels: Vec<ChannelRow>,
    pub busses: Vec<BusRow>,
    /// What each bus picker lists.
    pub pickers: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BussesShown {
    pub input: SideShown,
    pub output: SideShown,
    pub master: (Vec<String>, usize),
    pub metronome: (Vec<String>, usize),
}

const PAD: f32 = 10.0;
const ROW: f32 = 26.0;
const GAP: f32 = 6.0;
const PICKER: f32 = 110.0;
/// Pickers on a line before a bus's channels wrap (C++ lays out as many as fit; the window is
/// 640 wide, which fits four).
const PICKERS_PER_LINE: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    ChannelName(bool, usize),
    BusName(bool, usize),
    Pick(bool, usize, usize),
    Width(bool, usize),
    Remove(bool, usize),
    AddMono(bool),
    AddStereo(bool),
    AddMulti(bool),
    Master,
    Metronome,
}

pub struct BussesView {
    content: WidgetId,
    parts: Vec<(WidgetId, Part)>,
}

fn channels_text(v: f64) -> String {
    format!("{} ch", v.round() as i64)
}

/// "8", "8 ch": the leading whole number.
fn channels_parse(text: &str) -> Option<f64> {
    let digits: String = text
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse::<i64>().ok().map(|v| v as f64)
}

fn column(gap: f32) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        gap: zonus_ui::taffy::Size {
            width: length(0.0),
            height: length(gap),
        },
        ..Style::DEFAULT
    }
}

fn line(height: f32) -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(4.0),
            height: length(0.0),
        },
        ..grow_row(Some(height))
    }
}

/// A name field, in `token`'s style when given (an unbound bus's warning).
fn field(text: &str, token: Option<&'static str>) -> TextField {
    let mut options = FieldOptions::default();
    if let Some(token) = token {
        options.text_token = token;
    }
    TextField::new(text).with_options(options)
}

impl BussesView {
    /// The tab inside `parent`: a scroll view over its content.
    pub fn build(ui: &mut Ui, parent: WidgetId, shown: &BussesShown) -> Option<Self> {
        ui.set_style(parent, column(0.0));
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
        let content = ui.add_child_styled(
            scroll,
            Container::new(),
            Style {
                padding: zonus_ui::taffy::Rect::length(PAD),
                size: zonus_ui::taffy::Size {
                    width: length(620.0),
                    height: auto(),
                },
                ..column(2.0)
            },
        )?;
        let mut me = Self {
            content,
            parts: Vec::new(),
        };
        me.show(ui, shown);
        Some(me)
    }

    /// The tab as `shown` says: its content made again.
    pub fn show(&mut self, ui: &mut Ui, shown: &BussesShown) {
        for id in ui.children(self.content).to_vec() {
            ui.remove(id);
        }
        self.parts.clear();
        let _ = self.side(ui, false, &shown.input);
        let _ = self.side(ui, true, &shown.output);
        let _ = self.bus_choice(ui, "Master output bus", &shown.master, Part::Master);
        let _ = self.bus_choice(
            ui,
            "Metronome output bus",
            &shown.metronome,
            Part::Metronome,
        );
    }

    fn heading(&mut self, ui: &mut Ui, text: &str) -> Option<()> {
        ui.add_child_styled(
            self.content,
            Label::new(text).with_token(t::HEADING),
            fixed(auto(), length(ROW)),
        )?;
        Some(())
    }

    fn side(&mut self, ui: &mut Ui, output: bool, s: &SideShown) -> Option<()> {
        let (names, busses) = if output {
            ("Output channel names", "Output busses")
        } else {
            ("Input channel names", "Input busses")
        };
        self.heading(ui, names)?;
        for (i, c) in s.channels.iter().enumerate() {
            let l = ui.add_child_styled(self.content, Container::new(), line(ROW))?;
            ui.add_child_styled(
                l,
                Label::new(c.caption.as_str()).with_token(t::HINT),
                fixed(length(48.0), auto()),
            )?;
            let id =
                ui.add_child_styled(l, field(&c.name, None), fixed(length(300.0), length(ROW)))?;
            self.parts.push((id, Part::ChannelName(output, i)));
            // The driver's own name, and the device when it is a satellite's (C++ showed the
            // device as a tooltip; the toolkit's field has none).
            let reference = match (&c.driver, &c.device) {
                (Some(d), _) => Some(d.clone()),
                (None, Some(dev)) => Some(format!("({dev})")),
                _ => None,
            };
            if let Some(r) = reference {
                ui.add_child(l, Label::new(r).with_token(t::HINT))?;
            }
        }
        ui.add_child_styled(self.content, Container::new(), fixed(auto(), length(GAP)))?;
        self.heading(ui, busses)?;
        let items: Vec<&str> = s.pickers.iter().map(String::as_str).collect();
        for (b, bus) in s.busses.iter().enumerate() {
            let block = ui.add_child_styled(
                self.content,
                Container::new(),
                Style {
                    align_items: AlignItems::FLEX_START,
                    gap: zonus_ui::taffy::Size {
                        width: length(4.0),
                        height: length(0.0),
                    },
                    ..grow_row(None)
                },
            )?;
            let name = field(&bus.name, bus.unbound.then_some(t::WARNING));
            let id = ui.add_child_styled(block, name, fixed(length(100.0), length(ROW)))?;
            self.parts.push((id, Part::BusName(output, b)));
            let pickers = ui.add_child_styled(
                block,
                Container::new(),
                Style {
                    flex_wrap: FlexWrap::Wrap,
                    gap: zonus_ui::taffy::Size {
                        width: length(4.0),
                        height: length(2.0),
                    },
                    size: zonus_ui::taffy::Size {
                        width: length((PICKER + 4.0) * PICKERS_PER_LINE as f32),
                        height: auto(),
                    },
                    ..Style::DEFAULT
                },
            )?;
            for (k, pick) in bus.picks.iter().enumerate() {
                let mut combo = Combo::new(&items, pick.unwrap_or(0));
                combo = combo.with_label(format!("Channel {} of {}", k + 1, bus.name));
                let id = ui.add_child_styled(pickers, combo, fixed(length(PICKER), length(ROW)))?;
                self.parts.push((id, Part::Pick(output, b, k)));
            }
            // How many channels, typed or dragged in place (C++ asked in a prompt from a button).
            let width = ui.add_child_styled(
                block,
                NumberEntry::new(bus.width as f64, 1.0, MAX_BUS_WIDTH as f64)
                    .with_format(channels_text)
                    .with_parse(channels_parse)
                    .with_drag_step(0.1)
                    .with_label(format!("Channels of {}", bus.name)),
                fixed(length(54.0), length(ROW)),
            )?;
            self.parts.push((width, Part::Width(output, b)));
            let remove = ui.add_child_styled(
                block,
                Button::new("X").compact().face_token(t::DANGER),
                fixed(length(26.0), length(ROW)),
            )?;
            self.parts.push((remove, Part::Remove(output, b)));
        }
        let l = ui.add_child_styled(self.content, Container::new(), line(ROW))?;
        for (text, w, part) in [
            ("+ Mono bus", 110.0, Part::AddMono(output)),
            ("+ Stereo bus", 110.0, Part::AddStereo(output)),
            ("+ Multichannel bus", 150.0, Part::AddMulti(output)),
        ] {
            let id = ui.add_child_styled(l, Button::new(text), fixed(length(w), length(ROW)))?;
            self.parts.push((id, part));
        }
        ui.add_child_styled(
            self.content,
            Container::new(),
            fixed(auto(), length(GAP * 2.0)),
        )?;
        Some(())
    }

    fn bus_choice(
        &mut self,
        ui: &mut Ui,
        label: &str,
        list: &(Vec<String>, usize),
        part: Part,
    ) -> Option<()> {
        let l = ui.add_child_styled(self.content, Container::new(), line(ROW))?;
        ui.add_child_styled(
            l,
            Label::new(label).with_token(t::HEADING),
            fixed(length(150.0), auto()),
        )?;
        let items: Vec<&str> = list.0.iter().map(String::as_str).collect();
        let id = ui.add_child_styled(
            l,
            Combo::new(&items, list.1).with_label(label),
            fixed(length(300.0), length(ROW)),
        )?;
        self.parts.push((id, part));
        Some(())
    }

    /// The tab's own actions, as what the user did.
    pub fn on_action(&self, action: &Action) -> Option<BussesAction> {
        let part = self
            .parts
            .iter()
            .find(|(id, _)| *id == action.source)
            .map(|(_, p)| *p)?;
        if let Some(FieldAction::Committed { text, .. }) = action.get::<FieldAction>() {
            let name = text.clone();
            return match part {
                Part::ChannelName(output, channel) => Some(BussesAction::RenameChannel {
                    output,
                    channel,
                    name,
                }),
                Part::BusName(output, bus) => Some(BussesAction::RenameBus { output, bus, name }),
                _ => None,
            };
        }
        if let Some(&ComboAction::Selected(i)) = action.get::<ComboAction>() {
            return match part {
                Part::Pick(output, bus, k) => Some(BussesAction::Pick {
                    output,
                    bus,
                    k,
                    item: Some(i),
                }),
                Part::Master => Some(BussesAction::Master(i)),
                Part::Metronome => Some(BussesAction::Metronome(i)),
                _ => None,
            };
        }
        if let Some(&NumberAction::Committed(v)) = action.get::<NumberAction>()
            && let Part::Width(output, bus) = part
        {
            return Some(BussesAction::Width {
                output,
                bus,
                width: v.round() as i32,
            });
        }
        if action.get::<ButtonAction>().is_some() {
            return match part {
                Part::Remove(output, bus) => Some(BussesAction::Remove { output, bus }),
                Part::AddMono(o) => Some(BussesAction::AddMono(o)),
                Part::AddStereo(o) => Some(BussesAction::AddStereo(o)),
                Part::AddMulti(o) => Some(BussesAction::AddMultichannel(o)),
                _ => None,
            };
        }
        None
    }
}
