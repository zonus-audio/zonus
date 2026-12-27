//! View > Workspaces (C++ `MainComponent::saveWorkspace`, `applyWorkspace`): Save Workspace...
//! asks a name and keeps the dock layout under it in `ui.json`; choosing one puts its layout back
//! (`zonus_app_core::workspaces`).

use zonus_app_core::ui_settings::UiSettings;
use zonus_app_core::workspaces::{self, WorkspaceChoice};
use zonus_ui::{PromptAction, Ui, WidgetId};

use super::{Host, ZonusApp};

impl ZonusApp {
    pub(crate) fn workspace_choice(&mut self, host: &mut dyn Host, choice: WorkspaceChoice) {
        match choice {
            WorkspaceChoice::Save => self.ask_workspace_name(host.ui()),
            WorkspaceChoice::Apply(i) => {
                if workspaces::apply(&mut self.model, i) {
                    self.store_toolbars();
                    self.sync_windows(host);
                }
            }
        }
    }

    fn ask_workspace_name(&mut self, ui: &mut Ui) {
        let prompt = zonus_ui::Prompt::new(
            "Save Workspace",
            "Name this workspace layout:",
            workspaces::DEFAULT_NAME,
        );
        let Some(i) = self.main_view() else {
            return;
        };
        self.workspace_prompt = self.views[i].1.open_prompt(ui, prompt);
    }

    /// Whether prompt `id` is Save Workspace's, which this answer then concerns.
    pub(crate) fn is_workspace_prompt(&self, id: WidgetId) -> bool {
        self.workspace_prompt == Some(id)
    }

    /// Save Workspace's name given: the layout as it is now kept under it, one of that name
    /// replaced. An empty name keeps nothing, as in C++.
    pub(crate) fn workspace_named(&mut self, host: &mut dyn super::Host, a: PromptAction) {
        self.workspace_prompt = None;
        let PromptAction::Committed(name) = a else {
            return;
        };
        // The floating windows where they are now, as C++ `captureWindowBounds` before it.
        self.keep_floating_windows(host);
        let ui = host.ui();
        let layout = workspaces::snapshot(&self.model);
        if !workspaces::save(&mut self.model.settings, &name, layout) {
            return;
        }
        let kept = self.model.settings.workspaces.clone();
        if let Some(dir) = &self.model.dir
            && let Err(e) = UiSettings::update_file(dir, |d| d.workspaces = kept)
        {
            eprintln!("zonus: the workspace was not saved: {e}");
        }
        self.status(
            ui,
            &format!("Workspace \u{201c}{}\u{201d} saved", name.trim()),
        );
    }
}
