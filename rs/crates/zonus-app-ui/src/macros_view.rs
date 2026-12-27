//! Settings > Macros (the C++ `MacroSettingsTab`): which macro is edited, with New, Rename,
//! Duplicate, Delete and Run beside it; its shortcut; its steps in the shared command-list editor,
//! numbered; the note under them. With no macros, a line saying how to make one. A name is typed in
//! place of the picker that shows it (Rename). It shows `macros_page`'s view and reports
//! [`MacrosAction`]s; the page is made again on `show`.

use zonus_app_core::command_list::ListOptions;
use zonus_app_core::macros_page::{EMPTY, MacrosView, NOTE};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Combo, ComboAction, Container, FieldAction, Label, TextField, Ui,
    WidgetId,
};

use crate::arrangement::{fixed, grow, grow_row};
use crate::command_list_view::{CommandListAction, CommandListView};
use crate::settings_theme::tokens as t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MacrosAction {
    /// The picker chose macro `index`.
    Select(usize),
    New,
    /// Rename pressed: the name is typed in place of the picker.
    StartRename,
    /// The name typed (Return or a click away); None: Escape.
    Rename(Option<String>),
    Duplicate,
    Delete,
    Run,
    Steps(CommandListAction),
}

const ROW: f32 = 26.0;

pub struct MacrosPageView {
    page: WidgetId,
    parts: Vec<(WidgetId, MacrosAction)>,
    picker: Option<WidgetId>,
    name: Option<WidgetId>,
    pub steps: Option<CommandListView>,
}

impl MacrosPageView {
    pub fn build(ui: &mut Ui, page: WidgetId, v: &MacrosView, renaming: bool) -> Option<Self> {
        ui.set_style(
            page,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(12.0),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(4.0),
                },
                ..Style::DEFAULT
            },
        );
        let mut me = Self {
            page,
            parts: Vec::new(),
            picker: None,
            name: None,
            steps: None,
        };
        me.show(ui, v, renaming);
        Some(me)
    }

    /// The page made again; `renaming` puts the name field where the picker is.
    pub fn show(&mut self, ui: &mut Ui, v: &MacrosView, renaming: bool) {
        for id in ui.children(self.page).to_vec() {
            ui.remove(id);
        }
        self.parts.clear();
        self.picker = None;
        self.name = None;
        self.steps = None;
        let _ = self.fill(ui, v, renaming);
    }

    fn fill(&mut self, ui: &mut Ui, v: &MacrosView, renaming: bool) -> Option<()> {
        let has = v.selected.is_some();
        let row = ui.add_child_styled(
            self.page,
            Container::new(),
            Style {
                align_items: AlignItems::CENTER,
                gap: zonus_ui::taffy::Size {
                    width: length(4.0),
                    height: length(0.0),
                },
                ..grow_row(Some(ROW))
            },
        )?;
        ui.add_child_styled(
            row,
            Label::new("Macro").with_token(t::LABEL),
            fixed(length(52.0), auto()),
        )?;
        let field = fixed(length(200.0), length(ROW));
        match (renaming, v.selected) {
            (true, Some(i)) => {
                let f = ui.add_child_styled(row, TextField::new(v.names[i].as_str()), field)?;
                ui.with_widget::<TextField, _>(f, |_, ctx| ctx.request_focus());
                self.name = Some(f);
            }
            _ => {
                let names: Vec<&str> = v.names.iter().map(String::as_str).collect();
                self.picker = ui.add_child_styled(
                    row,
                    Combo::new(&names, v.selected.unwrap_or(0)).with_label("Macro"),
                    field,
                );
            }
        }
        for (text, w, a, live) in [
            ("New", 56.0, MacrosAction::New, true),
            ("Rename", 70.0, MacrosAction::StartRename, has),
            ("Duplicate", 80.0, MacrosAction::Duplicate, has),
            ("Delete", 64.0, MacrosAction::Delete, has),
        ] {
            let mut b = Button::new(text).compact();
            if !live {
                b = b.disabled();
            }
            let id = ui.add_child_styled(row, b, fixed(length(w), length(ROW)))?;
            self.parts.push((id, a));
        }
        ui.add_child_styled(row, Container::new(), grow())?;
        let mut run = Button::new("Run")
            .compact()
            .with_tooltip("Run it now, on what is selected in the main window");
        if !has {
            run = run.disabled();
        }
        let id = ui.add_child_styled(row, run, fixed(length(56.0), length(ROW)))?;
        self.parts.push((id, MacrosAction::Run));

        ui.add_child_styled(
            self.page,
            Label::new(v.shortcut.as_str()).with_token(t::HINT),
            Style {
                margin: zonus_ui::taffy::Rect {
                    left: length(60.0),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..Style::DEFAULT
            },
        )?;
        if has {
            self.steps = CommandListView::build(
                ui,
                self.page,
                &v.steps,
                v.step_selected,
                ListOptions::SEQUENCE,
                false,
            );
        } else {
            ui.add_child_styled(self.page, Label::new(EMPTY).with_token(t::HINT), grow())?;
        }
        ui.add_child(self.page, Label::new(NOTE).with_token(t::HINT))?;
        Some(())
    }

    pub fn owns(&self, action: &Action) -> bool {
        let s = Some(action.source);
        self.parts.iter().any(|(id, _)| *id == action.source)
            || s == self.picker
            || s == self.name
            || self.steps.as_ref().is_some_and(|l| l.owns(action))
    }

    pub fn on_action(&self, action: &Action) -> Option<MacrosAction> {
        if let Some(a) = self.steps.as_ref().and_then(|l| l.on_action(action)) {
            return Some(MacrosAction::Steps(a));
        }
        let s = Some(action.source);
        if let Some(&ComboAction::Selected(i)) = action.get::<ComboAction>()
            && s == self.picker
        {
            return Some(MacrosAction::Select(i));
        }
        if s == self.name {
            return match action.get::<FieldAction>()? {
                FieldAction::Committed { text, .. } => {
                    Some(MacrosAction::Rename(Some(text.clone())))
                }
                FieldAction::Cancelled => Some(MacrosAction::Rename(None)),
                FieldAction::Edited(_) | FieldAction::Navigate(_) => None,
            };
        }
        if action.get::<ButtonAction>().is_some() {
            return self
                .parts
                .iter()
                .find(|(id, _)| *id == action.source)
                .map(|(_, a)| a.clone());
        }
        None
    }
}
