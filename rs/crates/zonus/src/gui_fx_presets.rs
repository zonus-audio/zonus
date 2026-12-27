//! The FX panel's Preset button (C++ `FxChainPanelPresets`), wired: its menu of the user's chains
//! and Save / Export / Import, the Save Chain dialog in a window of its own, and the file dialogs.
//! What the menu means is `zonus-app-core`'s `chain_presets`; the windows and dialogs need the
//! host, so a pick is carried out after the batch of actions (`open_requested_chain_preset`).

use std::path::PathBuf;

use zonus_app_core::chain_presets::{
    ChainPick, apply_chain_file, chain_files, chain_menu, chain_pick, save_hint, write_chain,
};
use zonus_app_core::preset_catalog::{TagGroup, merge_vocabularies};
use zonus_app_ui::fx_panel::FxAction;
use zonus_app_ui::save_preset_view::{self, SavePresetAction, SavePresetView};
use zonus_box::Uuid;
use zonus_model::fx_preset;
use zonus_ui::{Size, Ui, WindowKey};
use zonus_ui_winit::{FileDialog, WindowSpec};

use super::super::{Host, ZonusApp};
use super::FxTarget;

/// The Preset menu's state and the Save Chain dialog.
#[derive(Default)]
pub struct ChainPresetsState {
    /// The chains the open menu lists, for its picks.
    files: Vec<(PathBuf, String)>,
    /// A pick to carry out where the host is at hand, on this track.
    requested: Option<(Uuid, ChainPick)>,
    /// The Save Chain dialog: its window, its widgets, the track whose chain it saves.
    dialog: Option<(WindowKey, SavePresetView, Uuid)>,
    /// The dialog is done with: closed after the batch.
    close_dialog: bool,
    /// Where the user's chains are; `fx_preset::presets_dir` unless a test says otherwise.
    folder: Option<PathBuf>,
}

impl ChainPresetsState {
    pub(crate) fn folder(&self) -> PathBuf {
        self.folder.clone().unwrap_or_else(fx_preset::presets_dir)
    }

    /// The chains kept in `folder` instead of the user's.
    #[cfg(test)]
    pub fn set_folder(&mut self, folder: PathBuf) {
        self.folder = Some(folder);
    }

    /// The Save Chain dialog's window, while it is open.
    #[cfg(test)]
    pub fn dialog_window(&self) -> Option<WindowKey> {
        self.dialog.as_ref().map(|(w, _, _)| *w)
    }

    /// The tag groups the open Save Chain dialog offers.
    #[cfg(test)]
    pub fn dialog_tag_groups(&self, ui: &mut Ui) -> Vec<TagGroup> {
        self.dialog
            .as_ref()
            .map(|(_, view, _)| view.tag_groups(ui))
            .unwrap_or_default()
    }
}

const TITLE: &str = "Save Chain";

impl ZonusApp {
    /// The Preset button's press (its menu) and its menu's item.
    pub(crate) fn chain_preset_action(&mut self, ui: &mut Ui, target: FxTarget, a: FxAction) {
        let Some(track) = self.panel_model(target).map(|p| p.track()) else {
            return;
        };
        if track.is_nil() {
            return;
        }
        match a {
            FxAction::PresetMenu => {
                self.fx.presets.files = chain_files(&self.fx.presets.folder());
                let rows = chain_menu(&self.fx.presets.files);
                if let Some(view) = self.panel_view(target) {
                    view.show_preset_menu(ui, &rows);
                }
            }
            FxAction::PresetPick(id) => {
                if let Some(pick) = chain_pick(id, &self.fx.presets.files) {
                    self.fx.presets.requested = Some((track, pick));
                }
            }
            _ => {}
        }
    }

    /// The pick of the Preset menu, carried out; the dialog closed when it is done with.
    pub(crate) fn open_requested_chain_preset(&mut self, host: &mut dyn Host) {
        if std::mem::take(&mut self.fx.presets.close_dialog)
            && let Some((win, _, _)) = self.fx.presets.dialog.take()
        {
            host.close_window(win);
        }
        let Some((track, pick)) = self.fx.presets.requested.take() else {
            return;
        };
        let name = self.session.project.track_name(track);
        let filter = |d: FileDialog| d.filter("FX chains", &[fx_preset::FILE_EXTENSION]);
        match pick {
            ChainPick::Apply(file) => self.apply_chain(host.ui(), track, &file),
            ChainPick::Save => self.open_save_chain(host, track, &name),
            ChainPick::Export => {
                let Some(win) = self.main_window() else {
                    return;
                };
                let documents = dirs_documents();
                let dialog = filter(
                    FileDialog::new()
                        .title("Export FX chain")
                        .directory(documents)
                        .file_name(format!("{name}{}", fx_preset::FILE_EXTENSION)),
                );
                if let Some(file) = host.save_file(win, &dialog) {
                    let file =
                        file.with_extension(fx_preset::FILE_EXTENSION.trim_start_matches('.'));
                    let stem = file
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or(name);
                    let said =
                        match write_chain(&mut self.session.project, track, &file, &stem, &[]) {
                            Ok(()) => format!("Exported the chain to {}", file.display()),
                            Err(e) => format!("The chain was not exported: {e}"),
                        };
                    self.status(host.ui(), &said);
                }
            }
            ChainPick::Import => {
                let Some(win) = self.main_window() else {
                    return;
                };
                let dialog = filter(
                    FileDialog::new()
                        .title("Import FX chain")
                        .directory(self.fx.presets.folder()),
                );
                if let Some(file) = host.pick_files(win, &dialog).into_iter().next() {
                    self.apply_chain(host.ui(), track, &file);
                }
            }
        }
    }

    fn apply_chain(&mut self, ui: &mut Ui, track: Uuid, file: &std::path::Path) {
        if apply_chain_file(&mut self.session.project, track, file) {
            self.fx_edited(ui);
        }
    }

    /// The Save Chain dialog for `track`, named after it, offering the devices' tag vocabulary.
    fn open_save_chain(&mut self, host: &mut dyn Host, track: Uuid, name: &str) {
        if let Some((win, _, _)) = self.fx.presets.dialog.take() {
            host.close_window(win);
        }
        let vocabulary = self.tag_vocabulary();
        let (w, h) = save_preset_view::SIZE;
        let rows = vocabulary.len() as f32;
        let Some(win) = host.open_window(WindowSpec::new(TITLE, Size::new(w, h + rows * 30.0)))
        else {
            return;
        };
        let Some(root) = host.ui().root(win) else {
            return;
        };
        let Some(view) = SavePresetView::build(host.ui(), root, name, vocabulary, &[]) else {
            host.close_window(win);
            return;
        };
        view.set_hint(host.ui(), save_hint(&self.fx.presets.folder(), name));
        self.fx.presets.dialog = Some((win, view, track));
    }

    /// The tag vocabulary, as the loaded device libraries answer it (C++ `fillCatalog` asks the
    /// library, no instance): the Rust bundle's groups first, the C++ bundle adding what it has more.
    pub(crate) fn tag_vocabulary(&self) -> Vec<TagGroup> {
        merge_vocabularies(self.audio.devices.iter().map(|(_, l)| l.tag_vocabulary()))
    }

    /// An action of the Save Chain dialog's.
    pub(crate) fn save_chain_action(&mut self, ui: &mut Ui, action: &zonus_ui::Action) -> bool {
        let Some((win, view, track)) = &self.fx.presets.dialog else {
            return false;
        };
        if ui.window_of(action.source) != Some(*win) {
            return false;
        }
        let track = *track;
        let Some(a) = view.on_action(ui, action) else {
            return true;
        };
        let dir = self.fx.presets.folder();
        match a {
            SavePresetAction::Named(name) => view.set_hint(ui, save_hint(&dir, &name)),
            SavePresetAction::Save { name, tags } => {
                let file = fx_preset::file_for(&dir, &name);
                match write_chain(&mut self.session.project, track, &file, &name, &tags) {
                    Ok(()) => {
                        self.status(ui, &format!("Saved the chain \"{name}\""));
                        self.fx.presets.close_dialog = true;
                        self.refill_presets();
                        self.show_presets_tab(ui);
                    }
                    Err(e) => view.set_hint(ui, &format!("Not saved: {e}")),
                }
            }
            SavePresetAction::Cancel => self.fx.presets.close_dialog = true,
        }
        true
    }
}

/// The user's documents folder, where C++ proposed an export; the home folder without one.
fn dirs_documents() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let docs = home.join("Documents");
    if docs.is_dir() { docs } else { home }
}
