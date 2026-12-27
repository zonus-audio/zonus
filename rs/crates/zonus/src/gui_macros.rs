//! Settings > Macros (lane I, P6 step 9) and running a macro. Every edit goes out at once --
//! into the shell model (its menus and names read the set) and over `ui.json` as it is now -- since
//! a macro is a command the moment it exists. A macro runs its steps through the app's own command
//! path as one undo step (C++ `runMacroCommand`); it stops at a step a macro may not hold or this
//! version does not have, and one too long with its macros in it is not run, each said in the
//! status bar. (A step not available now cannot be told yet: the app's commands do not say.)

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::macros::{MacroSet, is_macro_id, macro_plan_message};
use zonus_app_core::macros_page::{MacrosPage, MacrosView};
use zonus_app_core::ui_settings::UiSettings;
use zonus_app_ui::command_list_view::CommandListAction;
use zonus_app_ui::macros_view::MacrosAction;
use zonus_ui::WindowKey;
use zonus_ui_winit::{Alert, AlertLevel};

use super::settings::command_picker::PickTarget;
use super::{Host, ZonusApp};

#[derive(Default)]
pub(crate) struct MacrosUi {
    pub page: Option<MacrosPage>,
    pub renaming: bool,
}

impl ZonusApp {
    pub(crate) fn macros_shown(&mut self) -> (MacrosView, bool) {
        let page = self
            .settings_ui
            .macros
            .page
            .get_or_insert_with(|| MacrosPage::new(&self.model.macros, None));
        let page = page.clone();
        let view = page.view(
            &self.model.macros,
            &self.model.keymap,
            &self.command_label(),
        );
        (view, self.settings_ui.macros.renaming)
    }

    /// Settings opened, or brought to the front, on its Macros tab (C++ `openSettings ("Macros")`).
    pub(crate) fn open_macros_settings(&mut self, host: &mut dyn Host) {
        self.settings_command(host, commands::SETTINGS);
        if let Some(win) = self.settings_ui.window() {
            if let Some(v) = self.settings_ui.view_mut() {
                v.show_macros_tab(host.ui());
            }
            host.raise_window(win);
        }
    }

    /// Edit Macros (C++ `C::editMacros`): true for that command only.
    pub(crate) fn macros_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if id != commands::EDIT_MACROS {
            return false;
        }
        self.open_macros_settings(host);
        true
    }

    /// The page made again (an open picker goes with its button).
    pub(crate) fn show_macros_page(&mut self, ui: &mut zonus_ui::Ui) {
        self.close_picker(ui);
        let (view, renaming) = self.macros_shown();
        if let Some(v) = self.settings_ui.view_mut() {
            v.macros.show(ui, &view, renaming);
        }
    }

    /// Only the steps' list again, so an open picker stays open for the next pick.
    fn show_macro_steps(&mut self, ui: &mut zonus_ui::Ui) {
        let (view, _) = self.macros_shown();
        if let Some(l) = self
            .settings_ui
            .view_mut()
            .and_then(|v| v.macros.steps.as_mut())
        {
            l.show(ui, &view.steps, view.step_selected);
        }
    }

    /// The set stored: in the shell model and over `ui.json` as it is now.
    pub(crate) fn store_macros(&mut self, set: MacroSet) {
        if let Err(e) = self.try_store_macros(set.clone()) {
            self.model.settings.macros = set.to_value();
            self.model.macros = set;
            eprintln!("zonus: the macros were not saved: {e}");
        }
    }

    pub(super) fn try_store_macros(&mut self, set: MacroSet) -> std::io::Result<()> {
        let value = set.to_value();
        if let Some(dir) = &self.model.dir {
            UiSettings::update_file(dir, |settings| settings.macros = value.clone())?;
        }
        self.model.settings.macros = value;
        self.model.macros = set;
        Ok(())
    }

    /// Macro `id` run: its steps through the app's command path, then merged into one undo step.
    pub(crate) fn run_macro(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if !is_macro_id(id) {
            return false;
        }
        let mut plan = {
            let names = self.command_label();
            let known = |c: CommandId| names(c).is_some();
            self.model.macros.plan(id, &known)
        };
        let mark = self.session.project.graph().history_mark();
        // While recording, the macro itself was recorded when it was invoked; its steps are its own.
        self.macro_recorder.begin_run();
        for (i, s) in plan.run.clone().into_iter().enumerate() {
            // A step that cannot run when its turn comes stops the run (lane I's `command_state`).
            if !self.command_enabled(s) {
                plan = plan.stopped_at(i);
                break;
            }
            self.command(host, s);
        }
        self.macro_recorder.end_run();
        self.session.project.graph_mut().merge_history_since(mark);
        self.show_title(host);
        let message = {
            let names = self.command_label();
            let (all, _) = self.model.macros.expand(id);
            let name = (self.model.macros.find(id))
                .map(|m| m.name.clone())
                .unwrap_or_default();
            macro_plan_message(&name, &plan, all.len(), &names)
        };
        if let Some(m) = message {
            self.status(host.ui(), &m);
        }
        true
    }

    pub(crate) fn macros_action(&mut self, host: &mut dyn Host, win: WindowKey, a: MacrosAction) {
        // Neither redraws the page: the picker opens under its button, and a row chosen stays
        // chosen in the list on screen.
        match a {
            MacrosAction::Steps(CommandListAction::AddCommand(anchor)) => {
                self.open_macro_picker(host, anchor);
                return;
            }
            MacrosAction::Steps(CommandListAction::Selected(r)) => {
                if let Some(p) = self.settings_ui.macros.page.as_mut() {
                    p.steps.selected = r;
                }
                return;
            }
            _ => {}
        }
        let mut set = self.model.macros.clone();
        let page = self
            .settings_ui
            .macros
            .page
            .get_or_insert_with(|| MacrosPage::new(&set, None));
        let changed = match a {
            MacrosAction::Select(i) => {
                let id = set.all().get(i).map(|m| m.id);
                page.select(&set, id);
                false
            }
            MacrosAction::New => page.add(&mut set),
            MacrosAction::StartRename => {
                self.settings_ui.macros.renaming = true;
                false
            }
            MacrosAction::Rename(name) => {
                self.settings_ui.macros.renaming = false;
                name.is_some_and(|n| page.rename(&mut set, &n))
            }
            MacrosAction::Duplicate => page.duplicate(&mut set),
            MacrosAction::Delete => {
                // Asked, because it reaches beyond this page and settings have no undo.
                let Some((title, text)) = page.delete_question(&set) else {
                    return;
                };
                let alert = Alert::new(AlertLevel::Warning, title, text)
                    .button("Delete")
                    .button("Cancel");
                self.ask_in(host, Some(win), alert, |app, host, answer| {
                    if answer != Some(0) {
                        return;
                    }
                    let mut set = app.model.macros.clone();
                    let page = app.settings_ui.macros.page.as_mut();
                    if page.is_some_and(|p| p.remove(&mut set)) {
                        app.store_macros(set);
                    }
                    app.show_macros_page(host.ui());
                });
                return;
            }
            MacrosAction::Run => {
                if let Some(id) = page.selected {
                    self.run_macro(host, id);
                }
                false
            }
            MacrosAction::Steps(s) => self.macro_steps(host, s, &mut set),
        };
        if changed {
            self.store_macros(set);
        }
        self.show_macros_page(host.ui());
    }

    fn macro_steps(
        &mut self,
        host: &mut dyn Host,
        a: CommandListAction,
        set: &mut MacroSet,
    ) -> bool {
        let Some(page) = self.settings_ui.macros.page.as_mut() else {
            return false;
        };
        let list = &mut page.steps;
        let edited = match a {
            CommandListAction::Selected(r) => {
                list.selected = r;
                return false;
            }
            CommandListAction::AddCommand(anchor) => {
                self.open_macro_picker(host, anchor);
                return false;
            }
            CommandListAction::Remove => list.remove(),
            CommandListAction::Up => list.move_selected(-1),
            CommandListAction::Down => list.move_selected(1),
            // A macro is a sequence of commands: no separators, spacers or default to reset to.
            CommandListAction::AddSeparator
            | CommandListAction::AddSpacer
            | CommandListAction::AddWidget(_)
            | CommandListAction::Icon(_)
            | CommandListAction::Reset => false,
        };
        edited && page.store_steps(set)
    }

    /// Add Command's picker, over the commands the edited macro may hold.
    fn open_macro_picker(&mut self, host: &mut dyn Host, anchor: zonus_ui::WidgetId) {
        let Some(page) = self.settings_ui.macros.page.clone() else {
            return;
        };
        let set = self.model.macros.clone();
        self.open_picker(host, anchor, PickTarget::Macros, &|id| {
            page.can_add(&set, id)
        });
    }

    /// Command `id` picked: added to the steps, stored, and the steps shown again.
    pub(crate) fn macro_picked(&mut self, ui: &mut zonus_ui::Ui, id: CommandId) {
        let mut set = self.model.macros.clone();
        if let Some(page) = self.settings_ui.macros.page.as_mut() {
            page.steps.add_command(id);
            if page.store_steps(&mut set) {
                self.store_macros(set);
            }
        }
        self.show_macro_steps(ui);
    }
}
