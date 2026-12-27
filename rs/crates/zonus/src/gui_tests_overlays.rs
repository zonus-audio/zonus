//! An envelope drawn over the clips, driven as the app is (C++ `AutomationLane` as an overlay): its
//! name plate opens the lane's menu on a press of either button, a point on its line drags the
//! envelope and leaves the clip under it where it was.

use super::*;
use zonus_app_core::envelope_menu::EnvelopeMenuKind;
use zonus_model::automation_curve::AutomationPoint;
use zonus_model::schema::key;

#[test]
fn an_overlays_plate_opens_its_menu_and_its_point_drags_the_envelope_not_the_clip() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "overlay") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let lane = {
        f.with(|a, h| a.refresh_arrangement(h.ui()));
        f.app.arrangement.lanes()[0]
    };
    let track = f.app.arrangement.rows.tracks[lane.index].id;
    let p = &mut f.app.session.project;
    let rate = p.time_conv().rate() as i64;
    let pan = p.add_automation_lane(track, key::PAN);
    p.set_automation_lane_in_track(pan, true);
    let pt = |pos, value| AutomationPoint {
        pos,
        value,
        curve: 0,
        tension: 0.0,
    };
    p.set_automation_points(pan, vec![pt(0, 0.0), pt(rate, 0.0), pt(3 * rate, 0.0)]);
    let clip = p.clip_ids(track)[0];
    let start = |f: &Fixture| {
        let b = f.app.session.project.graph().get_box(clip).unwrap();
        b.get(key::START_SEC).to_double()
    };
    let was = start(&f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let top = (f64::from(lane.top) - f.app.arrangement.scroll_y) as f32;
    // A look at the plate and the line over the clip, when asked for.
    let main = f.app.main_window().unwrap();
    f.h.frame();
    snapshot_window_into(&mut f, main, "ZONUS_OVERLAY_SNAPSHOT", "");

    // The plate, pinned 4 px in from the left, 2 px under the lane's top: a left press opens the
    // lane's menu.
    f.h.advance(std::time::Duration::from_millis(600));
    f.h.click(zonus_ui::Point::new(o.x + 12.0, o.y + top + 8.0));
    f.deliver();
    assert_eq!(
        f.app.envelope_menu,
        Some((pan, EnvelopeMenuKind::Lane)),
        "the plate opened the lane's menu"
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();

    // The point at 1 s, on the clip: dragged up, the envelope moves and the clip does not.
    let (scene, _) = f
        .app
        .arrangement
        .envelopes(&f.app.session.project, &f.app.view);
    let e = scene.envelopes.iter().find(|e| e.lane == pan).unwrap();
    let node = e.nodes[1];
    assert!(
        f.app
            .arrangement
            .clip_at(&f.app.session.project, &f.app.view, node.x, e.y + node.y)
            .is_some(),
        "the point lies over the clip"
    );
    let from = zonus_ui::Point::new(o.x + node.x, o.y + e.y + node.y);
    f.h.advance(std::time::Duration::from_millis(600));
    f.h.drag(from, zonus_ui::Point::new(from.x, from.y - 20.0), 4);
    f.deliver();
    let moved = f.app.session.project.automation_points(pan)[1];
    assert!(moved.value > 0.0, "the point went up: {}", moved.value);
    assert_eq!(start(&f), was, "the clip stayed where it was");
    let _ = std::fs::remove_dir_all(dir);
}
