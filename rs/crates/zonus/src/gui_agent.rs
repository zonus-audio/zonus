//! Settings and the message-thread side of the agent endpoint.

use std::io;
use std::time::Instant;

use zonus_agent_protocol::{
    AgentError, DestructiveRequest, DestructiveResponse, EditResponse, EditingResult, Failure,
    ReadRequest, ReadResponse, Reply, ReplyBody, Request,
};
use zonus_app_core::agent;
use zonus_app_core::audio_settings::{AudioSettings, SETTINGS_FILE};
use zonus_app_core::commands;
use zonus_app_core::general_settings::{Row, RowValue};
use zonus_app_core::status_bar::AgentStatus;
use zonus_app_core::track_commands::{self, TrackOutcome};
use zonus_app_ui::settings_rows_view::RowAction;
use zonus_box::{HistoryMark, Uuid};
use zonus_ui::{WidgetId, WindowKey};
use zonus_ui_winit::{Alert, AlertLevel};

use crate::agent_endpoint::{Answer, Endpoint, Pending};

use super::{Host, ZonusApp};

pub(super) struct Confirmation {
    widget: WidgetId,
    reply: Answer,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum AgentApproval {
    None,
    Undoable,
    Always,
}

impl ZonusApp {
    pub(super) fn start_saved_agent_endpoint(&mut self, host: &mut dyn Host) {
        if self.audio_settings.agent_endpoint_enabled
            && let Err(error) = self.start_agent_endpoint()
        {
            self.status(
                host.ui(),
                &format!("The local agent endpoint could not start: {error}"),
            );
        }
    }

    fn start_agent_endpoint(&mut self) -> io::Result<()> {
        if self.agent_endpoint.is_some() {
            return Ok(());
        }
        let dir = self
            .model
            .dir
            .as_deref()
            .ok_or_else(|| io::Error::other("no settings folder"))?;
        let wake = self
            .agent_wake
            .clone()
            .ok_or_else(|| io::Error::other("no message loop"))?;
        self.agent_endpoint = Some(Endpoint::start(dir, wake)?);
        Ok(())
    }

    fn close_agent_confirmation(&mut self, host: &mut dyn Host) {
        if let Some(confirmation) = self.agent_confirmation.take() {
            host.ui().close_popup(confirmation.widget);
            self.questions.retain(|(id, ..)| *id != confirmation.widget);
        }
    }

    pub(super) fn agent_settings_rows(&self) -> Vec<Row> {
        let mut rows = vec![Row::Choice {
            label: "Local agent endpoint".into(),
            items: vec!["Off".into(), "On".into()],
            selected: usize::from(self.agent_endpoint.is_some()),
        }];
        if self.agent_endpoint.is_some() {
            rows.push(Row::Choice {
                label: "Autonomous mode".into(),
                items: vec!["Off".into(), "On for this session".into()],
                selected: usize::from(self.agent_session.is_some()),
            });
        }
        if self.agent_session.is_some() {
            rows.push(Row::Button {
                label: "Undo agent session".into(),
            });
        }
        rows
    }

    pub(super) fn agent_settings_action(
        &mut self,
        host: &mut dyn Host,
        win: WindowKey,
        action: RowAction,
    ) {
        match action {
            RowAction(0, RowValue::Choice(choice @ 0..=1)) => {
                if let Err(error) = self.set_agent_enabled(host, choice == 1) {
                    host.alert(
                        win,
                        &Alert::new(AlertLevel::Warning, "Local Agent Endpoint", &error)
                            .button("OK"),
                    );
                }
                self.refresh_agent_settings(host);
            }
            RowAction(1, RowValue::Choice(choice @ 0..=1)) => {
                if choice == 1 && self.check_agent_edit().is_err() {
                    host.alert(
                        win,
                        &Alert::new(
                            AlertLevel::Warning,
                            "Autonomous Agent Mode",
                            "Finish the current edit or recording before turning on autonomous mode.",
                        )
                        .button("OK"),
                    );
                    self.refresh_agent_settings(host);
                } else {
                    self.set_agent_autonomous(host, choice == 1);
                }
            }
            RowAction(2, RowValue::Pressed) => self.ask_to_undo_agent_session(host, win),
            _ => {}
        }
    }

    fn refresh_agent_settings(&mut self, host: &mut dyn Host) {
        let rows = self.agent_settings_rows();
        if let Some(view) = self.settings_ui.view_mut() {
            view.agent.show(host.ui(), &rows);
        }
    }

    fn set_agent_autonomous(&mut self, host: &mut dyn Host, on: bool) {
        let on = on && self.agent_endpoint.is_some();
        if on == self.agent_session.is_some() {
            return;
        }
        self.agent_session = on.then(|| self.session.project.graph().history_mark());
        self.refresh_agent_settings(host);
        self.show_title(host);
        self.show_status(host.ui());
    }

    /// The status bar's agent indicator: shown while the endpoint is on.
    pub(super) fn agent_status(&self, now: Instant) -> Option<AgentStatus> {
        self.agent_endpoint.as_ref()?;
        Some(AgentStatus {
            active: AgentStatus::is_active(self.agent_last_call, now),
            autonomous: self.agent_session.is_some(),
        })
    }

    /// When "Agent active" goes from the status bar, while the endpoint is on.
    pub(super) fn agent_activity_expires(&self, now: Instant) -> Option<Instant> {
        self.agent_endpoint.as_ref()?;
        AgentStatus::expires(self.agent_last_call, now)
    }

    pub(super) fn agent_project_changed(&mut self) {
        self.agent_project_generation += 1;
        if self.agent_session.is_some() {
            self.agent_session = Some(self.session.project.graph().history_mark());
        }
    }

    /// Keep the checkpoint through Undo and Redo as long as they stay on its side of history.
    pub(super) fn agent_history_moved(&mut self, before: HistoryMark) {
        let after = self.session.project.graph().history_mark();
        if let Some(mark) = &mut self.agent_session
            && before.epoch == mark.epoch
            && before.depth >= mark.depth
            && after.depth >= mark.depth
        {
            mark.epoch = after.epoch;
        }
    }

    fn agent_undo_steps(&self) -> Option<usize> {
        let mark = self.agent_session?;
        let current = self.session.project.graph().history_mark();
        if current.epoch != mark.epoch {
            return None;
        }
        current.depth.checked_sub(mark.depth)
    }

    fn ask_to_undo_agent_session(&mut self, host: &mut dyn Host, win: WindowKey) {
        let Some(steps) = self.agent_undo_steps() else {
            host.alert(
                win,
                &Alert::new(
                    AlertLevel::Warning,
                    "Undo Agent Session",
                    "The undo history no longer contains the session's starting point.",
                )
                .button("OK"),
            );
            return;
        };
        if steps == 0 {
            return;
        }
        let mark = self.agent_session;
        let project = self.agent_project_generation;
        let history = self.session.project.graph().history_mark();
        let alert = Alert::new(
            AlertLevel::Warning,
            "Undo Agent Session?",
            format!("Undo {steps} project edits since autonomous mode was turned on? This includes manual edits."),
        )
        .button("Cancel")
        .button("Undo Agent Session");
        self.ask_in(host, Some(win), alert, move |app, host, answer| {
            if answer != Some(1) {
                return;
            }
            if app.agent_session != mark
                || app.agent_project_generation != project
                || app.session.project.graph().history_mark() != history
                || app.check_agent_edit().is_err()
            {
                host.alert(win, &Alert::new(AlertLevel::Warning, "Undo Agent Session",
                    "The project changed or an edit is in progress. Try Undo agent session again.").button("OK"));
                return;
            }
            for _ in 0..steps {
                app.session.project.undo();
            }
            app.agent_history_moved(history);
            app.after_history_edit(host);
            app.status(host.ui(), "Agent session undone");
        });
    }

    pub(super) fn set_agent_enabled(
        &mut self,
        host: &mut dyn Host,
        enabled: bool,
    ) -> Result<(), String> {
        if enabled {
            self.start_agent_endpoint()
                .map_err(|error| format!("The local agent endpoint could not start: {error}"))?;
        } else {
            self.agent_endpoint = None;
            self.agent_last_call = None;
            self.close_agent_confirmation(host);
            self.set_agent_autonomous(host, false);
        }
        let saved = self.model.dir.as_ref().map_or_else(
            || Err(io::Error::other("no settings folder")),
            |dir| {
                AudioSettings::update_file(&dir.join(SETTINGS_FILE), |s| {
                    s.agent_endpoint_enabled = enabled
                })
            },
        );
        if let Err(error) = saved {
            self.agent_endpoint = None;
            self.agent_last_call = None;
            self.close_agent_confirmation(host);
            self.set_agent_autonomous(host, false);
            return Err(format!(
                "The endpoint is off for this session. The setting could not be saved: {error}"
            ));
        }
        self.audio_settings.agent_endpoint_enabled = enabled;
        self.show_status(host.ui());
        Ok(())
    }

    pub(super) fn pump_agent(&mut self, host: &mut dyn Host) {
        self.drop_closed_colour_pick(host.ui());
        if let Some(error) = self
            .agent_endpoint
            .as_ref()
            .and_then(Endpoint::take_failure)
        {
            let mut reason = format!("The local agent endpoint stopped: {error}");
            if let Err(error) = self.set_agent_enabled(host, false) {
                reason.push_str(&format!(" {error}"));
            }
            self.refresh_agent_settings(host);
            self.status(host.ui(), &reason);
            if let Some(win) = self.main_window() {
                host.alert(
                    win,
                    &Alert::new(AlertLevel::Warning, "Local Agent Endpoint", &reason).button("OK"),
                );
            }
            return;
        }

        if self
            .agent_endpoint
            .as_ref()
            .is_some_and(Endpoint::take_activity)
        {
            // The idle turn redraws the status bar after this.
            self.agent_last_call = Some(Instant::now());
        }

        if self
            .agent_confirmation
            .as_ref()
            .is_some_and(|c| !c.reply.is_waiting())
        {
            self.close_agent_confirmation(host);
        }
        let Some(Pending { request, reply }) =
            self.agent_endpoint.as_ref().and_then(Endpoint::take)
        else {
            return;
        };
        if !reply.is_waiting() {
            return;
        }

        let result = match request {
            Request::Probe(probe) => Ok(ReplyBody::Probe(probe)),
            Request::Read(request) => self
                .read_agent(request)
                .map(|response| ReplyBody::Read(Box::new(response)))
                .map_err(refused),
            Request::Edit(request) => self
                .check_agent_edit()
                .and_then(|()| agent::edit(&mut self.session.project, request).map_err(refused))
                .map(|response| {
                    let EditResponse::RenameTrack { changed, .. } = &response;
                    if *changed {
                        self.refresh_arrangement(host.ui());
                        self.show_title(host);
                    }
                    ReplyBody::Edit(response)
                }),
            Request::ProjectEdit(request) => {
                self.edit_project_for_agent(host, request, reply);
                return;
            }
            Request::Device(request) => {
                self.edit_device_for_agent(host, request, reply);
                return;
            }
            Request::Batch(request) => {
                self.edit_batch_for_agent(host, request, reply);
                return;
            }
            Request::AppEdit(request) => {
                self.edit_app_for_agent(host, request, reply);
                return;
            }
            Request::Tempo(request) => self.check_agent_edit().and_then(|()| {
                let response =
                    agent::edit_tempo(&mut self.session.project, request).map_err(refused)?;
                if response.changed {
                    self.after_tempo_edit(host.ui());
                    self.show_title(host);
                }
                Ok(ReplyBody::Tempo(response))
            }),
            Request::TimelineEdit(request) => self.check_agent_edit().and_then(|()| {
                if self.arrangement.marker_gesture.is_some()
                    || matches!(self.naming, Some(super::clips::NameTarget::Marker { .. }))
                {
                    return Err(refused(AgentError::EditInProgress));
                }
                let response =
                    agent::edit_timeline(&mut self.session.project, request).map_err(refused)?;
                // Inserting into the sorted list can change the indices of selected markers.
                self.view.clear_marker_selection();
                self.refresh_arrangement(host.ui());
                self.show_title(host);
                Ok(ReplyBody::TimelineEdit(response))
            }),
            Request::Detect(request) => {
                self.detect_for_agent(host, request, reply);
                return;
            }
            Request::Render(request) => {
                self.render_for_agent(host, request, reply);
                return;
            }
            Request::Analysis(request) => {
                self.measure_for_agent(request, reply);
                return;
            }
            Request::Import(request) => {
                self.import_audio_for_agent(host, request, reply);
                return;
            }
            Request::ProjectFile(request) => {
                self.project_file_for_agent(host, request, reply);
                return;
            }
            Request::Destructive(DestructiveRequest::DeleteTrack { track_id }) => {
                self.ask_agent_to_delete_tracks(host, vec![track_id], false, reply);
                return;
            }
        };
        reply.send(wire_reply(result));
    }

    pub(super) fn check_agent_edit(&self) -> Result<(), Failure> {
        // An open colour picker undoes back to where it opened when it returns to its first
        // colour, and would take an agent's edit made meanwhile with it.
        if self.session.project.graph().is_in_transaction()
            || self.colour_pick.is_some()
            || self.audio.transport().is_recording()
            || self.record_stop.is_some()
        {
            return Err(refused(AgentError::EditInProgress));
        }
        Ok(())
    }

    fn read_agent(&mut self, request: ReadRequest) -> Result<ReadResponse, AgentError> {
        if let ReadRequest::ListDeviceTypes { device_type_ids } = &request {
            let device_types = self.device_types_for_agent(device_type_ids.as_deref())?;
            return Ok(ReadResponse::ListDeviceTypes { device_types });
        }
        let enabled = matches!(request, ReadRequest::ListCommands).then(|| self.enabled());
        let commands = enabled.as_ref().map(|enabled| agent::CommandContext {
            shell: &self.model,
            names: &self.ctx,
            enabled,
        });
        let live = self.audio.is_running();
        let name = matches!(request, ReadRequest::DescribeProject).then(|| self.session.name());
        // The model asks the playing devices for their roles, so this comes before the borrow.
        // Without a stream nothing is built and no instrument would count as running.
        let without_instrument = (live && matches!(request, ReadRequest::CheckMix))
            .then(|| agent::tracks_without_instrument(&self.session.project));
        let devices = self.audio.handle.devices_mut();
        agent::read(
            &self.session.project,
            request,
            agent::ReadContext {
                project_name: name.as_deref(),
                devices: devices.as_deref(),
                metering: live.then_some(&self.metering),
                audio_settings: Some(&self.audio_settings),
                commands,
                tracks_without_instrument: without_instrument.as_deref(),
            },
        )
    }

    fn check_agent_track_deletion(&self, track_id: Uuid) -> Result<(), Failure> {
        let project = &self.session.project;
        if project.graph().is_in_transaction() || self.colour_pick.is_some() {
            return Err(refused(AgentError::EditInProgress));
        }
        let caps = project
            .caps(track_id)
            .ok_or_else(|| refused(AgentError::UnknownTrack { track_id }))?;
        if !caps.can_be_deleted()
            || self.audio.transport().is_recording()
            || self.record_stop.is_some()
        {
            return Err(refused(AgentError::TrackDeleteDisabled { track_id }));
        }
        Ok(())
    }

    pub(super) fn ask_agent_to_delete_tracks(
        &mut self,
        host: &mut dyn Host,
        track_ids: Vec<Uuid>,
        as_command: bool,
        reply: Answer,
    ) {
        for &track_id in &track_ids {
            if let Err(error) = self.check_agent_track_deletion(track_id) {
                reply.send(Reply::Error { error });
                return;
            }
        }
        let project = &self.session.project;
        let tracks = track_ids
            .iter()
            .map(|&id| format!("“{}”", project.track_name(id)))
            .collect::<Vec<_>>()
            .join(", ");
        let (title, button) = if track_ids.len() == 1 {
            ("Delete Track?", "Delete Track")
        } else {
            ("Delete Tracks?", "Delete Tracks")
        };
        let alert = Alert::new(
            AlertLevel::Warning,
            title,
            format!("The local agent requests deletion of {tracks} and their clips."),
        );
        self.approve_agent_edit(
            host,
            reply,
            AgentApproval::Undoable,
            alert,
            button,
            move |app, host| app.delete_agent_tracks(host, track_ids, as_command),
        );
    }

    pub(super) fn approve_agent_edit(
        &mut self,
        host: &mut dyn Host,
        reply: Answer,
        approval: AgentApproval,
        alert: Alert,
        button: &str,
        apply: impl FnOnce(&mut ZonusApp, &mut dyn Host) -> Result<ReplyBody, Failure> + 'static,
    ) {
        if approval == AgentApproval::None
            || (approval == AgentApproval::Undoable && self.agent_session.is_some())
        {
            reply.send(wire_reply(apply(self, host)));
            return;
        }
        let generation = self.agent_project_generation;
        let revision = self.session.project.graph().sync_count();
        let mut alert = alert.button("Cancel").button(button);
        if approval == AgentApproval::Undoable {
            alert = alert.button("Allow for this session");
        }
        let Some(widget) =
            self.ask_in(host, self.main_window(), alert, move |app, host, choice| {
                let Some(confirmation) = app.agent_confirmation.take() else {
                    return;
                };
                if !confirmation.reply.is_waiting() {
                    return;
                }
                let result = if choice.is_none_or(|choice| choice == 0) {
                    Err(Failure::ConfirmationDeclined)
                } else if app.agent_project_generation != generation
                    || app.session.project.graph().sync_count() != revision
                {
                    Err(Failure::ProjectChanged)
                } else {
                    app.check_agent_edit().and_then(|()| {
                        if approval == AgentApproval::Undoable && choice == Some(2) {
                            app.set_agent_autonomous(host, true);
                        }
                        apply(app, host)
                    })
                };
                confirmation.reply.send(wire_reply(result));
            })
        else {
            reply.send(Reply::Error {
                error: Failure::ConfirmationDeclined,
            });
            return;
        };
        self.agent_confirmation = Some(Confirmation { widget, reply });
    }

    fn delete_agent_tracks(
        &mut self,
        host: &mut dyn Host,
        track_ids: Vec<Uuid>,
        as_command: bool,
    ) -> Result<ReplyBody, Failure> {
        for &track_id in &track_ids {
            self.check_agent_track_deletion(track_id)?;
        }
        // Run the existing command with the confirmed UUIDs. The visible selection may have changed.
        let track_id = track_ids[0];
        let mut target = zonus_app_core::view_state::ViewState::default();
        target.set_selected_tracks(track_ids, Some(track_id));
        let mark = self.session.project.graph().history_mark();
        let outcome = track_commands::perform(
            commands::DELETE_TRACK,
            &mut self.session.project,
            &mut target,
            &self.arrangement.rows,
        );
        let Some(outcome @ TrackOutcome::Structure) = outcome else {
            return Err(refused(AgentError::TrackDeleteDisabled { track_id }));
        };
        self.apply_track_command_outcome(host.ui(), outcome);
        self.show_title(host);
        if as_command {
            Ok(ReplyBody::Editing(EditingResult {
                changed: mark != self.session.project.graph().history_mark(),
                command_id: Some(commands::DELETE_TRACK.0),
                ..EditingResult::default()
            }))
        } else {
            Ok(ReplyBody::Destructive(DestructiveResponse::DeleteTrack {
                track_id,
            }))
        }
    }
}

pub(super) fn refused(error: AgentError) -> Failure {
    Failure::Refused { error }
}

pub(super) fn wire_reply(result: Result<ReplyBody, Failure>) -> Reply {
    match result {
        Ok(result) => Reply::Ok { result },
        Err(error) => Reply::Error { error },
    }
}
