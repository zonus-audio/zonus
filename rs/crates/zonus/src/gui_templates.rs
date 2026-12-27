//! Track templates (C++ `MainComponentTemplates`): Save Track as Template... in a dialog of its own
//! (the Save Chain dialog with the lines on what it saves), Insert Track from Template in the Track
//! menu (after the selected track) and in the menu under the last lane (at the end), and what an
//! insert says when something did not come across -- whichever way it was inserted (these menus,
//! the Presets tab, a drop on the headers, the FX panel or a strip). The model is `zonus-app-core`'s
//! `track_template_commands`; a template's contents and its insert are the model's.

use std::path::PathBuf;

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::preset_catalog::track_template_entries;
use zonus_app_core::track_template_commands::{
    inserted_report, save_hint, save_info, template_choice, tracks_to_save,
};
use zonus_app_ui::save_preset_view::{self, SavePresetAction, SavePresetView};
use zonus_box::Uuid;
use zonus_model::project::TemplateInsert;
use zonus_model::track_template;
use zonus_ui::{Size, Ui, WindowKey};
use zonus_ui_winit::{AlertLevel, WindowSpec};

use super::{Host, ZonusApp};

const TITLE: &str = "Save Track as Template";

/// The Save dialog, and the inserts waiting to say what did not come across.
#[derive(Default)]
pub struct TemplatesState {
    dialog: Option<(WindowKey, SavePresetView, Vec<Uuid>)>,
    close_dialog: bool,
    reports: Vec<(String, TemplateInsert)>,
    /// Where the templates are; `track_template::folder` unless a test says otherwise.
    folder: Option<PathBuf>,
}

impl TemplatesState {
    pub(crate) fn folder(&self) -> PathBuf {
        self.folder.clone().unwrap_or_else(track_template::folder)
    }

    /// The templates kept in `folder` instead of the user's.
    #[cfg(test)]
    pub fn set_folder(&mut self, folder: PathBuf) {
        self.folder = Some(folder);
    }

    /// The Save dialog's window, while it is open.
    #[cfg(test)]
    pub fn dialog_window(&self) -> Option<WindowKey> {
        self.dialog.as_ref().map(|(w, ..)| *w)
    }
}

impl ZonusApp {
    /// The saved templates, as the menus list them.
    pub(super) fn template_entries(&self) -> Vec<zonus_app_core::preset_catalog::PresetEntry> {
        let registry = self.fx.panel.registry().to_vec();
        track_template_entries(&self.fx.templates.folder(), Some(&registry), None)
    }

    /// Insert Track from Template's list made again (after a save, a rename, a delete).
    pub(crate) fn refresh_template_menu(&mut self) {
        self.model.template_names = self
            .template_entries()
            .into_iter()
            .map(|e| e.name)
            .collect();
    }

    /// Save Track as Template... and an Insert Track from Template item; false for any other.
    pub(crate) fn template_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if id == commands::SAVE_TRACK_AS_TEMPLATE {
            self.open_save_template(host);
            return true;
        }
        let entries = self.template_entries();
        let Some((index, at_end)) = template_choice(id.0, entries.len()) else {
            return false;
        };
        let entry = &entries[index];
        let tpl =
            track_template::read_file(entry.file.as_deref().unwrap_or(std::path::Path::new("")));
        if tpl.is_void() {
            return true;
        }
        let p = &mut self.session.project;
        // After the selected track, or at the end (C++ `insertTemplateEntry`).
        let (index, parent) = match self.view.selected_track().filter(|_| !at_end) {
            Some(t) => p.insertion_point_after(t).unwrap_or((-1, Uuid::nil())),
            None => (-1, Uuid::nil()),
        };
        let inserted = p.insert_track_template(&tpl, index, parent);
        self.template_inserted(host.ui(), &entry.name, inserted);
        true
    }

    /// Tracks inserted from a template: the engine and the view follow, the first inserted track
    /// is selected (what you work on next), and anything that did not come across is said.
    pub(crate) fn template_inserted(&mut self, ui: &mut Ui, name: &str, inserted: TemplateInsert) {
        if inserted.tracks.is_empty() {
            return;
        }
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        let first = inserted.roots.first().or(inserted.tracks.first()).copied();
        self.view.select_track(first);
        self.refresh_arrangement(ui);
        let n = inserted.tracks.len();
        let tracks = if n == 1 { "track" } else { "tracks" };
        self.status(ui, &format!("Inserted \"{name}\": {n} {tracks}"));
        self.note_template_insert(name, inserted);
    }

    /// An insert to report once the host is at hand, if anything did not come across.
    pub(crate) fn note_template_insert(&mut self, name: &str, inserted: TemplateInsert) {
        if !inserted.notes.is_empty() {
            self.fx.templates.reports.push((name.to_string(), inserted));
        }
    }

    fn open_save_template(&mut self, host: &mut dyn Host) {
        let chosen = tracks_to_save(self.view.selected_tracks(), self.view.selected_track());
        let Some(info) = save_info(&mut self.session.project, &chosen) else {
            return;
        };
        if let Some((win, ..)) = self.fx.templates.dialog.take() {
            host.close_window(win);
        }
        let vocabulary = self.tag_vocabulary();
        let (w, h) = save_preset_view::SIZE;
        let extra = vocabulary.len() as f32 * 30.0 + info.lines.len() as f32 * 20.0;
        let Some(win) = host.open_window(WindowSpec::new(TITLE, Size::new(w, h + extra))) else {
            return;
        };
        let Some(root) = host.ui().root(win) else {
            return;
        };
        let Some(view) =
            SavePresetView::build(host.ui(), root, &info.initial, vocabulary, &info.lines)
        else {
            host.close_window(win);
            return;
        };
        view.set_hint(
            host.ui(),
            save_hint(&self.fx.templates.folder(), &info.initial),
        );
        self.fx.templates.dialog = Some((win, view, chosen));
    }

    /// An action of the Save dialog's.
    pub(crate) fn save_template_action(&mut self, ui: &mut Ui, action: &zonus_ui::Action) -> bool {
        let Some((win, view, chosen)) = &self.fx.templates.dialog else {
            return false;
        };
        if ui.window_of(action.source) != Some(*win) {
            return false;
        }
        let Some(a) = view.on_action(ui, action) else {
            return true;
        };
        let dir = self.fx.templates.folder();
        match a {
            SavePresetAction::Named(name) => view.set_hint(ui, save_hint(&dir, &name)),
            SavePresetAction::Save { name, tags } => {
                let chosen = chosen.clone();
                let tpl = self
                    .session
                    .project
                    .track_template_to_value(&chosen, &name, &tags);
                let file = track_template::file_for(&dir, &name);
                let written = std::fs::create_dir_all(&dir)
                    .map_err(|e| e.to_string())
                    .and_then(|()| track_template::write_file(&file, &tpl));
                match written {
                    Ok(()) => {
                        self.status(ui, &format!("Saved the template \"{name}\""));
                        self.fx.templates.close_dialog = true;
                        self.refresh_template_menu();
                        for (_, v) in &mut self.views {
                            v.refresh(ui, &self.model, &self.ctx);
                        }
                        self.refill_presets();
                        self.show_presets_tab(ui);
                    }
                    Err(e) => {
                        if let Some((_, view, _)) = &self.fx.templates.dialog {
                            view.set_hint(ui, &format!("Not saved: {e}"));
                        }
                    }
                }
            }
            SavePresetAction::Cancel => self.fx.templates.close_dialog = true,
        }
        true
    }

    /// The dialog closed when it is done with, and what an insert did not bring across, said.
    pub(crate) fn open_requested_templates(&mut self, host: &mut dyn Host) {
        if std::mem::take(&mut self.fx.templates.close_dialog)
            && let Some((win, ..)) = self.fx.templates.dialog.take()
        {
            host.close_window(win);
        }
        for (name, inserted) in std::mem::take(&mut self.fx.templates.reports) {
            if let Some((title, text)) = inserted_report(&name, &inserted) {
                self.ask(host, AlertLevel::Warning, &title, &text, &[]);
            }
        }
    }
}
