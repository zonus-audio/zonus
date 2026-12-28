//! The status bar in the app (C++ `StatusBar` and `MainComponentMacros`' recorder): what it reads
//! from the selection, the device and the background work, a report that expires, and Record Macro,
//! whose count it shows while the commands are recorded.

use std::time::Instant;

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::macros_page::MacrosPage;
use zonus_app_core::status_bar::{Readouts, StatusScene, work};
use zonus_ui::Ui;

use super::{Host, ZonusApp};

impl ZonusApp {
    /// A report on the status bar, kept a few seconds.
    pub(crate) fn status(&mut self, ui: &mut Ui, text: &str) {
        self.status_bar.show_message(text, Instant::now());
        self.show_status(ui);
    }

    /// What the bar says at `now`.
    pub(crate) fn status_scene(&self, now: Instant) -> StatusScene {
        let p = &self.session.project;
        let config = self.audio.config.as_ref();
        let readouts = Readouts {
            track: (self.view.selected_track())
                .filter(|t| p.track_box(*t).is_some())
                .map(|t| p.track_name(t)),
            unheard: self.audio.is_unheard(),
            rate: config.map(|c| f64::from(c.sample_rate)),
            buffer: config.map(|c| c.max_frames),
            // Measured while a device runs the engine (lane A2's `cpu_load`).
            cpu: self
                .audio
                .is_running()
                .then(|| self.audio.handle.cpu_load()),
        };
        let library = self.arrangement.spectral.library();
        let work = work(
            self.audio.handle.stretches_pending(),
            Some(self.audio.handle.stretch_progress()),
            library.map_or(0, |l| l.pending_count()),
            library.is_some_and(|l| l.is_paused()),
            library.map_or(0.0, |l| l.current_fraction()),
        );
        let recording =
            (self.macro_recorder.is_recording()).then(|| self.macro_recorder.num_steps());
        self.status_bar
            .scene(now, &readouts, recording, self.agent_status(now), work)
    }

    /// The bar as it reads now; repainted only where it changed.
    pub(crate) fn show_status(&self, ui: &mut Ui) {
        let scene = self.status_scene(Instant::now());
        for (_, v) in &self.views {
            v.set_status(ui, &scene);
        }
    }

    /// A command reached the app: recorded while a macro is being recorded (C++
    /// `MacroRecorder::applicationCommandInvoked`); a macro's own steps are not.
    pub(crate) fn record_invoked(&mut self, id: CommandId) {
        self.macro_recorder.on_invoked(id, true);
    }

    /// Record Macro: starts, or stops and keeps what was recorded as a new macro, shown on the
    /// Settings window's Macros tab to be named (C++ `toggleMacroRecording`). False for any other
    /// command.
    pub(crate) fn record_macro_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if id != commands::RECORD_MACRO {
            return false;
        }
        if !self.macro_recorder.is_recording() {
            self.macro_recorder.start();
            self.show_status(host.ui());
            return true;
        }
        let steps = self.macro_recorder.stop();
        if steps.is_empty() {
            self.status(
                host.ui(),
                "Nothing was recorded: only commands are -- a menu item, a shortcut, a toolbar button",
            );
            return true;
        }
        let mut set = self.model.macros.clone();
        let name = set.unique_name("Macro");
        // Cannot be refused: the macro is new, so nothing it was given can already run it.
        let Some(made) = set.add(&name).filter(|m| set.set_steps(*m, steps)) else {
            self.show_status(host.ui());
            return true;
        };
        self.store_macros(set);
        self.settings_ui.macros.page = Some(MacrosPage::new(&self.model.macros, Some(made)));
        self.open_macros_settings(host);
        self.show_macros_page(host.ui());
        self.show_status(host.ui());
        true
    }
}

impl ZonusApp {
    /// The toolbar's drawn controls (C++ `MainComponentToolbarWidgets`): the beat indicator from
    /// the beat the click's pulse walk published, and the IN and OUT meters from the metering.
    pub(crate) fn show_toolbar_widgets(&self, ui: &mut Ui) {
        let click = self.audio.handle.metronome_settings();
        let cells = zonus_app_core::beat_indicator::beat_indicator_cells(
            &click.last_beat(),
            self.audio.transport().is_playing(),
            &click.current_patterns().unwrap_or_default(),
        );
        let pair =
            |lv: &zonus_app_core::metering_state::ChannelLevels| [lv.ch[0].bar, lv.ch[1].bar];
        let (input, output) = (pair(self.metering.input()), pair(self.metering.output()));
        for (_, v) in &self.views {
            v.set_beat(ui, &cells);
            v.set_meters(ui, input, output);
        }
    }
}
