//! Send cables (C++ `sendcable`): which sends a drop makes, the verdict a target shows, what it
//! says, and a press that moves less than the slack staying a click.

use zonus_app_core::send_cable::{CableDrag, Source};
use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::sendroute::Verdict;

fn tracks() -> (Project, Uuid, Uuid, Uuid, Uuid) {
    let mut p = Project::new();
    let a = p.add_track("Vox", Uuid::nil());
    let b = p.add_track("Gtr", Uuid::nil());
    let c = p.add_track("Keys", Uuid::nil());
    let r = p.add_track("Reverb", Uuid::nil());
    (p, a, b, c, r)
}

#[test]
fn a_cable_from_the_green_half_sends_from_its_track_and_from_the_blue_into_it() {
    let (mut p, a, _, _, r) = tracks();
    let send = Source::pulled_from(a, false, &[]);
    assert_eq!(send.routes(r), vec![(a, r)]);
    assert_eq!(send.label(&p, r), "Vox \u{2192} Reverb");
    assert_eq!(send.chip_text(&p), "Vox \u{2192}");
    let receive = Source::pulled_from(r, true, &[]);
    assert_eq!(
        receive.routes(a),
        vec![(a, r)],
        "the track dropped on sends"
    );
    assert_eq!(receive.chip_text(&p), "\u{2192} Reverb");

    assert_eq!(send.drop_on(&mut p, r, true), 1);
    let s = &p.sends(a)[0];
    assert_eq!((s.target, s.tap), (r, 1), "⌥: pre-fader");
    assert_eq!(
        send.verdict(&p, r),
        Verdict::Duplicate,
        "a second is refused"
    );
    assert!(
        send.label(&p, r).starts_with('\u{2715}'),
        "{}",
        send.label(&p, r)
    );
    assert_eq!(
        send.verdict(&p, a),
        Verdict::Itself,
        "a cable of one onto itself says why"
    );
}

#[test]
fn a_selection_speaks_for_all_of_it_and_leaves_out_its_own_target() {
    let (mut p, a, b, c, r) = tracks();
    let sel = [a, b, c];
    let s = Source::pulled_from(b, false, &sel);
    assert_eq!(s.members(), sel.to_vec());
    assert_eq!(
        Source::pulled_from(r, false, &sel).members(),
        vec![r],
        "not in it: alone"
    );
    assert_eq!(
        s.routes(c),
        vec![(a, c), (b, c)],
        "onto its own third: the other two"
    );
    assert_eq!(s.label(&p, r), "3 tracks \u{2192} Reverb");
    p.add_send(a, r, 1.0, false, 0.0, Default::default());
    assert_eq!(s.label(&p, r), "2 of 3 tracks \u{2192} Reverb");
    let before = p.graph().history_mark().depth;
    assert_eq!(s.drop_on(&mut p, r, false), 2);
    assert_eq!(p.graph().history_mark().depth, before + 1, "one undo step");
}

#[test]
fn a_press_is_a_click_until_it_moves_past_the_slack() {
    let (p, a, _, _, r) = tracks();
    let mut d = CableDrag::arm(&p, Source::pulled_from(a, false, &[]), 10.0, 10.0);
    assert!(!d.drag_to(&p, 13.0, 12.0, Some(a)), "3.6 px: still a click");
    assert!(d.scene(&[]).is_none());
    assert!(d.drag_to(&p, 10.0, 40.0, Some(r)));
    assert!(d.allows(r) && !d.allows(a), "{:?}", d.allowed);
    let s = d.scene(&[(a, 0.0, 80.0), (r, 80.0, 80.0)]).unwrap();
    assert_eq!(s.label.as_deref(), Some("Vox \u{2192} Reverb"));
    assert!(!s.targets[0].allowed && s.targets[1].allowed && s.targets[1].hovered);
}

#[test]
fn a_cable_seen_from_another_view_is_the_same_cable_moved_by_their_offset() {
    let mut p = Project::new();
    p.ensure_master_track();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    let mut c = CableDrag::arm(&p, Source::pulled_from(a, false, &[]), 10.0, 20.0);
    c.drag_to(&p, 60.0, 90.0, Some(b));
    // Seen from a view whose origin is 100 left and 400 above this one's.
    let seen = c.moved_by(100.0, 400.0);
    assert_eq!((seen.from, seen.at), ((110.0, 420.0), (160.0, 490.0)));
    assert_eq!(
        (seen.started, seen.hover.as_ref().map(|h| h.0)),
        (true, Some(b)),
        "the same cable: started, over the same track"
    );
    assert_eq!(seen.source, c.source);
}
