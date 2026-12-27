use std::cell::Cell;
use std::rc::Rc;

use zonus_agent_protocol::{AgentError, AppEdit, EditingResult, Failure, ProjectEdit, ReplyBody};
use zonus_app_core::agent;
use zonus_app_core::arrangement::ClipKind;
use zonus_app_core::commands::{self, CommandId};
use zonus_box::Uuid;
use zonus_model::track_template;
use zonus_ui_winit::{Alert, AlertLevel};

use super::agent::{AgentApproval, refused, wire_reply};
use super::{Host, ZonusApp};
use crate::agent_endpoint::Answer;

impl ZonusApp {
    pub(super) fn edit_project_for_agent(
        &mut self,
        host: &mut dyn Host,
        request: ProjectEdit,
        reply: Answer,
    ) {
        let project = &self.session.project;
        let (title, message, button) = match &request {
            ProjectEdit::RemoveDevice { device_id } => {
                let track = match agent::editable_device(project, *device_id) {
                    Ok(track) => track,
                    Err(error) => {
                        reply.send(wire_reply(Err(refused(error))));
                        return;
                    }
                };
                (
                    "Remove Device?",
                    format!(
                        "The local agent requests removal of “{}” from “{}”.",
                        project.device_display_name(*device_id),
                        project.track_name(track),
                    ),
                    "Remove Device",
                )
            }
            ProjectEdit::RemoveSend { track_id, .. } => {
                if let Err(error) = agent::track(project, *track_id) {
                    reply.send(wire_reply(Err(refused(error))));
                    return;
                }
                (
                    "Remove Send?",
                    format!(
                        "The local agent requests removal of a send from “{}”.",
                        project.track_name(*track_id)
                    ),
                    "Remove Send",
                )
            }
            _ => {
                reply.send(wire_reply(self.apply_agent_project_edit(host, request)));
                return;
            }
        };
        if let Err(error) = self.check_agent_edit() {
            reply.send(wire_reply(Err(error)));
            return;
        }
        self.approve_agent_edit(
            host,
            reply,
            AgentApproval::Undoable,
            Alert::new(AlertLevel::Warning, title, message),
            button,
            move |app, host| app.apply_agent_project_edit(host, request),
        );
    }

    fn apply_agent_project_edit(
        &mut self,
        host: &mut dyn Host,
        request: ProjectEdit,
    ) -> Result<ReplyBody, Failure> {
        self.check_agent_edit()?;
        use ProjectEdit::*;
        let live_track_edit = matches!(
            request,
            SetTrackVolume { .. } | SetTrackPan { .. } | SetTrackMute { .. } | SetTrackSolo { .. }
        );
        let colour_only = matches!(request, SetTrackColour { .. });
        let result =
            agent::edit_project(&mut self.session.project, request, &self.view).map_err(refused)?;
        if result.changed {
            if live_track_edit {
                self.after_track_edit(host.ui());
            } else if colour_only {
                self.refresh_arrangement(host.ui());
            } else {
                self.fx_edited(host.ui());
            }
            self.show_title(host);
        }
        Ok(ReplyBody::Editing(result))
    }

    pub(super) fn edit_app_for_agent(
        &mut self,
        host: &mut dyn Host,
        request: AppEdit,
        reply: Answer,
    ) {
        if let Err(error) = self.check_agent_edit() {
            reply.send(wire_reply(Err(error)));
            return;
        }
        if let AppEdit::RunCommand { id } = request
            && CommandId(id) == commands::DELETE_TRACK
        {
            if let Err(error) = self.check_agent_command(CommandId(id)) {
                reply.send(wire_reply(Err(refused(error))));
                return;
            }
            let project = &self.session.project;
            let tracks: Vec<_> = self
                .view
                .selected_tracks()
                .iter()
                .copied()
                .filter(|&track| {
                    project
                        .caps(track)
                        .is_some_and(|caps| caps.can_be_deleted())
                })
                .collect();
            if tracks.is_empty() {
                reply.send(wire_reply(Err(refused(AgentError::CommandDisabled { id }))));
            } else {
                self.ask_agent_to_delete_tracks(host, tracks, true, reply);
            }
            return;
        }
        let mut command_steps = None;
        let (approval, description) = match &request {
            AppEdit::SavePreset { device_id, name } => {
                if let Err(error) = agent::editable_device(&self.session.project, *device_id) {
                    reply.send(wire_reply(Err(refused(error))));
                    return;
                }
                (
                    AgentApproval::Always,
                    format!("save the user preset “{name}”"),
                )
            }
            AppEdit::CreateMacro { name, .. } => (
                AgentApproval::Always,
                format!("store the macro “{name}” in app settings"),
            ),
            AppEdit::RunCommand { id } => {
                let command = CommandId(*id);
                if let Err(error) = self.check_agent_command(command) {
                    reply.send(wire_reply(Err(refused(error))));
                    return;
                }
                let names = self.command_label();
                let name = names(command).expect("checked command");
                if commands::is_macro_id(command) {
                    let plan = self.model.macros.plan(command, &|id| names(id).is_some());
                    if plan.too_long || plan.stop.is_some() {
                        reply.send(wire_reply(Err(refused(AgentError::CommandDisabled {
                            id: *id,
                        }))));
                        return;
                    }
                    if plan.run.contains(&commands::DELETE_TRACK) && self.agent_session.is_none() {
                        reply.send(wire_reply(Err(refused(
                            AgentError::CommandRequiresConfirmation { id: *id },
                        ))));
                        return;
                    }
                    let approval = plan
                        .run
                        .iter()
                        .copied()
                        .map(command_approval)
                        .max()
                        .unwrap_or(AgentApproval::None);
                    let steps = plan
                        .run
                        .iter()
                        .filter_map(|&id| names(id))
                        .collect::<Vec<_>>()
                        .join(", ");
                    command_steps = Some(plan.run);
                    (approval, format!("run the macro “{name}” ({steps})"))
                } else {
                    (
                        command_approval(command),
                        format!("run “{name}” with the current app context"),
                    )
                }
            }
            AppEdit::AddTrackFromTemplate { .. }
            | AppEdit::LoadPreset { .. }
            | AppEdit::NormalizeClip { .. } => (AgentApproval::None, String::new()),
        };
        if approval == AgentApproval::None {
            reply.send(wire_reply(
                self.apply_agent_app_edit(host, request)
                    .map(ReplyBody::Editing)
                    .map_err(refused),
            ));
            return;
        }
        // A command uses live context. If the selection or other view state changes while the
        // question is open, ask the client to retry instead of acting on the new context.
        let view_changed = Rc::new(Cell::new(false));
        let focus = self.key_focus;
        let subscription = if matches!(request, AppEdit::RunCommand { .. }) {
            let changed = view_changed.clone();
            Some(self.view.changed.subscribe(move || changed.set(true)))
        } else {
            None
        };
        let alert = Alert::new(
            AlertLevel::Warning,
            "Allow Agent Action?",
            format!("The local agent requests permission to {description}."),
        );
        self.approve_agent_edit(
            host,
            reply,
            approval,
            alert,
            "Allow Once",
            move |app, host| {
                let _subscription = subscription;
                if matches!(request, AppEdit::RunCommand { .. })
                    && (view_changed.get() || app.key_focus != focus)
                {
                    return Err(Failure::ProjectChanged);
                }
                if let (AppEdit::RunCommand { id }, Some(steps)) = (&request, command_steps) {
                    let (current, cut) = app.model.macros.expand(CommandId(*id));
                    if cut || current != steps {
                        return Err(Failure::ProjectChanged);
                    }
                }
                app.apply_agent_app_edit(host, request)
                    .map(ReplyBody::Editing)
                    .map_err(refused)
            },
        );
    }

    fn apply_agent_app_edit(
        &mut self,
        host: &mut dyn Host,
        request: AppEdit,
    ) -> Result<EditingResult, AgentError> {
        let mark = self.session.project.graph().history_mark();
        let root = self.session.project.root();
        let mut result = EditingResult::default();
        match request {
            AppEdit::AddTrackFromTemplate {
                name,
                after_track_id,
            } => {
                let p = &self.session.project;
                let (index, parent) = if let Some(track) = after_track_id {
                    agent::track(p, track)?;
                    p.insertion_point_after(track).ok_or_else(|| {
                        agent::invalid("The template cannot be inserted after this track.")
                    })?
                } else {
                    (-1, Uuid::nil())
                };
                let entries = self.template_entries();
                let mut matching = entries.iter().filter(|entry| entry.name == name);
                let entry = matching
                    .next()
                    .ok_or_else(|| agent::invalid("Unknown track template."))?;
                if matching.next().is_some() {
                    return Err(agent::invalid("The track template name is ambiguous."));
                }
                let path = entry
                    .file
                    .as_deref()
                    .ok_or_else(|| agent::invalid("The track template has no file."))?;
                let template = track_template::read_file(path);
                if template.is_void() {
                    return Err(agent::invalid("The track template could not be read."));
                }
                let inserted = self
                    .session
                    .project
                    .insert_track_template(&template, index, parent);
                if inserted.tracks.is_empty() {
                    return Err(agent::invalid("The template contains no tracks to insert."));
                }
                result.created_ids.clone_from(&inserted.tracks);
                self.template_inserted(host.ui(), &entry.name, inserted);
            }
            AppEdit::SavePreset { device_id, name } => {
                agent::editable_device(&self.session.project, device_id)?;
                self.save_project_device_preset(host, device_id, name.trim())?;
            }
            AppEdit::LoadPreset {
                device_id,
                name,
                user,
            } => {
                agent::editable_device(&self.session.project, device_id)?;
                if !self
                    .session
                    .project
                    .load_preset_into(device_id, &name, user)
                {
                    return Err(agent::invalid(
                        "The preset or running device is unavailable.",
                    ));
                }
                self.fx_edited(host.ui());
                self.show_device_windows(host.ui());
            }
            AppEdit::NormalizeClip { clip_id } => {
                if agent::editable_clip(&self.session.project, clip_id)?.kind != ClipKind::Audio {
                    return Err(AgentError::AudioClipRequired { clip_id });
                }
                if !self.measure_and_normalize_clip(clip_id) {
                    return Err(agent::invalid("The clip's audio is unavailable."));
                }
                self.after_clip_edit(host.ui());
            }
            AppEdit::RunCommand { id } => {
                let command = CommandId(id);
                self.check_agent_command(command)?;
                self.command(host, command);
                if root == self.session.project.root() {
                    self.session.project.graph_mut().merge_history_since(mark);
                }
                result.command_id = Some(id);
            }
            AppEdit::CreateMacro { name, steps } => {
                if steps.is_empty() {
                    return Err(agent::invalid("A macro needs at least one command."));
                }
                let steps: Vec<_> = steps.into_iter().map(CommandId).collect();
                for &step in &steps {
                    if (self.command_label())(step).is_none() {
                        return Err(AgentError::UnknownCommand { id: step.0 });
                    }
                }
                let mut set = self.model.macros.clone();
                let id = set
                    .add(&name)
                    .ok_or_else(|| agent::invalid("The macro registry is full."))?;
                if !set.set_steps(id, steps) || set.expand(id).1 {
                    return Err(agent::invalid(
                        "The macro contains invalid steps or is too long.",
                    ));
                }
                self.try_store_macros(set).map_err(|error| {
                    agent::invalid(format!("The macro could not be saved: {error}"))
                })?;
                self.show_macros_page(host.ui());
                for (_, view) in &mut self.views {
                    view.refresh(host.ui(), &self.model, &self.ctx);
                }
                result.command_id = Some(id.0);
            }
        }
        result.changed = root == self.session.project.root()
            && mark != self.session.project.graph().history_mark();
        if result.changed {
            self.show_title(host);
        }
        Ok(result)
    }

    /// A rebuild queues parameter changes for the next processing block. Save from the
    /// committed settings so a preset immediately following set_param sees the new value.
    fn save_project_device_preset(
        &mut self,
        host: &mut dyn Host,
        device_id: Uuid,
        name: &str,
    ) -> Result<(), AgentError> {
        use zonus_model::schema::key;
        use zonus_plugin_api::PluginInstance;
        use zonus_plugin_host::{clap::ClapInstance, devices::DEVICE_ID_PREFIX};

        if name.is_empty() {
            return Err(agent::invalid("Enter a preset name."));
        }
        let file_name = preset_file_stem(name);
        let project = &mut self.session.project;
        let device = project
            .graph()
            .get_box(device_id)
            .ok_or(AgentError::UnknownDevice { device_id })?;
        if zonus_model::plugin::is_hosted(device) {
            return Err(agent::invalid("User presets require a Zonus device."));
        }
        let id = format!("{DEVICE_ID_PREFIX}{}", device.get(key::DEVICE_ID).to_text());
        let (_, library) = super::fx::first_owner(&self.audio.devices, &id)
            .ok_or_else(|| agent::invalid("The device library is unavailable."))?;
        let mut instance = ClapInstance::create(library.clone(), &id, None)
            .map_err(|error| agent::invalid(format!("The device could not open: {error}")))?;
        for param in instance.params() {
            if let Some(value) = device.get_ref(&zonus_model::schema::param_key(&param.key)) {
                instance.set_param(param.id, value.to_double());
            }
        }
        let bank = instance
            .zonus()
            .ok_or_else(|| agent::invalid("This device has no Zonus preset library."))?;
        if bank
            .user_presets()
            .iter()
            .any(|preset| preset_file_stem(&preset.name).eq_ignore_ascii_case(&file_name))
        {
            return Err(agent::invalid("A user preset already has that name."));
        }
        if !bank.save_user_preset(name) {
            return Err(agent::invalid("The device could not save the user preset."));
        }
        let values = bank
            .user_presets()
            .into_iter()
            .find(|preset| preset.name == name)
            .map(|preset| {
                preset
                    .values
                    .into_iter()
                    .map(|(key, value)| (key, value as f32))
                    .collect()
            })
            .ok_or_else(|| agent::invalid("The preset was written but could not be read back."))?;
        project.apply_device_preset(device_id, name, &values);
        self.presets_changed(host.ui());
        self.refresh_arrangement(host.ui());
        self.read_device(device_id);
        self.show_device_windows(host.ui());
        Ok(())
    }

    fn check_agent_command(&self, id: CommandId) -> Result<(), AgentError> {
        if (self.command_label())(id).is_none() {
            return Err(AgentError::UnknownCommand { id: id.0 });
        }
        if !self.command_enabled(id) {
            return Err(AgentError::CommandDisabled { id: id.0 });
        }
        Ok(())
    }
}

/// Registry commands can perform work outside the project graph. New or unclassified commands
/// require individual approval, and a macro inherits the strongest requirement of its steps.
fn command_approval(id: CommandId) -> AgentApproval {
    use commands::*;
    match id {
        DELETE_TRACK
        | DELETE_CLIPS
        | DELETE_COMP
        | DELETE_MARKERS
        | DELETE_TEMPO_POINTS
        | CLEAR_WARP_MARKERS
        | DELETE_WARP_MARKER
        | DELETE_WARP_MARKER_AT_MOUSE => AgentApproval::Undoable,
        ADD_TRACK
        | ADD_VCA_TRACK
        | ADD_MIDI_CLIP
        | DUPLICATE_TRACK
        | MOVE_TRACK_UP
        | MOVE_TRACK_DOWN
        | MUTE_SELECTED_TRACK
        | SOLO_SELECTED_TRACK
        | SOLO_EXCLUSIVE_TRACK
        | SOLO_SAFE_TRACK
        | TOGGLE_TRACK_MASTER_SEND
        | SPLIT_CLIPS
        | DUPLICATE_CLIPS
        | REVERSE_CLIPS
        | MUTE_CLIPS
        | LOOP_CLIPS
        | NORMALIZE_CLIPS
        | RESET_CLIP_GAIN
        | REMOVE_FADES
        | QUANTIZE_STARTS
        | ALIGN_BARS
        | ADD_MARKER_AT_PLAYHEAD
        | ADD_MARKER_AT_MOUSE
        | ADD_REGION_MOUSE_TO_PLAYHEAD
        | ADD_TEMPO_POINT_AT_MOUSE
        | ADD_METER_POINT_AT_MOUSE
        | ADD_WARP_MARKER
        | ADD_WARP_MARKER_AT_MOUSE
        | TOGGLE_FOLLOW_TEMPO
        | SET_CLIP_TEMPO
        | RESET_CLIP_TIME_AND_PITCH
        | TRANSPORT_PLAY_STOP
        | TRANSPORT_STOP
        | RETURN_TO_START
        | PREVIOUS_BAR
        | NEXT_BAR
        | PREVIOUS_MARKER
        | NEXT_MARKER
        | GO_TO_END
        | SELECT_ALL_CLIPS
        | DESELECT_ALL
        | SCROLL_TO_PLAYHEAD => AgentApproval::None,
        _ => AgentApproval::Always,
    }
}

fn preset_file_stem(name: &str) -> String {
    name.trim()
        .chars()
        .map(|c| {
            if r#"\/:*?"<>|"#.contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect()
}
