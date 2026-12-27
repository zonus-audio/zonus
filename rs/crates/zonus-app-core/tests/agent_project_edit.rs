use serde_json::json;
use zonus_app_core::agent::{AgentError, edit_project};
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::automation_curve;
use zonus_model::fader_law::fader_top_gain;
use zonus_model::project::Project;
use zonus_model::schema::key;

fn project_with(name: &str) -> (Project, Uuid) {
    let mut project = Project::new();
    project.ensure_master_track();
    let track = project.add_track(name, Uuid::nil());
    (project, track)
}

fn apply(project: &mut Project, request: serde_json::Value) -> Result<bool, AgentError> {
    let request = serde_json::from_value(request).unwrap();
    edit_project(project, request, &ViewState::default()).map(|result| result.changed)
}

fn refused(result: Result<bool, AgentError>) -> bool {
    matches!(result, Err(AgentError::InvalidEdit { .. }))
}

#[test]
fn track_and_send_gain_stop_at_the_fader_top() {
    let (mut project, drums) = project_with("Drums");
    let bus = project.add_track("Bus", Uuid::nil());
    let top = fader_top_gain();
    let volume = |gain: f32| json!({"tool":"set_track_volume","track_id":drums,"gain":gain});
    assert!(apply(&mut project, volume(top)).unwrap());
    let steps = project.graph().history_steps();
    for gain in [top * 1.01, 10.0, -0.1] {
        assert!(refused(apply(&mut project, volume(gain))), "gain {gain}");
    }
    assert_eq!(project.graph().history_steps(), steps);
    assert_eq!(project.track_gain(drums), top);

    let destination = json!({"kind":"track","track_id":bus});
    let add = |gain: f32| json!({"tool":"add_send","track_id":drums,"destination":destination,"gain":gain,"pan":0});
    assert!(refused(apply(&mut project, add(4.0))));
    assert!(project.sends(drums).is_empty());
    assert!(apply(&mut project, add(top)).unwrap());
    let set = json!({"tool":"set_send","track_id":drums,"destination":destination,"gain":4.0});
    assert!(refused(apply(&mut project, set)));
    assert_eq!(project.sends(drums)[0].gain, top);
}

#[test]
fn track_controls_an_envelope_reads_are_refused() {
    let (mut project, drums) = project_with("Drums");
    let requests = [
        (
            key::GAIN,
            json!({"tool":"set_track_volume","track_id":drums,"gain":0.5}),
        ),
        (
            key::PAN,
            json!({"tool":"set_track_pan","track_id":drums,"pan":0.5}),
        ),
        (
            key::MUTED,
            json!({"tool":"set_track_mute","track_id":drums,"muted":true}),
        ),
    ];
    for (auto_key, request) in requests {
        let lane = project.add_automation_lane(drums, auto_key);
        project.add_automation_point(lane, 0, 0.25, automation_curve::LINEAR, 0.0);
        assert!(project.is_automation_reading_now(drums, auto_key));
        let before = project.graph().history_steps();
        assert!(refused(apply(&mut project, request)), "{auto_key}");
        assert_eq!(project.graph().history_steps(), before);
    }
    let solo = json!({"tool":"set_track_solo","track_id":drums,"soloed":true});
    assert!(apply(&mut project, solo).unwrap());
}
