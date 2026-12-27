//! The agent's device tools and batches in the app: the devices they reach, the question they ask
//! and what follows an edit.

use std::path::Path;

use zonus_agent_protocol::{
    AgentError, BatchEdit, BatchRequest, DeviceEdit, DeviceType, Failure, ReplyBody,
};
use zonus_app_core::agent::{self, DeviceContext, EditRun};
use zonus_device_chain::{ChainedDeviceFactory, load_device_file};
use zonus_plugin_api::devices::{DeviceFactory, DeviceRequest};
use zonus_plugin_api::{PluginInstance, PluginResult};
use zonus_plugin_host::devices::DEVICE_ID_PREFIX;
use zonus_ui_winit::{Alert, AlertLevel};

use super::agent::{AgentApproval, refused, wire_reply};
use super::{Host, ZonusApp};
use crate::agent_endpoint::Answer;
use crate::audio::Audio;

/// How many removals a batch's question names.
const MAX_LISTED: usize = 10;

/// The device factory, opened when a call first needs an instance: most do not.
struct OnDemand<'a> {
    audio: &'a Audio,
    opened: Option<ChainedDeviceFactory>,
}

impl DeviceFactory for OnDemand<'_> {
    fn create(&mut self, request: &DeviceRequest<'_>) -> PluginResult<Box<dyn PluginInstance>> {
        self.opened
            .get_or_insert_with(|| self.audio.open_device_factory())
            .create(request)
    }
}

/// Runs `f` with the app's devices. A macro over the fields, because the project is edited while
/// they are borrowed.
macro_rules! with_devices {
    ($app:expr, |$context:ident| $body:expr) => {{
        let audio = &$app.audio;
        let mut factory = OnDemand {
            audio,
            opened: None,
        };
        let load = |id: &str, path: &Path, state: &[u8]| {
            let (_, library) =
                super::fx::first_owner(&audio.devices, &format!("{DEVICE_ID_PREFIX}{id}"))
                    .ok_or("The device library is unavailable.")?;
            load_device_file(library, id, path, audio.rate(), state)
        };
        let mut $context = DeviceContext::new(
            &$app.model.plugin_menu,
            &mut factory,
            audio.handle.running_devices(),
            &load,
        );
        $body
    }};
}

impl ZonusApp {
    pub(super) fn device_types_for_agent(
        &self,
        ids: Option<&[String]>,
    ) -> Result<Vec<DeviceType>, AgentError> {
        with_devices!(self, |context| agent::device_types(&mut context, ids))
    }

    pub(super) fn edit_device_for_agent(
        &mut self,
        host: &mut dyn Host,
        request: DeviceEdit,
        reply: Answer,
    ) {
        if !matches!(request, DeviceEdit::ReplaceDevice { .. }) {
            reply.send(wire_reply(self.apply_agent_device_edit(host, request)));
            return;
        }
        // An edit that cannot be made is refused before anyone is asked to allow it.
        let tried = self.check_agent_edit().and_then(|()| {
            with_devices!(self, |context| agent::edit_device(
                &mut self.session.project,
                request.clone(),
                &mut context,
                EditRun::Try,
            ))
            .map_err(refused)
        });
        if let Err(error) = tried {
            reply.send(wire_reply(Err(error)));
            return;
        }
        let removals =
            agent::batch_removals(&self.session.project, &[BatchEdit::Device(request.clone())]);
        self.approve_agent_edit(
            host,
            reply,
            AgentApproval::Undoable,
            Alert::new(
                AlertLevel::Warning,
                "Replace Device?",
                format!(
                    "The local agent requests permission to {}.",
                    removals.join(", ")
                ),
            ),
            "Replace Device",
            move |app, host| app.apply_agent_device_edit(host, request),
        );
    }

    fn apply_agent_device_edit(
        &mut self,
        host: &mut dyn Host,
        request: DeviceEdit,
    ) -> Result<ReplyBody, Failure> {
        self.check_agent_edit()?;
        let result = with_devices!(self, |context| agent::edit_device(
            &mut self.session.project,
            request,
            &mut context,
            EditRun::Commit,
        ))
        .map_err(refused)?;
        if result.changed {
            self.after_agent_devices(host);
        }
        Ok(ReplyBody::Editing(result))
    }

    pub(super) fn edit_batch_for_agent(
        &mut self,
        host: &mut dyn Host,
        BatchRequest::EditBatch { edits }: BatchRequest,
        reply: Answer,
    ) {
        let removals = agent::batch_removals(&self.session.project, &edits);
        if removals.is_empty() || self.agent_session.is_some() {
            reply.send(wire_reply(self.run_agent_batch(
                host,
                &edits,
                EditRun::Commit,
            )));
            return;
        }
        if let Err(error) = self.run_agent_batch(host, &edits, EditRun::Try) {
            reply.send(wire_reply(Err(error)));
            return;
        }
        let mut listed: Vec<_> = removals
            .iter()
            .take(MAX_LISTED)
            .map(|removal| format!("• {removal}"))
            .collect();
        if removals.len() > MAX_LISTED {
            listed.push(format!("• and {} more", removals.len() - MAX_LISTED));
        }
        let message = format!(
            "The local agent requests {} project edits as one undo step. Among them:\n{}",
            edits.len(),
            listed.join("\n")
        );
        self.approve_agent_edit(
            host,
            reply,
            AgentApproval::Undoable,
            Alert::new(AlertLevel::Warning, "Allow Agent Edits?", message),
            "Allow Once",
            move |app, host| app.run_agent_batch(host, &edits, EditRun::Commit),
        );
    }

    fn run_agent_batch(
        &mut self,
        host: &mut dyn Host,
        edits: &[BatchEdit],
        run: EditRun,
    ) -> Result<ReplyBody, Failure> {
        self.check_agent_edit()?;
        let result = with_devices!(self, |context| agent::edit_batch(
            &mut self.session.project,
            edits,
            &self.view,
            &mut context,
            run,
        ))
        .map_err(refused)?;
        if result.changed && run == EditRun::Commit {
            self.after_agent_devices(host);
        }
        Ok(ReplyBody::Batch(result))
    }

    fn after_agent_devices(&mut self, host: &mut dyn Host) {
        self.fx_edited(host.ui());
        self.show_device_windows(host.ui());
        self.show_title(host);
    }
}
