//! MCP over stdio, with each tool call forwarded to the running app.

mod endpoint;
mod tools;

use std::path::PathBuf;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    InitializeRequestParams, InitializeResult, ListToolsResult, PaginatedRequestParams,
    ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::{Value, json};
use zonus_agent_protocol::{BatchEdit, Failure, Probe, Reply, ReplyBody, Request};

struct Bridge {
    settings: PathBuf,
    tools: Vec<Tool>,
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")),
        )
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        let info = self.negotiate_initialize(&request)?;
        let reply = endpoint::call(&self.settings, Request::Probe(Probe::Probe))
            .await
            .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
        match reply {
            Reply::Ok {
                result: ReplyBody::Probe(Probe::Probe),
            } => {}
            Reply::Error { error } => {
                return Err(ErrorData::internal_error(
                    failure_message(&error),
                    Some(json!(error)),
                ));
            }
            Reply::Ok { .. } => {
                return Err(ErrorData::internal_error(
                    "Unexpected Zonus handshake reply",
                    None,
                ));
            }
        }
        context.peer.set_peer_info(request);
        Ok(info)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.clone()))
    }

    async fn call_tool(
        &self,
        call: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if !self.tools.iter().any(|tool| tool.name == call.name) {
            return Err(ErrorData::invalid_params(
                format!("Unknown Zonus tool {}", call.name),
                None,
            ));
        }
        let mut arguments = call.arguments.unwrap_or_default();
        if arguments
            .insert("tool".into(), Value::String(call.name.into_owned()))
            .is_some()
        {
            return Err(ErrorData::invalid_params("Unexpected tool argument", None));
        }
        let arguments = Value::Object(arguments);
        let request = serde_json::from_value(arguments.clone())
            .map_err(|_| ErrorData::invalid_params(mismatch(&arguments), None))?;
        let reply = tokio::select! {
            _ = context.ct.cancelled() => {
                return Ok(CallToolResult::error(vec![ContentBlock::text("Zonus call cancelled")]).into());
            }
            reply = endpoint::call(&self.settings, request) => reply,
        };
        let result = match reply {
            Ok(Reply::Ok { result }) => CallToolResult::structured(json!(result)),
            Ok(Reply::Error { error }) => CallToolResult::structured_error(json!({
                "error": error,
                "message": failure_message(&error),
            })),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(error.to_string())]),
        };
        Ok(result.into())
    }
}

/// Why the arguments are no call. A batch names the edit: one of a hundred cannot be guessed.
fn mismatch(arguments: &Value) -> String {
    let edits = (arguments["tool"] == "edit_batch")
        .then(|| arguments["edits"].as_array())
        .flatten();
    for (index, edit) in edits.into_iter().flatten().enumerate() {
        if serde_json::from_value::<BatchEdit>(edit.clone()).is_err() {
            return format!(
                "Edit {index} of the batch ({}) does not match the schema of its tool, or its tool \
                 cannot be in a batch",
                edit["tool"]
            );
        }
    }
    "Arguments do not match the Zonus tool schema".into()
}

fn failure_message(error: &Failure) -> String {
    match error {
        Failure::VersionMismatch { client_version, server_version } => format!(
            "Zonus agent protocol mismatch: bridge version {client_version}, app version {server_version}. Use the bridge packaged with the running app."
        ),
        Failure::Busy => {
            "Zonus is busy with another operation, such as an agent call, an import, a save, an export or a detection. Wait for it to finish.".into()
        }
        Failure::Unauthorized => "Zonus rejected the endpoint token. Check that the bridge and app use the same settings folder.".into(),
        Failure::ConfirmationDeclined => "The request was cancelled in Zonus.".into(),
        Failure::ProjectChanged => "The project changed while the request was in progress.".into(),
        Failure::TimedOut => "Zonus did not complete the call before the deadline.".into(),
        Failure::InvalidRequest => "Zonus rejected the request format.".into(),
        Failure::Refused {
            error: zonus_agent_protocol::AgentError::RenderFailed { reason }
                | zonus_agent_protocol::AgentError::AnalysisFailed { reason }
                | zonus_agent_protocol::AgentError::ImportFailed { reason }
                | zonus_agent_protocol::AgentError::SaveFailed { reason }
                | zonus_agent_protocol::AgentError::InvalidEdit { reason },
        } => reason.clone(),
        Failure::Refused { error: zonus_agent_protocol::AgentError::UnsavedChanges } =>
            "The open project has unsaved changes. Save it before creating a new project.".into(),
        Failure::Refused { error: zonus_agent_protocol::AgentError::BatchEditRefused { failure } } =>
            format!(
                "Edit {} of the batch was refused, and no edit was made. {}",
                failure.index,
                failure_message(&Failure::Refused { error: failure.error.clone() })
            ),
        Failure::Refused { error: zonus_agent_protocol::AgentError::UnknownDeviceType { device_type_id } } =>
            format!("No device or plug-in has the type ID {device_type_id}. See list_device_types."),
        Failure::Refused { error: zonus_agent_protocol::AgentError::UnknownParameter { param_id, .. } } =>
            format!("The device has no parameter {param_id}, or it is not running."),
        Failure::Refused { error: zonus_agent_protocol::AgentError::ParamOutOfRange { param_id, .. } } =>
            format!("The value is outside the range of {param_id} in describe_device."),
        Failure::Refused { .. } => "Zonus refused the operation.".into(),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let settings = zonus_agent_protocol::settings_folder().ok_or(
        "Cannot locate Zonus settings. Set ZONUS_SETTINGS_DIR to the app's settings folder.",
    )?;
    Bridge {
        settings,
        tools: tools::from_protocol(),
    }
    .serve(rmcp::transport::stdio())
    .await?
    .waiting()
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_batch_that_is_no_call_names_its_edit() {
        let id = "11111111-1111-4111-8111-111111111111";
        let message = mismatch(&json!({"tool":"edit_batch","edits":[
            {"tool":"remove_device","device_id":id},
            {"tool":"delete_track","track_id":id},
        ]}));
        assert!(
            message.starts_with("Edit 1 of the batch (\"delete_track\")"),
            "{message}"
        );
        assert_eq!(
            mismatch(&json!({"tool":"set_param"})),
            "Arguments do not match the Zonus tool schema"
        );
    }
}
