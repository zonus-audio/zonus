//! Freezing, graph side: what refuses a freeze (`Tests_Freeze` "refusals", `Tests_TrackGroups`)
//! and the repair of a frozen flag whose render is gone.

use zonus_box::Uuid;
use zonus_model::project::{Project, SendChannels};
use zonus_model::schema::key;

#[test]
fn a_folder_a_send_target_a_vca_and_the_master_cannot_be_frozen() {
    let mut p = Project::new();
    p.ensure_master_track();
    let parent = p.add_track("Folder", Uuid::nil());
    let child = p.add_track("Inside", Uuid::nil());
    let source = p.add_track("Sender", Uuid::nil());
    let aux = p.add_track("Reverb Return", Uuid::nil());
    let vca = p.add_vca_track("VCA");
    p.set_track_parent(child, parent);
    p.add_send(source, aux, 0.5, false, 0.0, SendChannels::default());

    assert_eq!(p.can_freeze_track(source), Ok(()));
    assert_eq!(p.can_freeze_track(child), Ok(()), "inside a folder is fine");
    assert_eq!(
        p.can_freeze_track(parent).unwrap_err(),
        "\"Folder\" is a folder. Freeze the tracks inside it instead."
    );
    assert_eq!(
        p.can_freeze_track(aux).unwrap_err(),
        "\"Reverb Return\" receives a send from \"Sender\", so freezing it would record that send \
         and then play it again."
    );
    assert!(p.can_freeze_track(vca).unwrap_err().contains("VCA"));
    let master = p.master_track().unwrap();
    assert!(p.can_freeze_track(master).unwrap_err().contains("master"));
    assert!(
        p.can_freeze_track(Uuid::new_v4())
            .unwrap_err()
            .contains("not in the project")
    );
}

#[test]
fn a_frozen_flag_without_a_render_is_cleared_as_view_state() {
    let mut p = Project::new();
    let kept = p.add_track("Kept", Uuid::nil());
    let gone = p.add_track("Gone", Uuid::nil());
    p.add_track("Live", Uuid::nil());
    p.set_track_frozen(kept, true);
    p.set_track_frozen(gone, true);
    assert_eq!(p.restore_frozen_tracks(|t| t == kept), 1);
    assert!(p.is_track_edit_locked(kept), "restored: locked");
    let flag = |p: &Project, t| p.track_box(t).unwrap().get(key::FROZEN).to_bool();
    assert!(!flag(&p, gone) && !p.is_track_edit_locked(gone));
    p.undo();
    assert!(
        !flag(&p, gone),
        "the repair is no undo step: the undo took the freeze of `gone`, not the repair"
    );
    assert!(flag(&p, kept));
}
