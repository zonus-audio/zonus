//! A batch: a list of the agent's edits as one undo step, all or none.

use zonus_agent_protocol::{
    BatchEdit, BatchFailure, BatchResult, DeviceEdit, EditResponse, EditingResult, ProjectEdit,
};
use zonus_model::project::Project;

use super::AgentError;
use super::agent_device_edit::{EditRun, edit_device_open};
use super::agent_devices::DeviceContext;
use super::agent_edit::edit_open;
use super::agent_project_edit::{edit_project_open, invalid};
use crate::view_state::ViewState;

/// Runs the edits in order. One that is refused takes every one back, and the error names it.
pub fn edit_batch(
    project: &mut Project,
    edits: &[BatchEdit],
    view: &ViewState,
    context: &mut DeviceContext<'_>,
    run: EditRun,
) -> Result<BatchResult, AgentError> {
    if project.graph().is_in_transaction() {
        return Err(AgentError::EditInProgress);
    }
    if edits.is_empty() {
        return Err(invalid("The batch has no edits."));
    }
    project.graph_mut().begin_transaction();
    let mut results = Vec::with_capacity(edits.len());
    for (index, edit) in edits.iter().enumerate() {
        match edit_one(project, edit.clone(), view, context) {
            Ok(result) => results.push(result),
            Err(error) => {
                project.graph_mut().rollback_transaction();
                return Err(AgentError::BatchEditRefused {
                    failure: Box::new(BatchFailure { index, error }),
                });
            }
        }
        // The next edit reads sends, tempo and markers as this one left them.
        project.graph_mut().refresh_derived();
    }
    run.close(project);
    Ok(BatchResult {
        changed: results.iter().any(|result| result.changed),
        results,
    })
}

fn edit_one(
    project: &mut Project,
    edit: BatchEdit,
    view: &ViewState,
    context: &mut DeviceContext<'_>,
) -> Result<EditingResult, AgentError> {
    match edit {
        BatchEdit::Track(edit) => {
            let EditResponse::RenameTrack { changed, .. } = edit_open(project, edit)?;
            Ok(EditingResult {
                changed,
                ..EditingResult::default()
            })
        }
        BatchEdit::Project(edit) => edit_project_open(project, edit, view),
        BatchEdit::Device(edit) => edit_device_open(project, edit, context),
    }
}

/// What the edits remove, as a question names it ("“Reverb” from “Drums”"), in their order. The
/// same edits ask on their own (`remove_device`, `remove_send`, `replace_device`).
pub fn batch_removals(project: &Project, edits: &[BatchEdit]) -> Vec<String> {
    let device = |id| {
        let track = project.track_of_device(id).unwrap_or_default();
        format!(
            "“{}” from “{}”",
            project.device_display_name(id),
            project.track_name(track)
        )
    };
    edits
        .iter()
        .filter_map(|edit| match edit {
            BatchEdit::Project(ProjectEdit::RemoveDevice { device_id }) => {
                Some(format!("remove {}", device(*device_id)))
            }
            BatchEdit::Device(DeviceEdit::ReplaceDevice { device_id, .. }) => {
                Some(format!("replace {}", device(*device_id)))
            }
            BatchEdit::Project(ProjectEdit::RemoveSend { track_id, .. }) => Some(format!(
                "remove a send from “{}”",
                project.track_name(*track_id)
            )),
            _ => None,
        })
        .collect()
}
