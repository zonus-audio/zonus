use serde_json::json;
use zonus_app_core::agent::{
    AgentError, EditRequest, EditResponse, ReadRequest, ReadResponse, edit, read,
};
use zonus_box::{Uuid, json as document_json};
use zonus_model::project::Project;

fn document(project: &Project) -> String {
    document_json::to_string(&project.graph().to_value(), document_json::Spacing::Pretty)
}

fn rename(track_id: Uuid, name: &str) -> EditRequest {
    EditRequest::RenameTrack {
        track_id,
        name: name.into(),
    }
}

#[test]
fn list_tracks_returns_box_ids_in_project_order() {
    let mut project = Project::new();
    project.ensure_master_track();
    let master = project.master_track().unwrap();
    let drums = project.add_track("Drums", Uuid::nil());
    let bass = project.add_track("Bass", Uuid::nil());
    let before = document(&project);
    let history = project.graph().history_steps();

    let request = serde_json::from_value(json!({ "tool": "list_tracks" })).unwrap();
    assert_eq!(request, ReadRequest::ListTracks);
    let reply = read(&project, request, Default::default()).unwrap();
    let wire = json!({
        "tool": "list_tracks",
        "tracks": [
            { "track_id": master.to_string(), "name": "Master" },
            { "track_id": drums.to_string(), "name": "Drums" },
            { "track_id": bass.to_string(), "name": "Bass" },
        ],
    });
    assert_eq!(serde_json::to_value(&reply).unwrap(), wire);
    assert_eq!(serde_json::from_value::<ReadResponse>(wire).unwrap(), reply);
    assert_eq!(document(&project), before);
    assert_eq!(project.graph().history_steps(), history);
}

#[test]
fn rename_is_one_undo_step_and_undo_restores_document_bytes() {
    let mut project = Project::new();
    let track_id = project.add_track("Drums", Uuid::nil());
    let before = document(&project);
    let (undo_steps, _) = project.graph().history_steps();
    let request = serde_json::from_value(json!({
        "tool": "rename_track", "track_id": track_id.to_string(), "name": "  Live drums\t",
    }))
    .unwrap();
    assert_eq!(request, rename(track_id, "  Live drums\t"));

    let reply = edit(&mut project, request).unwrap();
    let wire = json!({
        "tool": "rename_track", "track_id": track_id.to_string(), "name": "Live drums", "changed": true,
    });
    assert_eq!(serde_json::to_value(&reply).unwrap(), wire);
    assert_eq!(serde_json::from_value::<EditResponse>(wire).unwrap(), reply);
    let after = document(&project);
    assert_ne!(before, after);
    assert_eq!(project.graph().history_steps(), (undo_steps + 1, 0));

    project.undo();
    assert_eq!(document(&project), before);
    assert_eq!(project.graph().history_steps(), (undo_steps, 1));
    project.redo();
    assert_eq!(document(&project), after);
}

#[test]
fn refused_and_unchanged_renames_preserve_document_and_redo() {
    let mut project = Project::new();
    project.ensure_master_track();
    let track = project.add_track("Drums", Uuid::nil());
    let master = project.master_track().unwrap();
    let non_track = project.root();
    let unknown = Uuid::nil();
    project.set_track_name(track, "Live drums");
    project.undo();
    project.take_notifications();
    let before = document(&project);
    let history = project.graph().history_steps();
    assert_eq!(history.1, 1);

    for (id, name, expected, code) in [
        (
            unknown,
            "New",
            AgentError::UnknownTrack { track_id: unknown },
            "unknown_track",
        ),
        (
            non_track,
            "New",
            AgentError::UnknownTrack {
                track_id: non_track,
            },
            "unknown_track",
        ),
        (
            master,
            "New",
            AgentError::TrackNameFixed { track_id: master },
            "track_name_fixed",
        ),
        (
            track,
            " \t\r\n",
            AgentError::InvalidTrackName { track_id: track },
            "invalid_track_name",
        ),
    ] {
        let error = edit(&mut project, rename(id, name)).unwrap_err();
        assert_eq!(error, expected);
        let wire = json!({ "code": code, "track_id": id.to_string() });
        assert_eq!(serde_json::to_value(&error).unwrap(), wire);
        assert_eq!(serde_json::from_value::<AgentError>(wire).unwrap(), error);
        assert_eq!(document(&project), before);
        assert_eq!(project.graph().history_steps(), history);
    }

    assert_eq!(
        edit(&mut project, rename(track, " Drums ")),
        Ok(EditResponse::RenameTrack {
            track_id: track,
            name: "Drums".into(),
            changed: false
        }),
    );
    assert_eq!(document(&project), before);
    assert_eq!(project.graph().history_steps(), history);
    assert!(project.take_notifications().is_empty());
    project.redo();
    assert_eq!(project.track_name(track), "Live drums");
}

#[test]
fn rename_refuses_to_join_a_pending_transaction() {
    let mut project = Project::new();
    let track = project.add_track("Drums", Uuid::nil());
    let before = document(&project);
    let (undo_steps, _) = project.graph().history_steps();
    project.graph_mut().begin_transaction();
    project.set_track_muted(track, true);
    let pending = document(&project);

    let error = edit(&mut project, rename(track, "New")).unwrap_err();
    assert_eq!(error, AgentError::EditInProgress);
    assert_eq!(
        serde_json::to_value(error).unwrap(),
        json!({ "code": "edit_in_progress" })
    );
    assert_eq!(document(&project), pending);
    assert_eq!(project.graph().history_steps(), (undo_steps, 0));
    assert!(project.graph().is_in_transaction());

    project.graph_mut().commit_transaction();
    assert_eq!(project.graph().history_steps(), (undo_steps + 1, 0));
    project.undo();
    assert_eq!(document(&project), before);
}

#[test]
fn rename_rejects_malformed_uuid_and_unknown_fields() {
    for input in [
        json!({ "tool": "rename_track", "track_id": "Drums", "name": "New" }),
        json!({ "tool": "rename_track", "track_id": Uuid::nil().to_string(), "name": "New", "extra": true }),
    ] {
        assert!(serde_json::from_value::<EditRequest>(input).is_err());
    }
}

#[path = "agent_read_tools.rs"]
mod read_tools;
