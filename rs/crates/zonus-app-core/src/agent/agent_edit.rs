use zonus_model::project::{Project, TrackNameError};

use super::{AgentError, EditRequest, EditResponse};

/// Runs a project verb as its own undo step. Requests that change no data record no step.
pub fn edit(project: &mut Project, request: EditRequest) -> Result<EditResponse, AgentError> {
    if project.graph().is_in_transaction() {
        return Err(AgentError::EditInProgress);
    }
    edit_open(project, request)
}

/// The edit with no regard to an open transaction: a batch's is.
pub(super) fn edit_open(
    project: &mut Project,
    request: EditRequest,
) -> Result<EditResponse, AgentError> {
    match request {
        EditRequest::RenameTrack { track_id, name } => {
            let changed =
                project
                    .try_set_track_name(track_id, &name)
                    .map_err(|error| match error {
                        TrackNameError::UnknownTrack => AgentError::UnknownTrack { track_id },
                        TrackNameError::FixedName => AgentError::TrackNameFixed { track_id },
                        TrackNameError::EmptyName => AgentError::InvalidTrackName { track_id },
                    })?;
            Ok(EditResponse::RenameTrack {
                track_id,
                name: project.track_name(track_id),
                changed,
            })
        }
    }
}
