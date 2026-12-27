//! Settings > Metronome (the C++ `MetronomeSettingsTab` and `MetronomePatternEditor`): when the
//! click sounds, how often, a grid of each accent's level, sound, pitch, length and MIDI note and
//! velocity, the MIDI channel, and the accent patterns per time signature. It shows
//! `metronome_page`'s view and `pattern_editor`'s rows and reports [`MetronomeAction`]s; its content
//! is rebuilt on each `show`, inside a scroll view.

use zonus_app_core::metronome_page::{
    self as page, AccentRow, COLUMNS, MetronomeView, STRIDES, SUBDIVISIONS,
};
use zonus_app_core::pattern_editor::{Accent, PatternRow};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Combo, ComboAction, Container, Label, Menu, MenuAction,
    MenuCommand, MenuPopup, NumberAction, NumberEntry, Placement, ScrollView, Toggle, ToggleAction,
    Ui, WidgetId,
};

use crate::arrangement::{fixed, grow, grow_row};
use crate::pattern_editor_view::{PatternAction, PatternEditorView};
use crate::settings_theme::tokens as t;

/// What the user did on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MetronomeAction {
    DuringPlayback(bool),
    DuringRecording(bool),
    Subdivision(usize),
    Stride(usize),
    /// A grid cell committed: the accent, the column (`COLUMNS`' index), the value.
    Cell(Accent, usize, f64),
    MidiChannel(f64),
    /// The sample menu's choices: a file, or back to the tone.
    ChooseSample(Accent),
    UseTone(Accent),
    /// The accent patterns' editor.
    Pattern(PatternAction),
}

const PAD: f32 = 16.0;
const ROW: f32 = 24.0;
const NAME: f32 = 100.0;
const CELL: f32 = 74.0;

const CHOOSE: u32 = 1;
const TONE: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Playback,
    Recording,
    Subdivision,
    Stride,
    Cell(Accent, usize),
    Sample(Accent),
    Channel,
}

pub struct MetronomePage {
    content: WidgetId,
    parts: Vec<(WidgetId, Part)>,
    /// The accents that play a file now (their menu offers the tone back).
    sampled: Vec<Accent>,
    /// The sample menu open, and for which accent.
    menu: Option<(WidgetId, Accent)>,
    patterns: PatternEditorView,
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

fn line(height: f32, gap: f32) -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(gap),
            height: length(0.0),
        },
        ..grow_row(Some(height))
    }
}

fn number(value: f64, (min, max, step): (f64, f64, f64), label: String) -> NumberEntry {
    let decimals = if step < 1.0 { 2 } else { 0 };
    let entry = NumberEntry::new(value, min, max)
        .with_drag_step(step.max((max - min) / 300.0))
        .with_key_step(step)
        .with_label(label);
    if decimals == 2 {
        entry.with_format(|v| format!("{v:.2}"))
    } else {
        entry.with_format(|v| format!("{}", v.round() as i64))
    }
}

impl MetronomePage {
    /// The page inside `parent`, as `v` and `patterns` say.
    pub fn build(
        ui: &mut Ui,
        parent: WidgetId,
        v: &MetronomeView,
        patterns: &[PatternRow],
        add: (i32, i32),
    ) -> Option<Self> {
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
                    width: length(640.0),
                    height: auto(),
                },
                ..column(6.0)
            },
        )?;
        let mut me = Self {
            content,
            parts: Vec::new(),
            sampled: Vec::new(),
            menu: None,
            patterns: PatternEditorView::default(),
        };
        me.show(ui, v, patterns, add);
        Some(me)
    }

    /// The page made again from `v`.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        v: &MetronomeView,
        patterns: &[PatternRow],
        add: (i32, i32),
    ) {
        for id in ui.children(self.content).to_vec() {
            ui.remove(id);
        }
        self.parts.clear();
        self.sampled = v
            .rows
            .iter()
            .filter(|r| !r.tone)
            .map(|r| r.accent)
            .collect();
        let _ = self.fill(ui, v, patterns, add);
    }

    fn part(&mut self, id: WidgetId, p: Part) {
        self.parts.push((id, p));
    }

    fn fill(
        &mut self,
        ui: &mut Ui,
        v: &MetronomeView,
        patterns: &[PatternRow],
        add: (i32, i32),
    ) -> Option<()> {
        let c = self.content;
        // When it clicks: two switches, not a mode -- both off is a real setting.
        let l = ui.add_child_styled(c, Container::new(), line(ROW, 8.0))?;
        let id = ui.add_child(l, Toggle::new("Click during playback", v.during_playback))?;
        self.part(id, Part::Playback);
        let id = ui.add_child(l, Toggle::new("Click during recording", v.during_recording))?;
        self.part(id, Part::Recording);
        ui.add_child(
            l,
            Label::new("With both off, only the count-in clicks.").with_token(t::HINT),
        )?;

        let l = ui.add_child_styled(c, Container::new(), line(ROW, 8.0))?;
        ui.add_child_styled(
            l,
            Label::new("Click on").with_token(t::LABEL),
            fixed(length(72.0), auto()),
        )?;
        let id = ui.add_child_styled(
            l,
            Combo::new(&SUBDIVISIONS, v.subdivision).with_label("Click on"),
            fixed(length(210.0), length(ROW)),
        )?;
        self.part(id, Part::Subdivision);
        ui.add_child_styled(
            l,
            Label::new("Every").with_token(t::LABEL),
            fixed(length(44.0), auto()),
        )?;
        let strides: Vec<&str> = STRIDES.iter().map(|(_, s)| *s).collect();
        let id = ui.add_child_styled(
            l,
            Combo::new(&strides, v.stride).with_label("Every"),
            fixed(length(220.0), length(ROW)),
        )?;
        self.part(id, Part::Stride);

        // One row per accent, one column per property: the numbers side by side, for comparing.
        let l = ui.add_child_styled(c, Container::new(), line(20.0, 6.0))?;
        ui.add_child_styled(l, Container::new(), fixed(length(NAME), auto()))?;
        for title in COLUMNS {
            ui.add_child_styled(
                l,
                Label::new(title).with_token(t::HINT),
                fixed(length(CELL), auto()),
            )?;
        }
        for r in &v.rows {
            self.accent_row(ui, r)?;
        }
        ui.add_child(
            c,
            Label::new(
                "The accent sounds where an accent pattern puts it. Sound: the tone, or a file \
                 (copied into the Metronome folder). MIDI notes are what Fill with Click writes.",
            )
            .with_token(t::HINT),
        )?;
        let l = ui.add_child_styled(c, Container::new(), line(ROW, 6.0))?;
        ui.add_child_styled(
            l,
            Label::new("MIDI channel").with_token(t::LABEL),
            fixed(length(NAME), auto()),
        )?;
        let id = ui.add_child_styled(
            l,
            number(v.midi_channel, page::CHANNEL, "MIDI channel".into()),
            fixed(length(CELL), length(ROW)),
        )?;
        self.part(id, Part::Channel);

        ui.add_child(
            c,
            Label::new(
                "Your accent patterns - click a beat to cycle Downbeat, Accent, Beat, Off. A song can \
                 have its own: Project Settings > Metronome.",
            )
            .with_token(t::HINT),
        )?;
        self.patterns.build(ui, c, patterns, add)?;
        Some(())
    }

    fn accent_row(&mut self, ui: &mut Ui, r: &AccentRow) -> Option<()> {
        let l = ui.add_child_styled(self.content, Container::new(), line(ROW, 6.0))?;
        ui.add_child_styled(
            l,
            Label::new(r.title).with_token(t::LABEL),
            fixed(length(NAME), auto()),
        )?;
        let cell = || fixed(length(CELL), length(ROW));
        let a = r.accent;
        let name = |what: &str| format!("{} {what}", r.title);
        let id = ui.add_child_styled(l, number(r.level, page::LEVEL, name("level")), cell())?;
        self.part(id, Part::Cell(a, 0));
        let mut sample = Button::new(r.sample.as_str())
            .compact()
            .with_tooltip(r.sample_tip.clone());
        if r.missing {
            sample = sample.face_token(t::DANGER);
        }
        let id = ui.add_child_styled(l, sample, cell())?;
        self.part(id, Part::Sample(a));
        // Pitch and length mean something only for the tone: shown, not editable, for a file.
        for (col, value, range, what) in [
            (2, r.hz, page::HZ, "pitch"),
            (3, r.length, page::LENGTH, "length"),
        ] {
            if r.tone {
                let id = ui.add_child_styled(l, number(value, range, name(what)), cell())?;
                self.part(id, Part::Cell(a, col));
            } else {
                ui.add_child_styled(
                    l,
                    Label::new(format!("{}", value.round() as i64)).with_token(t::HINT),
                    cell(),
                )?;
            }
        }
        let id = ui.add_child_styled(l, number(r.note, page::NOTE, name("MIDI note")), cell())?;
        self.part(id, Part::Cell(a, 4));
        let id = ui.add_child_styled(
            l,
            number(r.velocity, page::VELOCITY, name("velocity")),
            cell(),
        )?;
        self.part(id, Part::Cell(a, 5));
        Some(())
    }

    /// Whether `action` is this page's: its own widgets', or the sample menu's choice (which
    /// arrives after the menu has left the window).
    pub fn owns(&self, action: &Action) -> bool {
        self.parts.iter().any(|(id, _)| *id == action.source)
            || self.patterns.owns(action)
            || (self.menu.is_some() && action.get::<MenuAction>().is_some())
    }

    /// The page's own actions, as what the user did; a click on a sample cell opens its menu.
    pub fn on_action(&mut self, ui: &mut Ui, action: &Action) -> Option<MetronomeAction> {
        if let Some(MenuAction::Chosen(id)) = action.get::<MenuAction>()
            && let Some((_, a)) = self.menu.take()
        {
            return match *id {
                CHOOSE => Some(MetronomeAction::ChooseSample(a)),
                TONE => Some(MetronomeAction::UseTone(a)),
                _ => None,
            };
        }
        if let Some(a) = self.patterns.on_action(action) {
            return Some(MetronomeAction::Pattern(a));
        }
        let part = self
            .parts
            .iter()
            .find(|(id, _)| *id == action.source)
            .map(|(_, p)| *p)?;
        if let Some(&ToggleAction::Changed(on)) = action.get::<ToggleAction>() {
            return match part {
                Part::Playback => Some(MetronomeAction::DuringPlayback(on)),
                Part::Recording => Some(MetronomeAction::DuringRecording(on)),
                _ => None,
            };
        }
        if let Some(&ComboAction::Selected(i)) = action.get::<ComboAction>() {
            return match part {
                Part::Subdivision => Some(MetronomeAction::Subdivision(i)),
                Part::Stride => Some(MetronomeAction::Stride(i)),
                _ => None,
            };
        }
        if let Some(&NumberAction::Committed(v)) = action.get::<NumberAction>() {
            return match part {
                Part::Cell(a, col) => Some(MetronomeAction::Cell(a, col, v)),
                Part::Channel => Some(MetronomeAction::MidiChannel(v)),
                _ => None,
            };
        }
        if action.get::<ButtonAction>().is_some() {
            return match part {
                Part::Sample(a) => {
                    self.open_sample_menu(ui, action.source, a);
                    None
                }
                _ => None,
            };
        }
        None
    }

    /// "Choose a sound file..." or "Use the tone" under the sample cell.
    fn open_sample_menu(&mut self, ui: &mut Ui, cell: WidgetId, a: Accent) {
        let has_sample = self.sampled.contains(&a);
        let menu = Menu::new()
            .command(MenuCommand::new(CHOOSE, "Choose a sound file\u{2026}"))
            .command(MenuCommand::new(TONE, "Use the tone").enabled(has_sample));
        let anchor = ui.rect(cell).unwrap_or_default();
        if let Some(popup) = ui.open_popup(cell, MenuPopup::new(menu), anchor, Placement::Below) {
            self.menu = Some((popup, a));
        }
    }
}
