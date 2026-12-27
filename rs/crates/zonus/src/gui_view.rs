//! The View menu in the app: its toggles carried out and shown, Scroll to Playhead, and the
//! arrangement following the playhead while the transport rolls (Auto-scroll).

use std::time::Instant;

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::playhead_follow;
use zonus_app_core::ui_settings::UiSettings;
use zonus_app_core::view_commands::{self as vc, ViewOutcome};
use zonus_ui::Ui;

use super::ZonusApp;

/// The View toggles whose ticks the menus show.
const TOGGLES: [CommandId; 16] = [
    commands::SNAP_TARGET_GRID,
    commands::SNAP_TARGET_EVENTS,
    commands::SNAP_TARGET_MARKERS,
    commands::SNAP_TARGET_PLAYHEAD,
    commands::TOGGLE_MAGNETIC_SNAP,
    commands::AUTOSCROLL,
    commands::TOGGLE_SNAP,
    commands::SHOW_MARKERS,
    commands::SHOW_AUTOMATION,
    commands::MONO_WAVEFORM,
    commands::GRID_OVER_CLIPS,
    commands::SHOW_GENERATED_WARP,
    commands::TOGGLE_MASTER_LANE,
    commands::WAVEFORM_PLAIN,
    commands::WAVEFORM_COLOURED,
    commands::WAVEFORM_SPECTROGRAM,
];

impl ZonusApp {
    /// The view's keys (snap, the View toggles, the strips' heights) written over `ui.json` as it
    /// is now, so the next start opens the view as it was left.
    pub(crate) fn store_view_settings(&self) {
        let Some(dir) = &self.model.dir else {
            return;
        };
        let mine = self.model.settings.clone();
        if let Err(e) = UiSettings::update_file(dir, |d| vc::take_view_keys(d, &mine)) {
            eprintln!("zonus: the view settings were not saved: {e}");
        }
    }

    /// The mixer's keys written over `ui.json` as it is now, after a choice in its menu, so the
    /// next start opens the mixer as it was left (its skin, sections, meter, the master's side).
    pub(crate) fn store_mixer_settings(&self) {
        let Some(dir) = &self.model.dir else {
            return;
        };
        let mine = self.model.settings.clone();
        let take = zonus_app_core::mixer_menu::take_mixer_keys;
        if let Err(e) = UiSettings::update_file(dir, |d| take(d, &mine)) {
            eprintln!("zonus: the mixer settings were not saved: {e}");
        }
    }

    /// Show Hidden Tracks written to `ui.json` when the arrangement's or the mixer's has just
    /// changed, so the next start shows the hidden tracks as they were left.
    pub(crate) fn store_hidden_tracks(&mut self) {
        if vc::take_hidden_from_view(&mut self.model.settings, &self.view) {
            self.store_view_settings();
        }
    }

    /// The click's on/off and the count-in written to `ui.json`, so they come back as they were
    /// left (C++ `toggleMetronome`, `cycleCountIn`: "the setting is the truth and the engine
    /// follows it"). The on/off is the engine's, which the command has just set.
    pub(crate) fn store_metronome_settings(&mut self) {
        self.model.settings.metronome_enabled = self.audio.handle.metronome_settings().is_enabled();
        let Some(dir) = &self.model.dir else {
            return;
        };
        let (on, bars) = (
            self.model.settings.metronome_enabled,
            self.model.settings.metronome_count_in_bars,
        );
        if let Err(e) = UiSettings::update_file(dir, |d| {
            d.metronome_enabled = on;
            d.metronome_count_in_bars = bars;
        }) {
            eprintln!("zonus: the metronome settings were not saved: {e}");
        }
    }

    /// The dock layout written to `ui.json` when it changed: the windows, their panels and where
    /// they are, as the next start finds them -- without the panels opened on a track or a
    /// device, whose ids mean nothing on the next run (`FxTrackPanels::layout_for_saving`).
    pub(crate) fn store_dock_layout(&mut self) {
        let now = zonus_app_core::workspaces::snapshot(&self.model);
        let text =
            |v: &zonus_box::Value| zonus_box::json::to_string(v, zonus_box::json::Spacing::Compact);
        if text(&now) == text(&self.model.settings.dock_layout) {
            return;
        }
        self.model.settings.dock_layout = now.clone();
        let Some(dir) = &self.model.dir else {
            return;
        };
        if let Err(e) = UiSettings::update_file(dir, |d| d.dock_layout = now) {
            eprintln!("zonus: the dock layout was not saved: {e}");
        }
    }

    /// A View command; false for any other.
    pub(crate) fn view_command(&mut self, ui: &mut Ui, id: CommandId) -> bool {
        if id == commands::WAVEFORM_COLOURS {
            self.open_project_colours(ui);
            return true;
        }
        if id == commands::SCROLL_TO_PLAYHEAD {
            let px = self
                .arrangement
                .x_of_seconds(&self.view, self.playhead_seconds());
            playhead_follow::scroll_to_playhead(&mut self.arrangement, &self.view, px);
            self.follow = Default::default();
            self.show_arrangement(ui);
            return true;
        }
        let Some(outcome) = vc::perform(
            id,
            &mut self.model.settings,
            &mut self.view,
            &mut self.session.project,
        ) else {
            return false;
        };
        self.store_view_settings();
        if id == commands::CYCLE_SNAP_RESOLUTION {
            // Its name says the resolution: the menus and toolbars that show it, again.
            self.ctx.snap_grid = self.view.snap_grid();
            for (_, v) in &mut self.views {
                v.refresh(ui, &self.model, &self.ctx);
            }
        }
        match outcome {
            ViewOutcome::Arrangement => self.refresh_arrangement(ui),
            ViewOutcome::Strips => {
                let shown = self.model.settings.marker_lane_visible;
                if let Some(panel) = self.main_arrangement() {
                    panel.set_markers_shown(ui, shown);
                }
                self.refresh_arrangement(ui);
            }
            ViewOutcome::Tick => {}
            ViewOutcome::Waveforms => {
                self.arrangement.request_spectral_all(&self.session.project);
                self.refresh_arrangement(ui);
            }
        }
        true
    }

    /// The View toggles' ticks as they are now.
    pub(crate) fn view_ticks(&self) -> Vec<(CommandId, bool)> {
        TOGGLES
            .iter()
            .filter_map(|&id| {
                vc::ticked(id, &self.model.settings, &self.view, &self.session.project)
                    .map(|on| (id, on))
            })
            .collect()
    }

    /// While the transport rolls with Auto-scroll on, the view follows the playhead (smooth, or a
    /// page at a time as `ui.json`'s `autoscrollMode` says).
    pub(crate) fn follow_playhead(&mut self, ui: &mut Ui, now: Instant) {
        if !self.model.settings.autoscroll || !self.audio.transport().is_playing() {
            self.follow = Default::default();
            return;
        }
        let px = self
            .arrangement
            .x_of_seconds(&self.view, self.playhead_seconds());
        let before = self.arrangement.scroll_x;
        let page = self.model.settings.autoscroll_mode == 1;
        self.follow
            .step(&mut self.arrangement, &self.view, px, page, now);
        if self.arrangement.scroll_x != before {
            self.show_arrangement(ui);
        }
    }

    pub(super) fn suspend_playhead_follow(&mut self) {
        if self.model.settings.autoscroll && self.audio.transport().is_playing() {
            let px = self
                .arrangement
                .x_of_seconds(&self.view, self.playhead_seconds());
            let page = self.model.settings.autoscroll_mode == 1;
            self.follow.suspend_for_scroll(&self.arrangement, px, page);
        }
    }
}
