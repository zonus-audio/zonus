//! Settings > Appearance's UI scale, Settings > Playback and Settings > Editing (lane I, P6 step 9;
//! C++ `AppearanceTab`, `PlaybackTab`, `EditingTab`). An edit goes into the shell model's settings
//! and over `ui.json` as it is now, then takes effect: the UI scale on every window at once, the
//! stop's playhead on the transport, the read-ahead on the next project opened; the rest is read
//! where it is used (auto-scroll, a split's selection, recording into a comp).

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::general_settings::{
    SettingEdit, apply, editing_edit, editing_rows, nearest_ui_scale, playback_edit, playback_rows,
    post_stop, sanitize_ui_scale,
};
use zonus_app_core::ui_settings::UiSettings;
use zonus_app_ui::settings_rows_view::RowAction;

use crate::gui::{Host, ZonusApp};

impl ZonusApp {
    /// The UI scale's preset as `ui.json` has it.
    pub(crate) fn ui_scale_preset(&self) -> usize {
        nearest_ui_scale(self.model.settings.ui_scale)
    }

    pub(crate) fn playback_shown(&self) -> Vec<zonus_app_core::general_settings::Row> {
        playback_rows(&self.model.settings)
    }

    pub(crate) fn editing_shown(&self) -> Vec<zonus_app_core::general_settings::Row> {
        editing_rows(&self.model.settings)
    }

    /// At start: the UI scale and the stop's playhead as `ui.json` has them (C++ applies both as
    /// the main window opens).
    pub(crate) fn start_general_settings(&mut self, host: &mut dyn Host) {
        // The user's imported icons, for every icon drawn from now on.
        let icons = self
            .model
            .dir
            .as_deref()
            .map(zonus_app_core::external_icons::folder);
        zonus_app_ui::icons::set_external_folder(icons);
        let scale = sanitize_ui_scale(self.model.settings.ui_scale);
        host.ui().set_ui_scale(scale as f32);
        let mode = self.model.settings.post_stop_mode;
        self.audio.transport().set_post_stop(post_stop(mode));
        // The saved choice, before the first block (C++ `MainComponent`'s constructor).
        let tails = self.model.settings.fx_tails_after_stop;
        self.audio.handle.settings().set_fx_tails(tails);
    }

    /// Let FX Tails Ring After Stop (C++ `toggleFxTailsAfterStop`); false for any other command.
    pub(crate) fn general_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if id != commands::TOGGLE_FX_TAILS_AFTER_STOP {
            return false;
        }
        let on = !self.model.settings.fx_tails_after_stop;
        self.general_edit(host, SettingEdit::FxTails(on));
        true
    }

    pub(crate) fn playback_action(&mut self, host: &mut dyn Host, RowAction(row, v): RowAction) {
        if let Some(e) = playback_edit(row, v) {
            self.general_edit(host, e);
        }
    }

    pub(crate) fn editing_action(&mut self, host: &mut dyn Host, RowAction(row, v): RowAction) {
        if let Some(e) = editing_edit(row, v) {
            self.general_edit(host, e);
        }
    }

    /// `edit` stored and carried out.
    pub(crate) fn general_edit(&mut self, host: &mut dyn Host, edit: SettingEdit) {
        if !apply(&mut self.model.settings, &edit) {
            return;
        }
        if let Some(dir) = &self.model.dir
            && let Err(e) = UiSettings::update_file(dir, |d| {
                apply(d, &edit);
            })
        {
            eprintln!("zonus: the settings were not saved: {e}");
        }
        let s = &self.model.settings;
        match edit {
            SettingEdit::UiScale(_) => host.ui().set_ui_scale(s.ui_scale as f32),
            SettingEdit::PostStop(_) => self
                .audio
                .transport()
                .set_post_stop(post_stop(s.post_stop_mode)),
            SettingEdit::FxTails(on) => {
                self.audio.handle.settings().set_fx_tails(on);
                // Off while stopped silences the tail ringing now, not at the next stop: the
                // setting would look broken on the tail being heard (C++ does the same).
                if !on
                    && !self.audio.transport().is_playing()
                    && let Err(e) = self.audio.handle.panic()
                {
                    eprintln!("zonus: panic: {e}");
                }
            }
            SettingEdit::ReadAhead(_) => {
                let ms = s.stream_read_ahead_ms;
                self.audio.stream_media(ms);
                // The number held to its range and step, and what it now costs.
                let rows = self.playback_shown();
                if let Some(v) = self.settings_ui.view_mut() {
                    v.playback.show(host.ui(), &rows);
                }
            }
            _ => {}
        }
    }
}
