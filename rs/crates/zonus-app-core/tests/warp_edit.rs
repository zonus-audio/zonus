//! Warp markers edited by hand (C++ `handleWarpToolClick`, the warp drag, `addWarpMarkerAtMouse`):
//! the drag previews and touches the model once, a double click removes, the at-mouse verbs act on
//! the clip under the pointer and stay silent.

use zonus_app_core::commands as cmd;
use zonus_app_core::time_pitch::{self as tp, Outcome};
use zonus_app_core::warp_edit::{self, WarpDrag, WarpTarget};
use zonus_box::Uuid;
use zonus_model::project::{ClipInput, Project};

const SR: i64 = 48000;

/// A two-second clip at 1 s with a hand-placed marker half a second in.
fn fx() -> (Project, Uuid) {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    let track = p.add_track("One", Uuid::nil());
    let clip = p.add_clip(
        track,
        &ClipInput {
            name: "take".into(),
            start: SR,
            length: 2 * SR,
            media: "take.wav".into(),
            ..Default::default()
        },
        "take.wav",
    );
    p.note_media_length("take.wav", Some(10 * SR));
    assert!(p.add_warp_marker_at_output(clip, SR / 2) >= 0);
    p.graph_mut().clear_history();
    (p, clip)
}

#[test]
fn a_drag_previews_and_one_release_moves_it_as_one_step() {
    let (mut p, clip) = fx();
    let on = WarpTarget {
        clip,
        marker: Some(0),
    };
    assert!(
        WarpDrag::press(&p, WarpTarget { marker: None, ..on }).is_none(),
        "off a marker"
    );
    let mut d = WarpDrag::press(&p, on).expect("grabbed");
    assert_eq!(d.orig, SR / 2);
    d.preview = SR;
    assert_eq!(p.warp_markers(clip)[0].dst, SR / 2, "the model untouched");
    assert_eq!(d.markers(&p)[0].dst, SR, "the preview has it moved");
    assert!(d.release(&mut p));
    assert_eq!(p.warp_markers(clip)[0].dst, SR);
    p.graph_mut().undo();
    assert_eq!(p.warp_markers(clip)[0].dst, SR / 2, "one undo step");
    let d = WarpDrag::press(&p, on).unwrap();
    assert!(!d.release(&mut p), "not moved: nothing to undo");
}

#[test]
fn a_double_click_on_a_marker_removes_it() {
    let (mut p, clip) = fx();
    assert!(!warp_edit::double_click(
        &mut p,
        WarpTarget { clip, marker: None }
    ));
    assert!(warp_edit::double_click(
        &mut p,
        WarpTarget {
            clip,
            marker: Some(0)
        }
    ));
    assert_eq!(p.hand_placed_warp_marker_count(clip), 0);
}

#[test]
fn the_at_mouse_verbs_act_on_the_clip_under_the_pointer_and_stay_silent() {
    let (mut p, clip) = fx();
    let add = cmd::ADD_WARP_MARKER_AT_MOUSE;
    let del = cmd::DELETE_WARP_MARKER_AT_MOUSE;
    assert_eq!(
        tp::at_mouse(cmd::ADD_WARP_MARKER, &mut p, Some(clip), Some(0), 10),
        None
    );
    assert_eq!(
        tp::at_mouse(add, &mut p, None, Some(SR), 10),
        Some(Outcome::Nothing),
        "no clip"
    );
    // One and a half seconds on the timeline: a second into the clip.
    let at = SR + SR;
    assert_eq!(
        tp::at_mouse(add, &mut p, Some(clip), Some(at), 10),
        Some(Outcome::Edited)
    );
    assert_eq!(p.hand_placed_warp_marker_count(clip), 2);
    assert_eq!(
        tp::at_mouse(del, &mut p, Some(clip), Some(at + SR / 4), 10),
        Some(Outcome::Nothing)
    );
    assert_eq!(
        tp::at_mouse(del, &mut p, Some(clip), Some(at + 5), 10),
        Some(Outcome::Edited)
    );
    assert_eq!(p.hand_placed_warp_marker_count(clip), 1);
}
