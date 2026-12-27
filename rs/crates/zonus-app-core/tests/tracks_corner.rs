//! The corner above the arrangement's header column (C++ `ArrangementPanel`'s hidden-tracks
//! control and layout menu): what it says, the peek, and the layout menu's verbs.

use zonus_app_core::track_layout_menu::{self as tlm, Choice};
use zonus_app_core::tracks_corner::{self as tc, BASE};
use zonus_app_core::view_state::{View, ViewState};
use zonus_box::Uuid;
use zonus_model::project::{Project, TrackView};
use zonus_model::track_layouts::Scope;

fn fx() -> (Project, ViewState, Uuid, Uuid) {
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    let a = p.add_track("One", Uuid::nil());
    let b = p.add_track("Two", Uuid::nil());
    (p, ViewState::default(), a, b)
}

#[test]
fn the_corner_names_the_layout_and_counts_the_hidden_tracks_it_peeks_at() {
    let (mut p, mut v, a, _) = fx();
    let c = tc::corner(&p, &v);
    assert_eq!(
        (c.layout.as_str(), c.named, c.hidden),
        ("Tracks", false, None)
    );
    assert!(!tc::toggle_peek(&p, &mut v), "nothing hidden: no peek");
    p.set_tracks_hidden(&[a], TrackView::Arrangement, true);
    assert_eq!(tc::corner(&p, &v).hidden.as_deref(), Some("1 hidden"));
    assert!(tc::toggle_peek(&p, &mut v));
    assert!(v.is_showing_hidden(View::Arrangement));
    let c = tc::corner(&p, &v);
    assert_eq!((c.hidden.as_deref(), c.peeking), (Some("hiding 1"), true));
    assert!(tc::toggle_peek(&p, &mut v));
    assert!(!v.is_showing_hidden(View::Arrangement), "put away again");
}

#[test]
fn the_layout_menu_saves_a_new_layout_shows_renames_and_deletes_it() {
    let (mut p, _, _, _) = fx();
    // Save as new: a name offered, typed, captured and made active.
    let Choice::New(offered) = tc::perform(&mut p, BASE + tlm::SAVE_NEW) else {
        panic!("a name to type")
    };
    assert_eq!(offered, "Tracking");
    assert!(
        !tlm::save_new(&mut p, Scope::Arrangement, "   "),
        "an empty name is refused"
    );
    assert!(tlm::save_new(&mut p, Scope::Arrangement, "Overdubs"));
    assert_eq!(p.active_track_layout_name(Scope::Arrangement), "Overdubs");
    assert!(
        !tlm::save_new(&mut p, Scope::Arrangement, "Overdubs"),
        "another's name is refused"
    );
    assert_eq!(tc::corner(&p, &ViewState::default()).layout, "Overdubs");
    // The mixer's layouts are its own.
    assert!(p.track_layouts_of(Scope::Mixer).is_empty());
    // Rename, then back to the default, then the saved one again, then delete it.
    assert_eq!(
        tc::perform(&mut p, BASE + tlm::RENAME),
        Choice::Rename("Overdubs".into())
    );
    assert!(tlm::rename(&mut p, Scope::Arrangement, "Overdubs", "Edits"));
    assert_eq!(tc::perform(&mut p, BASE + tlm::DEFAULT), Choice::Done);
    assert!(p.active_track_layout_name(Scope::Arrangement).is_empty());
    assert_eq!(tc::perform(&mut p, BASE + tlm::SAVED), Choice::Done);
    assert_eq!(p.active_track_layout_name(Scope::Arrangement), "Edits");
    assert_eq!(tc::perform(&mut p, BASE + tlm::DELETE), Choice::Done);
    assert!(p.track_layouts_of(Scope::Arrangement).is_empty());
    assert!(tc::is_layout_item(BASE + tlm::DELETE) && !tc::is_layout_item(BASE + 99));
}
