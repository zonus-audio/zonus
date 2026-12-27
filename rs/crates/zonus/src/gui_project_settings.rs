//! The Project Settings window (lane I, P6 step 9; C++ `MainComponent::openProjectSettings`):
//! File, Project Settings... opens it once; each choice is stored in the project as one undo step and
//! the project rebuilt on it. A sample rate chosen here keeps this machine's setting in step and
//! leaves the device alone, as C++ did -- Audio Settings is where the device is set.

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::pattern_editor::{DENOMINATORS, NUMERATORS, PatternEditor};
use zonus_app_core::project_settings_page::{
    self as page, ProjectPatterns, Setting, project_signatures,
};
use zonus_app_ui::pattern_editor_view::PatternAction;
use zonus_app_ui::project_settings_view::{
    self as view, ProjectSettingsAction, ProjectSettingsView, ProjectShown,
};
use zonus_ui::{Action, Size, WindowKey};
use zonus_ui_winit::WindowSpec;

use super::{Host, ZonusApp};

#[derive(Default)]
pub(crate) struct ProjectSettingsState {
    window: Option<(WindowKey, ProjectSettingsView)>,
    editor: Option<PatternEditor>,
    /// The project changed under the window (an undo, another project): shown again when the loop
    /// is next idle.
    pub stale: bool,
}

impl ProjectSettingsState {
    pub(crate) fn window(&self) -> Option<WindowKey> {
        self.window.as_ref().map(|(w, _)| *w)
    }
}

impl ZonusApp {
    /// What the window shows now; its rows, the phase, the patterns.
    fn project_settings_show(&mut self, f: impl FnOnce(&ProjectShown, &mut Self)) {
        let p = &self.session.project;
        let audio: Vec<_> = Setting::AUDIO
            .iter()
            .map(|s| (*s, page::row(p, *s)))
            .collect();
        let comping: Vec<_> = Setting::COMPING
            .iter()
            .map(|s| (*s, page::row(p, *s)))
            .collect();
        let phase = page::grid_phase(p);
        let editor = self
            .settings_ui
            .project
            .editor
            .get_or_insert_with(|| PatternEditor::new(project_signatures(p)));
        let source = ProjectPatterns {
            project: p,
            user: &self.model.settings.metronome_patterns,
        };
        let patterns = editor.rows(&source);
        let add = (editor.add_numerator, editor.add_denominator);
        let shown = ProjectShown {
            audio: &audio,
            comping: &comping,
            grid_phase: &phase,
            patterns: &patterns,
            add,
        };
        f(&shown, self);
    }

    /// File > Project Settings...: the window, opened once.
    pub(crate) fn project_settings_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if id != commands::PROJECT_SETTINGS {
            return false;
        }
        if self.settings_ui.project.window.is_some() {
            return true;
        }
        let (w, h) = view::SIZE;
        let Some(win) = host.open_window(WindowSpec::new(page::TITLE, Size::new(w, h))) else {
            return true;
        };
        let Some(root) = host.ui().root(win) else {
            return true;
        };
        let mut built = None;
        self.project_settings_show(|shown, _| {
            built = ProjectSettingsView::build(host.ui(), root, shown);
        });
        match built {
            Some(v) => self.settings_ui.project.window = Some((win, v)),
            None => host.close_window(win),
        }
        true
    }

    /// The window shown again if the project changed under it.
    pub(crate) fn refresh_stale_project_settings(&mut self, ui: &mut zonus_ui::Ui) {
        if std::mem::take(&mut self.settings_ui.project.stale) {
            self.show_project_settings(ui);
        }
    }

    fn show_project_settings(&mut self, ui: &mut zonus_ui::Ui) {
        let Some((win, mut v)) = self.settings_ui.project.window.take() else {
            return;
        };
        self.project_settings_show(|shown, _| v.show(ui, shown));
        self.settings_ui.project.window = Some((win, v));
    }

    pub(crate) fn project_settings_action(&mut self, host: &mut dyn Host, action: &Action) -> bool {
        let Some((win, v)) = &self.settings_ui.project.window else {
            return false;
        };
        if host.ui().window_of(action.source) != Some(*win) && !v.owns(action) {
            return false;
        }
        let Some(a) = v.on_action(action) else {
            return true;
        };
        let p = &mut self.session.project;
        let edited = match a {
            ProjectSettingsAction::Choose(s, i) => {
                if let Some(rate) = page::choose(p, s, i) {
                    self.audio_settings.sample_rate = rate;
                }
                true
            }
            ProjectSettingsAction::ResetGrid => {
                p.set_grid_beat_offset(0.0);
                true
            }
            ProjectSettingsAction::Pattern(pa) => {
                let editor = self
                    .settings_ui
                    .project
                    .editor
                    .get_or_insert_with(|| PatternEditor::new(project_signatures(p)));
                match pa {
                    PatternAction::Cycle(sig, beat) => {
                        let source = ProjectPatterns {
                            project: p,
                            user: &self.model.settings.metronome_patterns,
                        };
                        let next = editor.cycled(&source, sig, beat);
                        p.set_metronome_pattern_override(sig, Some(&next));
                        true
                    }
                    PatternAction::Reset(sig) => {
                        p.set_metronome_pattern_override(sig, None);
                        true
                    }
                    PatternAction::AddNumerator(i) => {
                        editor.add_numerator = NUMERATORS.start() + i as i32;
                        false
                    }
                    PatternAction::AddDenominator(i) => {
                        editor.add_denominator = DENOMINATORS.get(i).copied().unwrap_or(4);
                        false
                    }
                    PatternAction::Add => {
                        editor.add();
                        false
                    }
                }
            }
        };
        if edited {
            // The runtime built again on the project's new values (pan law, stretch, the click).
            if let Err(e) = self.adopt_engine() {
                eprintln!("zonus: {e}");
            }
            self.refresh_arrangement(host.ui());
            self.show_title(host);
        }
        self.show_project_settings(host.ui());
        true
    }

    pub(crate) fn project_settings_close(
        &mut self,
        host: &mut dyn Host,
        window: WindowKey,
    ) -> bool {
        if self.settings_ui.project.window() != Some(window) {
            return false;
        }
        self.settings_ui.project.window = None;
        host.close_window(window);
        true
    }
}
