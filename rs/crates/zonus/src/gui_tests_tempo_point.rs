//! A tempo point's editor driven as the app is: a right-click on the point opens it at the point,
//! its fields typed and Apply moves and retimes the point as one undo step; a right-click on the
//! lane's empty space still opens the lane's menu.

use super::*;

#[test]
fn a_tempo_points_right_click_opens_its_editor_and_apply_moves_it() {
    let mut f = Fixture::new();
    f.app.session.project.add_tempo_point(8.0, 140.0, true);
    f.with(|a, h| a.after_tempo_edit(h.ui()));
    f.deliver();
    let lane = f.app.views[0].1.arrangement.as_ref().unwrap().tempo;
    let r = f.h.ui.rect(lane).unwrap();
    let scene = f
        .app
        .arrangement
        .tempo_scene(&f.app.session.project, &f.app.view, r.h);
    let dot = scene
        .dots
        .iter()
        .find(|d| d.index == 1)
        .expect("the second point")
        .clone();
    f.h.right_click(zonus_ui::Point::new(r.x + dot.x, r.y + dot.y));
    f.deliver();
    assert!(
        f.h.access()
            .find(Role::Dialog, Some("Tempo point"))
            .is_some(),
        "its editor, not the lane's menu"
    );
    // The fields as the editor holds them: position first, then the BPM.
    let mid = |r: zonus_ui::Rect| zonus_ui::Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    // The editor's own fields: another panel's (the Inspector's name) may be in the tree too.
    let dialog =
        f.h.access()
            .find(Role::Dialog, Some("Tempo point"))
            .and_then(|n| n.bounds)
            .unwrap();
    let inside = |r: &zonus_ui::Rect| dialog.contains(zonus_ui::Point::new(r.x + 1.0, r.y + 1.0));
    let fields: Vec<_> =
        f.h.access()
            .all(Role::TextInput)
            .into_iter()
            .filter_map(|n| n.bounds)
            .filter(inside)
            .collect();
    assert_eq!(fields.len(), 2, "position and BPM");
    // A click selects the field's text (select-all on focus): typing replaces it.
    f.h.click(mid(fields[1]));
    f.h.type_text("96.5");
    f.h.click(mid(fields[0]));
    f.h.type_text("5:2:480");
    f.h.click_on(Role::Button, Some("Apply"));
    f.deliver();
    let pt = f.app.session.project.tempo_map().points()[1];
    assert_eq!((pt.beat, pt.bpm), (17.5, 96.5), "moved and retimed");
    assert!(
        f.h.access()
            .find(Role::Dialog, Some("Tempo point"))
            .is_none(),
        "closed"
    );

    f.command(commands::UNDO);
    let pt = f.app.session.project.tempo_map().points()[1];
    assert_eq!((pt.beat, pt.bpm), (8.0, 140.0), "one undo step");
}

/// ⇧ over the tempo and marker lanes shows the point tool's cursors with the mouse still (C++
/// `TempoLane::getMouseCursor`, `MarkerLane::getMouseCursor`): add off a point, remove on one, and
/// nothing on the tempo map's anchor, which cannot go; a region's edge drags sideways without it.
#[test]
fn shift_over_the_tempo_and_marker_lanes_shows_the_point_tools_cursor() {
    use zonus_ui::CursorIcon as I;
    let mut f = Fixture::new();
    f.app.session.project.add_tempo_point(8.0, 140.0, true);
    let sr = f.app.session.project.sample_rate() as i64;
    f.app.session.project.add_marker(2 * sr, "Verse", 0, 4 * sr);
    f.with(|a, h| a.after_tempo_edit(h.ui()));
    if f.app.views[0]
        .1
        .arrangement
        .as_ref()
        .unwrap()
        .markers
        .is_none()
    {
        f.command(commands::SHOW_MARKERS);
    }
    f.with(|a, h| a.show_arrangement(h.ui()));
    f.deliver();
    let panel = f.app.views[0].1.arrangement.as_ref().unwrap();
    let (tempo, markers) = (panel.tempo, panel.markers.expect("the marker lane shown"));
    let r = f.h.ui.rect(tempo).unwrap();
    let scene = (f.app.arrangement).tempo_scene(&f.app.session.project, &f.app.view, r.h);
    let dot = |i: usize| scene.dots.iter().find(|d| d.index == i).unwrap().clone();
    let (anchor, second) = (dot(0), dot(1));
    let m = f.h.ui.rect(markers).unwrap();
    let region = (f.app.arrangement).marker_scene(&f.app.session.project, &f.app.view);
    let mark = region
        .marks
        .iter()
        .find(|k| k.region)
        .expect("the region")
        .clone();
    let shift = zonus_ui::Modifiers {
        shift: true,
        ..Default::default()
    };
    let mut seen = Vec::new();
    for at in [
        zonus_ui::Point::new(r.x + second.x, r.y + second.y),
        zonus_ui::Point::new(r.x + (anchor.x + second.x) / 2.0, r.y + 2.0),
        zonus_ui::Point::new(r.x + anchor.x.max(1.0), r.y + anchor.y),
        zonus_ui::Point::new(m.x + mark.x0, m.y + m.h / 2.0),
        zonus_ui::Point::new(m.x + (mark.x0 + mark.x1) / 2.0, m.y + m.h / 2.0),
        zonus_ui::Point::new(m.x + mark.x1 + 40.0, m.y + m.h / 2.0),
    ] {
        f.h.move_to(at);
        f.deliver();
        let before = f.h.ui.cursor(f.h.window);
        f.h.hold(shift);
        f.deliver();
        seen.push((before, f.h.ui.cursor(f.h.window)));
        f.h.release_modifiers();
        f.deliver();
    }
    assert_eq!(
        seen,
        [
            (I::Default, I::RemovePoint),
            (I::Default, I::AddPoint),
            (I::Default, I::Default),
            (I::EwResize, I::RemovePoint),
            (I::Default, I::RemovePoint),
            (I::Default, I::AddPoint),
        ],
        "(before, with ⇧): a tempo point, empty tempo lane, the anchor; a region's edge, its body, \
         empty marker lane"
    );
}
