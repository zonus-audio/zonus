//! The header column's menus (C++ `TrackHeaderColumn::showTrackMenu`, `showAutomationLaneMenu`):
//! a right-click on a track's header opens the track's, a click either way on an envelope's header
//! block opens the envelope's; the choice is made by `header_menu` and the arrangement (and, when
//! the tracks change, the engine) follow it.

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::header_menu::{self as hm, MenuOutcome};
use zonus_app_core::menu_rows::{MenuRow, item, ticked};
use zonus_app_core::shell_model::ContextScope;
use zonus_app_core::track_commands::{self, TrackOutcome};
use zonus_app_core::track_slots::Slot;
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;

/// What the open header menu is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeaderMenuTarget {
    Track(Uuid),
    Envelope(Uuid),
    /// Below the last lane: its items are commands.
    TrackList,
    /// A track's IN, OUT or VCA pad.
    Routing(Uuid),
}

impl ZonusApp {
    /// `track`'s devices in chain order for the Envelopes submenu: named as the FX panel names
    /// them, their parameters as the running instance declares them (C++
    /// `getAutomatableParameters`) -- automatable and shown ones; a device not running, its mix.
    pub(crate) fn device_envelopes(&mut self, track: Uuid) -> Vec<hm::DeviceEnvelopes> {
        let p = &self.session.project;
        let registry = self.fx.panel.registry().to_vec();
        let mut set = self.audio.handle.devices_mut();
        p.chain_order(track)
            .into_iter()
            .map(|device| {
                let params = (set.as_mut())
                    .and_then(|s| s.get_mut(device))
                    .map(|d| {
                        (d.params().iter())
                            .filter(|i| i.flags.automatable && !i.flags.hidden && !i.flags.bypass)
                            .map(|i| (i.key.clone(), i.name.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                hm::DeviceEnvelopes {
                    device,
                    name: zonus_app_core::fx_chain_scene::device_name(p, device, &registry),
                    params,
                }
            })
            .collect()
    }

    /// `rows` with the user's command section for `scope` at their end (C++
    /// `appendCommandSection`); a chosen command runs as from the menu bar.
    pub(crate) fn with_section(&self, mut rows: Vec<MenuRow>, scope: ContextScope) -> Vec<MenuRow> {
        let (ticked, enabled) = (self.ticked(), self.enabled());
        rows.extend((self.model).context_section_with(scope, &self.ctx, &ticked, &enabled));
        rows
    }

    /// The header column's menu opened at its point (x, y).
    fn remember_header_menu(&mut self, ui: &Ui, x: f32, y: f32) {
        if let Some(headers) = self.main_arrangement().map(|p| p.headers) {
            self.remember_menu_at(ui, headers, x, y);
        }
    }

    /// A press (either button) on an envelope's header block opens its menu. False elsewhere.
    pub(crate) fn envelope_block_press(&mut self, ui: &mut Ui, x: f32, y: f32) -> bool {
        let Some(band) = self.arrangement.envelope_band_at(&self.view, y) else {
            return false;
        };
        let rows = hm::envelope_menu(&self.session.project, band.lane);
        self.header_menu_target = Some(HeaderMenuTarget::Envelope(band.lane));
        self.remember_header_menu(ui, x, y);
        if let Some(panel) = self.main_arrangement() {
            panel.show_headers_menu(ui, &rows, x, y);
        }
        true
    }

    /// A right-click in the header column: an envelope block's menu, else the track's, which the
    /// click selects first unless it is part of the selection.
    pub(crate) fn header_context(&mut self, ui: &mut Ui, x: f32, y: f32) {
        if self.envelope_block_press(ui, x, y) {
            return;
        }
        let Some(lane) = self.arrangement.lane_at(y).copied() else {
            return self.track_list_menu(ui, x, y);
        };
        let id = self.arrangement.rows.tracks[lane.index].id;
        // Right-click S: solo-safe.
        if let Some((sid, Slot::Solo, _)) = self.arrangement.slot_at(x, y)
            && sid == id
        {
            let safe = self.arrangement.rows.tracks[lane.index].state.solo_safe;
            self.session.project.set_track_solo_safe(id, !safe);
            return self.after_track_edit(ui);
        }
        // Right-click FX: always live, as S takes solo-safe (the master keeps its menu).
        if let Some((sid, Slot::Fx, _)) = self.arrangement.slot_at(x, y)
            && sid == id
        {
            let live = self.arrangement.rows.tracks[lane.index].state.always_live;
            if zonus_app_core::track_commands::toggle_always_live(
                &mut self.session.project,
                id,
                live,
            ) {
                return self.after_track_edit(ui);
            }
        }
        if !self.view.is_track_selected(id) {
            self.view.select_track(Some(id));
            self.show_arrangement(ui);
        }
        let devices = self.device_envelopes(id);
        let mut rows = self.header_value_rows(x, y);
        rows.extend(hm::track_menu(
            &self.session.project,
            &self.view,
            &self.arrangement.rows,
            id,
            &devices,
        ));
        let rows = self.with_section(rows, ContextScope::Track);
        self.header_menu_target = Some(HeaderMenuTarget::Track(id));
        self.remember_header_menu(ui, x, y);
        if let Some(panel) = self.main_arrangement() {
            panel.show_headers_menu(ui, &rows, x, y);
        }
    }

    /// Below the last lane, where there is no track to ask about: the track list's own menu (C++
    /// `showTrackListMenu`). Its items are the commands themselves.
    fn track_list_menu(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let name = |id: CommandId| {
            self.model
                .command_name(id, &self.ctx)
                .map(|n| n.0)
                .unwrap_or_default()
        };
        let shown = self.session.project.is_master_lane_shown();
        let mut rows = vec![
            item(commands::ADD_TRACK.0, &name(commands::ADD_TRACK)),
            item(commands::ADD_VCA_TRACK.0, &name(commands::ADD_VCA_TRACK)),
            item(
                commands::ADD_CLICK_TRACK.0,
                &name(commands::ADD_CLICK_TRACK),
            ),
        ];
        // Below the last lane, so a template goes at the end; only when there is one to insert.
        if !self.model.template_names.is_empty() {
            rows.extend(zonus_app_core::track_template_commands::template_rows(
                &self.model.template_names,
                true,
            ));
        }
        rows.extend([
            MenuRow::Separator,
            ticked(
                commands::TOGGLE_MASTER_LANE.0,
                &name(commands::TOGGLE_MASTER_LANE),
                shown,
            ),
        ]);
        self.header_menu_target = Some(HeaderMenuTarget::TrackList);
        if let Some(panel) = self.main_arrangement() {
            panel.show_headers_menu(ui, &rows, x, y);
        }
    }

    /// A press on the add-track button: a track, as Add Track makes it. False off the button.
    pub(crate) fn add_button_press(&mut self, ui: &mut Ui, x: f32, y: f32) -> bool {
        if !self.arrangement.on_add_button(x, y) {
            return false;
        }
        self.track_command(ui, commands::ADD_TRACK);
        true
    }

    /// An item of the header column's open menu.
    pub(crate) fn header_menu(&mut self, ui: &mut Ui, id: u32) {
        let Some(target) = self.header_menu_target.take() else {
            return;
        };
        match target {
            // Its items are commands, which the shell carries out (`ZonusApp::actions`).
            HeaderMenuTarget::TrackList => {}
            HeaderMenuTarget::Routing(track) => self.routing_choice(ui, track, id),
            HeaderMenuTarget::Envelope(lane) if id == hm::LANE_COLOUR_CUSTOM => {
                self.open_colour(ui, zonus_app_core::colour_pick::ColourTarget::Lane(lane));
            }
            HeaderMenuTarget::Track(track) if id == hm::COLOUR_CUSTOM => {
                self.open_colour(ui, zonus_app_core::colour_pick::ColourTarget::Track(track));
            }
            HeaderMenuTarget::Track(track) if id == hm::SET_VOLUME => {
                self.open_header_value(ui, track, Slot::GainValue);
            }
            HeaderMenuTarget::Track(track) if id == hm::SET_PAN => {
                self.open_header_value(ui, track, Slot::PanValue);
            }
            HeaderMenuTarget::Envelope(lane) => {
                let before = self.session.project.graph().history_mark();
                if hm::perform_envelope(&mut self.session.project, lane, id) {
                    self.after_automation_edit(ui, Some(before));
                }
            }
            HeaderMenuTarget::Track(track) => {
                let rows = self.arrangement.rows.clone();
                let devices = self.device_envelopes(track);
                let p = &mut self.session.project;
                match hm::perform_track(p, &self.view, &rows, track, id, &devices) {
                    MenuOutcome::Rename => self.open_track_name(ui, track),
                    MenuOutcome::Edited => {
                        // Tracks came, went or moved: the engine builds them again.
                        if let Err(e) = self.adopt_engine() {
                            eprintln!("zonus: {e}");
                        }
                        self.refresh_arrangement(ui);
                    }
                    MenuOutcome::Colours(target) => self.open_waveform_colours(ui, target),
                    MenuOutcome::Routing { input } => self.routing_menu_here(ui, track, input),
                    MenuOutcome::AskWidth(tracks) => {
                        // Where the menu was opened, as the colours editor is placed.
                        if let Some((at, r)) = self.menu_anchor {
                            self.ask_tracks_width(ui, at, r, tracks);
                        }
                    }
                    MenuOutcome::Nothing => {}
                }
            }
        }
    }

    /// What ticks beside the command surfaces' toggles and is not the view's or the transport's
    /// (C++ `getCommandInfo`'s `setTicked`): the selected track's switches, the monitor's Mono
    /// and Dim, and Record Macro while a macro is being recorded.
    pub(crate) fn state_ticks(&self) -> Vec<(CommandId, bool)> {
        let p = &self.session.project;
        let mut ticks = track_commands::ticks(p, self.view.selected_track());
        let live = self.audio.handle.live();
        ticks.push((commands::TOGGLE_MONO_MONITOR, live.is_mono()));
        ticks.push((commands::TOGGLE_DIM_MONITOR, live.is_dim()));
        ticks.push((commands::RECORD_MACRO, self.macro_recorder.is_recording()));
        ticks
    }

    /// A track command (`track_commands`), or the monitor's Mono and Dim (C++ `perform`'s
    /// `toggleMonoMonitor`, `toggleDimMonitor`: the engine's, nothing in the document); false for
    /// any other command.
    pub(crate) fn track_command(&mut self, ui: &mut Ui, id: CommandId) -> bool {
        if id == commands::TOGGLE_MONO_MONITOR || id == commands::TOGGLE_DIM_MONITOR {
            let live = self.audio.handle.live();
            if id == commands::TOGGLE_MONO_MONITOR {
                live.set_mono(!live.is_mono());
            } else {
                live.set_dim(!live.is_dim());
            }
            // The mixer's Mono and Dim buttons follow.
            self.refresh_mixer(ui);
            return true;
        }
        let rows = self.arrangement.rows.clone();
        let p = &mut self.session.project;
        let Some(outcome) = track_commands::perform(id, p, &mut self.view, &rows) else {
            return false;
        };
        self.apply_track_command_outcome(ui, outcome);
        true
    }

    pub(super) fn apply_track_command_outcome(&mut self, ui: &mut Ui, outcome: TrackOutcome) {
        match outcome {
            TrackOutcome::Structure => {
                if let Err(e) = self.adopt_engine() {
                    eprintln!("zonus: {e}");
                }
                self.refresh_arrangement(ui);
            }
            TrackOutcome::Params => self.after_track_edit(ui),
            TrackOutcome::Rename(t) => self.open_track_name(ui, t),
            TrackOutcome::View => self.refresh_arrangement(ui),
            TrackOutcome::Refused(why) => self.status(ui, &why),
            TrackOutcome::Nothing => {}
        }
    }
}
