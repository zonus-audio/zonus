//! The Import Audio dialog (C++ `MainComponent::askImportDestination`): several audio files ask
//! where they go in a window of their own, opening on the destination confirmed last. Import
//! places the files and keeps the choice in `ui.json`; Cancel, Escape and closing the window
//! import nothing and keep nothing. The words and the choices are `zonus-app-core`'s
//! `import_questions`; the widgets are `zonus-app-ui`'s `import_destination_view`.

use std::path::PathBuf;

use zonus_app_core::import_questions as q;
use zonus_app_core::ui_settings::UiSettings;
use zonus_app_ui::import_destination_view::{self, DestinationAction, ImportDestinationView};
use zonus_box::Uuid;
use zonus_ui::{Size, Ui, WindowKey};
use zonus_ui_winit::WindowSpec;

use super::import::Placement;
use super::{Host, ZonusApp};

/// The files waiting for the dialog's answer, and where they would land.
struct Pending {
    audio: Vec<PathBuf>,
    track: Option<Uuid>,
    at: i64,
}

/// The dialog while it is open, and what it was answered.
#[derive(Default)]
pub struct ImportDialogState {
    dialog: Option<(WindowKey, ImportDestinationView, Pending)>,
    /// Import pressed (the index of the option) or Cancel: the window closes, the files go on.
    answered: Option<DestinationAction>,
}

impl ImportDialogState {
    /// The dialog's window, while it is open.
    #[cfg(test)]
    pub fn window(&self) -> Option<WindowKey> {
        self.dialog.as_ref().map(|(w, _, _)| *w)
    }
}

impl ZonusApp {
    /// Asks where `audio` (several files) go, `track` naming the target (`None`: off the tracks).
    pub(crate) fn ask_audio_destination(
        &mut self,
        host: &mut dyn Host,
        audio: Vec<PathBuf>,
        track: Option<Uuid>,
        at: i64,
    ) {
        if let Some((win, _, _)) = self.import_dialog.dialog.take() {
            host.close_window(win);
        }
        let name = track.map(|t| self.session.project.track_name(t));
        let scene = q::audio_destination(
            audio.len(),
            name.as_deref(),
            q::stored_destination(&self.model.settings),
        );
        let (w, h) = import_destination_view::SIZE;
        let Some(win) = host.open_window(WindowSpec::new(&scene.title, Size::new(w, h))) else {
            return;
        };
        let Some(root) = host.ui().root(win) else {
            return;
        };
        match ImportDestinationView::build(host.ui(), root, &scene, &self.model.keymap) {
            Some(view) => {
                self.import_dialog.dialog = Some((win, view, Pending { audio, track, at }));
            }
            None => host.close_window(win),
        }
    }

    /// An action of the dialog: Import or Cancel noted for `open_requested_import`.
    pub(crate) fn import_dialog_action(&mut self, ui: &mut Ui, action: &zonus_ui::Action) -> bool {
        let Some((win, view, _)) = &self.import_dialog.dialog else {
            return false;
        };
        if ui.window_of(action.source) != Some(*win) {
            return false;
        }
        if let Some(a) = view.on_action(action) {
            self.import_dialog.answered = Some(a);
        }
        true
    }

    /// The dialog closed once it is answered; Import keeps the choice and starts the import.
    pub(crate) fn open_requested_import(&mut self, host: &mut dyn Host) {
        let Some(answer) = self.import_dialog.answered.take() else {
            return;
        };
        let Some((win, _, pending)) = self.import_dialog.dialog.take() else {
            return;
        };
        host.close_window(win);
        let DestinationAction::Import(index) = answer else {
            return;
        };
        let dest = q::destination_at(index);
        q::store_destination(&mut self.model.settings, dest);
        if let Some(dir) = &self.model.dir
            && let Err(e) = UiSettings::update_file(dir, |s| q::store_destination(s, dest))
        {
            eprintln!("zonus: the import destination was not saved: {e}");
        }
        let Pending { audio, track, at } = pending;
        self.start_import(host, audio, Placement::Batch { dest, track, at });
    }

    /// The dialog's window was closed: nothing is imported and nothing kept.
    pub(crate) fn import_dialog_close(&mut self, host: &mut dyn Host, window: WindowKey) -> bool {
        let open = (self.import_dialog.dialog.as_ref()).is_some_and(|(w, _, _)| *w == window);
        if open {
            self.import_dialog.dialog = None;
            self.import_dialog.answered = None;
            host.close_window(window);
        }
        open
    }
}
