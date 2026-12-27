//! The app's two dispatchers: `command` (a menu, toolbar or key command, handed to the part that
//! owns it) and `actions` (the widgets' actions, turned into the shell view's events and each event
//! handed on). Moved out of `gui.rs` to keep it under the file-size limit; no logic lives only here.

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::shell_model::panel_for_command;
use zonus_app_core::transport_commands as tc;
use zonus_app_ui::arrangement::{ArrangementAction, ArrangementEvent};
use zonus_app_ui::shell_view::ShellEvent;
use zonus_ui::Action;

use super::{Host, ZonusApp, header_menus};

impl ZonusApp {
    pub(super) fn after_history_edit(&mut self, host: &mut dyn Host) {
        // Match freeze files to the restored flags before rebuilding the engine.
        self.reconcile_freezes();
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        self.audio.handle.apply_live_params(&self.session.project);
        self.refresh_arrangement(host.ui());
        self.show_title(host);
    }

    /// A command from a menu, a toolbar or a key. The View commands show and hide their panels;
    /// the rest come with the steps that port what they act on.
    pub(crate) fn command(&mut self, host: &mut dyn Host, id: CommandId) {
        if !self.command_enabled(id) {
            return; // greyed in the menus: it cannot run now (lane I's `command_state`)
        }
        let name = self
            .model
            .command_name(id, &self.ctx)
            .map(|n| n.0)
            .unwrap_or_default();
        self.record_invoked(id);
        if self.record_macro_command(host, id) {
            return;
        }
        if self.macros_command(host, id) || self.browse_presets_command(host, id) {
            self.status(host.ui(), &name);
            return;
        }
        if let Some(panel) = panel_for_command(id) {
            if self.model.layout.toggle_panel_shown(panel) {
                self.sync_windows(host);
            }
            self.status(host.ui(), &name);
            return;
        }
        if self.project_command(host, id)
            || self.zoom_command(host, id)
            || self.help_command(host, id)
            || self.toolbar_toggle_command(host, id)
        {
            return;
        }
        if self.settings_windows_command(host, id) {
            return;
        }
        if id == commands::ADD_MIDI_CLIP {
            self.add_midi_clip(host);
            return;
        }
        if self.cursor_command(host.ui(), id) {
            return;
        }
        if id == commands::ADD_CLICK_TRACK {
            self.add_click_track(host);
            return;
        }
        if id == commands::FILL_CLIP_WITH_CLICK {
            self.fill_with_click(host.ui());
            return;
        }
        if self.midi_file_command(host, id)
            || self.roll_command(host.ui(), id)
            || self.plugin_command(host, id)
            || self.clip_audio_command(host.ui(), id)
            || self.freeze_command(host, id)
            || self.export_command(host, id)
            || self.template_command(host, id)
            || self.fx_block_command(host.ui(), id)
        {
            return;
        }
        if self.time_pitch_command(host, id) {
            return;
        }
        if self.track_command(host.ui(), id) {
            self.show_title(host);
            self.status(host.ui(), &name);
            return;
        }
        if self.view_command(host.ui(), id) {
            self.status(host.ui(), &name);
            return;
        }
        if self.comp_command(host.ui(), id) {
            self.show_title(host);
            self.status(host.ui(), &name);
            return;
        }
        if self.clip_command(host.ui(), id) {
            self.show_title(host);
            self.status(host.ui(), &name);
            return;
        }
        if id == commands::UNDO || id == commands::REDO {
            let before = self.session.project.graph().history_mark();
            if id == commands::UNDO {
                self.session.project.undo();
            } else {
                self.session.project.redo();
            }
            self.agent_history_moved(before);
            self.after_history_edit(host);
            self.status(host.ui(), &name);
            return;
        }
        if self.record_command(host, id) {
            self.refresh_readouts(host.ui());
            return;
        }
        let t = self.audio.transport().clone();
        let click = self.audio.handle.metronome_settings().clone();
        // What the playhead will read is read into memory before it moves or starts.
        if let Some(pos) = tc::destination(id, &self.session, &t) {
            self.prime(pos);
        } else if id == commands::TRANSPORT_PLAY_STOP && !t.is_playing() {
            self.prime_now(t.position());
        }
        if let Some(outcome) = tc::perform(id, &mut self.session, &t, &click) {
            self.refresh_readouts(host.ui());
            match outcome {
                tc::Outcome::Moved => self.show_playhead(host.ui()),
                tc::Outcome::Regions => self.show_arrangement(host.ui()),
                tc::Outcome::Click => self.store_metronome_settings(),
            }
            return;
        }
        self.status(host.ui(), &format!("{name}: not wired yet"));
    }

    pub fn actions(&mut self, host: &mut dyn Host, actions: Vec<Action>) {
        self.forget_closed_colours(host.ui());
        for action in actions {
            let Some(action) = self.defer_menu_choice(action) else {
                continue;
            };
            if self.dialog_action(host, &action) {
                continue;
            }
            if self.settings_windows_action(host, &action) {
                continue;
            }
            if self.fx_track_action(host.ui(), &action) {
                continue;
            }
            let Some(i) = self.view_of(host.ui(), &action) else {
                continue;
            };
            let (ticked, on) = (self.ticked(), self.enabled());
            let mut event =
                self.views[i]
                    .1
                    .on_action(host.ui(), &self.model, &self.ctx, &ticked, &on, &action);
            // A floated panel is still the main view's: the dock has only put its widget in a
            // window of its own, whose view does not know it.
            let mut i = i;
            if event.is_none()
                && let Some(main) = self.main_view().filter(|m| *m != i)
            {
                event = self.views[main].1.on_action(
                    host.ui(),
                    &self.model,
                    &self.ctx,
                    &ticked,
                    &on,
                    &action,
                );
                i = main;
            }
            match event {
                Some(ShellEvent::Quit) => self.quit(host),
                Some(ShellEvent::Command(id)) => self.command(host, id),
                Some(ShellEvent::MidiKeyboard(a)) => self.midi_keyboard_event(host.ui(), a),
                Some(ShellEvent::Dock(d)) => self.dock(host, i, &d),
                Some(ShellEvent::TabMenu(item)) => self.tab_menu_chosen(host, item),
                Some(ShellEvent::Arrangement(ArrangementEvent::Strip(
                    ArrangementAction::LaneMenu(id),
                ))) if !zonus_app_core::clip_menu::is_clip_item(id)
                    && !zonus_app_core::envelope_menu::is_envelope_item(id)
                    && !zonus_app_core::comp_menus::is_comp_item(id) =>
                {
                    self.lane_menu_command(host, CommandId(id));
                }
                Some(ShellEvent::Arrangement(ArrangementEvent::Strip(
                    ArrangementAction::HeaderMenu(id),
                ))) if !zonus_app_core::header_menu::is_header_item(id)
                    && !zonus_app_core::routing_menus::owns(id) =>
                {
                    // The track list's menu, and a track's commands: those act on the track --
                    // Save Track(s) as Template on the selection when the track is one of several
                    // selected (C++ `TrackHeaderColumn`'s item 22). The IN, OUT and VCA pads'
                    // choices are no commands: `header_menu` takes them.
                    if let Some(header_menus::HeaderMenuTarget::Track(t)) =
                        self.header_menu_target.take()
                    {
                        let sel = self.view.selected_tracks();
                        let several = sel.len() > 1 && sel.contains(&t);
                        if !(several && id == commands::SAVE_TRACK_AS_TEMPLATE.0) {
                            self.view.select_track(Some(t));
                        }
                    }
                    self.command(host, CommandId(id));
                }
                // The mixer menu's command section, and its items that are commands: as from the menu bar.
                Some(ShellEvent::Mixer(zonus_app_ui::mixer::MixerAction::Menu(id)))
                    if zonus_app_core::mixer_menu::command_of(id).is_some() =>
                {
                    self.mixer_menu_track = None;
                    let c = zonus_app_core::mixer_menu::command_of(id);
                    self.command(host, c.unwrap_or(CommandId(id)));
                }
                Some(ShellEvent::Colour(c)) => {
                    self.colour_event(host.ui(), c);
                    self.show_title(host);
                }
                Some(ShellEvent::Recent(r)) => self.recent_choice(host, r),
                Some(ShellEvent::Recovery(r)) => self.recovery_choice(host, r),
                Some(ShellEvent::Workspace(w)) => self.workspace_choice(host, w),
                Some(ShellEvent::Prompt(id, a)) if self.is_workspace_prompt(id) => {
                    self.workspace_named(host, a);
                }
                Some(ShellEvent::ToolbarEdit(e)) => self.toolbar_strip_edit(host, e),
                Some(ShellEvent::TempoTable(e)) => self.tempo_table_event(host.ui(), e),
                Some(ShellEvent::EventList(e)) => {
                    self.event_list_event(host.ui(), e);
                    self.show_title(host);
                }
                Some(ShellEvent::ClickFill(a)) => self.click_fill_event(host.ui(), a),
                Some(ShellEvent::TempoPoint(a)) => self.tempo_point_applied(host.ui(), a),
                Some(ShellEvent::WaveformColours(popup, a)) => {
                    self.waveform_colours_event(host.ui(), popup, a);
                }
                Some(ShellEvent::Arrangement(ArrangementEvent::Files(f))) => {
                    self.file_drop(host, f);
                }
                Some(ShellEvent::Arrangement(e)) => {
                    self.arrangement_event(host.ui(), e);
                    self.say_alert_due(host);
                    self.show_title(host);
                }
                Some(ShellEvent::Mixer(a)) => {
                    self.mixer_event(host.ui(), a);
                    self.show_title(host);
                }
                Some(
                    e @ (ShellEvent::Matrix(_)
                    | ShellEvent::Routing(_)
                    | ShellEvent::Prompt(..)
                    | ShellEvent::PianoRoll(_)),
                ) => {
                    self.routing_view_event(host.ui(), e);
                    self.show_title(host);
                }
                Some(ShellEvent::MixerField(n)) => {
                    self.mixer_field(host.ui(), n);
                    self.show_title(host);
                }
                Some(ShellEvent::Fx(a)) => {
                    self.fx_event(host.ui(), a);
                    self.show_title(host);
                }
                Some(ShellEvent::Browser(a)) => self.browser_event(host, a),
                None => {}
            }
        }
        self.open_requested_fx(host);
    }
}
