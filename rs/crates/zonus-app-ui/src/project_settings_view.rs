//! The Project Settings window (the C++ `ProjectSettingsComponent`): Audio, Comping, Timeline and
//! Metronome tabs. A row is a label, one control and the sentence under it; the Metronome tab is
//! the accent patterns' editor over the project's. It shows `project_settings_page`'s rows and
//! reports [`ProjectSettingsAction`]s; each tab's content is made again on `show` (an undo can
//! change any of it).

use zonus_app_core::pattern_editor::PatternRow;
use zonus_app_core::project_settings_page::{
    ChoiceRow, GRID_NOTE, METRONOME_HEADING, Setting, TABS,
};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Combo, ComboAction, Container, Label, ScrollView, Tabs, Ui,
    WidgetId,
};

use crate::arrangement::{fixed, grow, grow_row};
use crate::pattern_editor_view::{PatternAction, PatternEditorView};
use crate::settings_theme::page_ground;
use crate::settings_theme::tokens as t;

/// The window's size: wide as C++ opened it, high enough for the tallest tab's notes.
pub const SIZE: (f32, f32) = (620.0, 640.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectSettingsAction {
    Choose(Setting, usize),
    /// "Reset to bar 1".
    ResetGrid,
    Pattern(PatternAction),
}

/// What the window shows.
pub struct ProjectShown<'a> {
    pub audio: &'a [(Setting, ChoiceRow)],
    pub comping: &'a [(Setting, ChoiceRow)],
    pub grid_phase: &'a str,
    pub patterns: &'a [PatternRow],
    pub add: (i32, i32),
}

const PAD: f32 = 16.0;
const ROW: f32 = 26.0;
const LABEL: f32 = 190.0;
const CONTROL: f32 = 240.0;

pub struct ProjectSettingsView {
    pages: [WidgetId; 4],
    combos: Vec<(WidgetId, Setting)>,
    reset: Option<WidgetId>,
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

fn line() -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(10.0),
            height: length(0.0),
        },
        ..grow_row(Some(ROW))
    }
}

/// A tab's page: a scroll view over a padded column, which is returned.
fn page(ui: &mut Ui, tabs: WidgetId) -> Option<WidgetId> {
    let ground = ui.add_child(tabs, page_ground())?;
    ui.set_style(ground, column(0.0));
    let scroll = ui.add_child_styled(
        ground,
        ScrollView::new(),
        Style {
            min_size: zonus_ui::taffy::Size {
                width: auto(),
                height: length(0.0),
            },
            ..grow()
        },
    )?;
    ui.add_child_styled(
        scroll,
        Container::new(),
        Style {
            padding: zonus_ui::taffy::Rect::length(PAD),
            size: zonus_ui::taffy::Size {
                width: length(SIZE.0 - 20.0),
                height: auto(),
            },
            ..column(4.0)
        },
    )
}

impl ProjectSettingsView {
    pub fn build(ui: &mut Ui, root: WidgetId, shown: &ProjectShown) -> Option<Self> {
        ui.set_style(root, column(0.0));
        let tabs = ui.add_child_styled(root, Tabs::new(&TABS, 0), grow())?;
        let pages = [
            page(ui, tabs)?,
            page(ui, tabs)?,
            page(ui, tabs)?,
            page(ui, tabs)?,
        ];
        let mut me = Self {
            pages,
            combos: Vec::new(),
            reset: None,
            patterns: PatternEditorView::default(),
        };
        me.show(ui, shown);
        Some(me)
    }

    /// Every tab made again from `shown`.
    pub fn show(&mut self, ui: &mut Ui, shown: &ProjectShown) {
        for p in self.pages {
            for id in ui.children(p).to_vec() {
                ui.remove(id);
            }
        }
        self.combos.clear();
        let _ = self.fill(ui, shown);
    }

    fn rows(&mut self, ui: &mut Ui, parent: WidgetId, rows: &[(Setting, ChoiceRow)]) -> Option<()> {
        for (s, r) in rows {
            let l = ui.add_child_styled(parent, Container::new(), line())?;
            ui.add_child_styled(
                l,
                Label::new(r.label).with_token(t::LABEL),
                fixed(length(LABEL), auto()),
            )?;
            let items: Vec<&str> = r.choices.iter().map(String::as_str).collect();
            let id = ui.add_child_styled(
                l,
                Combo::new(&items, r.chosen).with_label(r.label),
                fixed(length(CONTROL), length(ROW)),
            )?;
            self.combos.push((id, *s));
            note(ui, parent, &r.note)?;
        }
        Some(())
    }

    fn fill(&mut self, ui: &mut Ui, shown: &ProjectShown) -> Option<()> {
        let [audio, comping, timeline, metronome] = self.pages;
        self.rows(ui, audio, shown.audio)?;
        self.rows(ui, comping, shown.comping)?;

        let l = ui.add_child_styled(timeline, Container::new(), line())?;
        ui.add_child_styled(
            l,
            Label::new("Grid phase").with_token(t::LABEL),
            fixed(length(LABEL), auto()),
        )?;
        self.reset = ui.add_child_styled(
            l,
            Button::new("Reset to bar 1"),
            fixed(length(CONTROL), length(ROW)),
        );
        ui.add_child(l, Label::new(shown.grid_phase).with_token(t::NAME))?;
        note(ui, timeline, GRID_NOTE)?;

        ui.add_child(metronome, Label::new(METRONOME_HEADING).with_token(t::HINT))?;
        self.patterns
            .build(ui, metronome, shown.patterns, shown.add)?;
        Some(())
    }

    /// Whether `action` comes from this window's widgets.
    pub fn owns(&self, action: &Action) -> bool {
        self.combos.iter().any(|(id, _)| *id == action.source)
            || self.reset == Some(action.source)
            || self.patterns.owns(action)
    }

    pub fn on_action(&self, action: &Action) -> Option<ProjectSettingsAction> {
        if let Some(a) = self.patterns.on_action(action) {
            return Some(ProjectSettingsAction::Pattern(a));
        }
        if let Some(&ComboAction::Selected(i)) = action.get::<ComboAction>() {
            return self
                .combos
                .iter()
                .find(|(id, _)| *id == action.source)
                .map(|(_, s)| ProjectSettingsAction::Choose(*s, i));
        }
        if action.get::<ButtonAction>().is_some() && self.reset == Some(action.source) {
            return Some(ProjectSettingsAction::ResetGrid);
        }
        None
    }
}

/// The sentence under a row: its scope or its cost, in dim text.
fn note(ui: &mut Ui, parent: WidgetId, text: &str) -> Option<()> {
    ui.add_child_styled(
        parent,
        Label::new(text).with_token(t::HINT),
        Style {
            margin: zonus_ui::taffy::Rect {
                left: length(2.0),
                right: length(0.0),
                top: length(0.0),
                bottom: length(8.0),
            },
            ..Style::DEFAULT
        },
    )?;
    Some(())
}
