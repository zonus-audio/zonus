//! Accent patterns drawn (the C++ `MetronomePatternEditor`'s rows): a row per time signature with
//! a cell per felt beat in its accent's colour, the source's note and a Reset, then "Add a time
//! signature". Settings > Metronome and Project Settings > Metronome both build it into their page
//! and hand it the actions of their window; it shows `pattern_editor`'s rows and reports
//! [`PatternAction`]s.

use zonus_app_core::pattern_editor::{Accent, DENOMINATORS, NUMERATORS, PatternRow, TimeSignature};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{Action, Button, ButtonAction, Combo, ComboAction, Container, Label, Ui, WidgetId};

use crate::arrangement::{fixed, grow, grow_row};
use crate::settings_theme::tokens as t;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternAction {
    /// A beat clicked: its signature and felt beat.
    Cycle(TimeSignature, i32),
    Reset(TimeSignature),
    AddNumerator(usize),
    AddDenominator(usize),
    Add,
}

const ROW: f32 = 24.0;
const BEAT: f32 = 28.0;

/// The face of a beat: the metronome's colour at the accent's strength.
pub fn accent_face(a: Accent) -> &'static str {
    match a {
        Accent::Downbeat => t::BEAT_DOWNBEAT,
        Accent::Accent => t::BEAT_ACCENT,
        Accent::Beat => t::BEAT_BEAT,
        Accent::Subdivision => t::BEAT_SUBDIVISION,
        Accent::Off => t::BEAT_OFF,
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

/// The widgets of the editor's rows, built into a page.
#[derive(Default)]
pub struct PatternEditorView {
    parts: Vec<(WidgetId, PatternAction)>,
    numerator: Option<WidgetId>,
    denominator: Option<WidgetId>,
}

impl PatternEditorView {
    /// The rows and the add row, appended to the column `parent`; `add` is the signature Add adds.
    pub fn build(
        &mut self,
        ui: &mut Ui,
        parent: WidgetId,
        rows: &[PatternRow],
        add: (i32, i32),
    ) -> Option<()> {
        self.parts.clear();
        for p in rows {
            let l = ui.add_child_styled(parent, Container::new(), line(26.0, 0.0))?;
            ui.add_child_styled(
                l,
                Label::new(p.name.as_str()).with_token(t::LABEL),
                fixed(length(56.0), auto()),
            )?;
            for (i, a) in p.cells.iter().enumerate() {
                let id = ui.add_child_styled(
                    l,
                    Button::new((i + 1).to_string())
                        .compact()
                        .face_token(accent_face(*a))
                        .with_tooltip(format!("{} beat {}: {a:?}", p.name, i + 1)),
                    fixed(length(BEAT), length(ROW)),
                )?;
                self.parts.push((id, PatternAction::Cycle(p.sig, i as i32)));
                ui.add_child_styled(l, Container::new(), fixed(length(2.0), auto()))?;
            }
            ui.add_child_styled(l, Container::new(), grow())?;
            ui.add_child(l, Label::new(p.note.as_str()).with_token(t::HINT))?;
            ui.add_child_styled(l, Container::new(), fixed(length(8.0), auto()))?;
            let mut reset = Button::new("Reset").compact();
            if !p.reset_enabled {
                reset = reset.disabled();
            }
            let id = ui.add_child_styled(l, reset, fixed(length(60.0), length(ROW)))?;
            self.parts.push((id, PatternAction::Reset(p.sig)));
        }
        let l = ui.add_child_styled(parent, Container::new(), line(ROW, 6.0))?;
        ui.add_child_styled(
            l,
            Label::new("Add a time signature").with_token(t::HINT),
            fixed(length(150.0), auto()),
        )?;
        let nums: Vec<String> = NUMERATORS.map(|n| n.to_string()).collect();
        let nums: Vec<&str> = nums.iter().map(String::as_str).collect();
        let n = (add.0 - NUMERATORS.start()).max(0) as usize;
        self.numerator = ui.add_child_styled(
            l,
            Combo::new(&nums, n).with_label("Beats in the bar"),
            fixed(length(60.0), length(ROW)),
        );
        ui.add_child(l, Label::new("/").with_token(t::LABEL))?;
        let dens: Vec<String> = DENOMINATORS.iter().map(|d| d.to_string()).collect();
        let dens: Vec<&str> = dens.iter().map(String::as_str).collect();
        let d = DENOMINATORS.iter().position(|d| *d == add.1).unwrap_or(0);
        self.denominator = ui.add_child_styled(
            l,
            Combo::new(&dens, d).with_label("Beat value"),
            fixed(length(60.0), length(ROW)),
        );
        let id = ui.add_child_styled(l, Button::new("Add"), fixed(length(60.0), length(ROW)))?;
        self.parts.push((id, PatternAction::Add));
        Some(())
    }

    /// Whether `action` comes from one of the editor's widgets.
    pub fn owns(&self, action: &Action) -> bool {
        let s = Some(action.source);
        self.parts.iter().any(|(id, _)| *id == action.source)
            || s == self.numerator
            || s == self.denominator
    }

    pub fn on_action(&self, action: &Action) -> Option<PatternAction> {
        let s = Some(action.source);
        if let Some(&ComboAction::Selected(i)) = action.get::<ComboAction>() {
            return match s {
                s if s == self.numerator => Some(PatternAction::AddNumerator(i)),
                s if s == self.denominator => Some(PatternAction::AddDenominator(i)),
                _ => None,
            };
        }
        if action.get::<ButtonAction>().is_some() {
            return self
                .parts
                .iter()
                .find(|(id, _)| *id == action.source)
                .map(|(_, a)| *a);
        }
        None
    }
}
