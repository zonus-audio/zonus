//! The routing matrix panel driven as the app is (lane J): View ▸ Routing Matrix shows it; an
//! empty cell makes a send; its level drags live and commits once; the wheel trims it live and
//! commits once it rests; a right-click opens the send's menu, whose Delete removes it.

use super::*;
use zonus_app_core::send_matrix::cell_buttons;
use zonus_box::Uuid;

use super::mixer::{snapshot_if_asked, tall};

/// The routing corpus project, tall, with the matrix shown: its view's origin, and two tracks
/// with no send between them (row of the first, column of the second).
fn fixture(tag: &str) -> Option<(PathBuf, Fixture, zonus_ui::Point, usize, usize)> {
    let (dir, copy) = corpus_copy("routing.zproj", tag)?;
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.command(commands::SHOW_SEND_MATRIX);
    f.deliver();
    f.deliver();
    assert!(
        f.app
            .model
            .layout
            .is_shown(zonus_app_core::dock_layout::SEND_MATRIX),
        "shown"
    );
    let view = f.app.views[0].1.matrix.as_ref().expect("the panel").view;
    let o = f.h.ui.rect(view).expect("laid out").origin();
    let p = &f.app.session.project;
    let m = &f.app.routing_views.edit;
    // The first empty cell of a track row, in a track column.
    for (r, row) in m.rows().iter().enumerate() {
        for (c, col) in m.grid().columns.iter().enumerate() {
            let zonus_app_core::send_matrix::ColumnKind::Track(dst) = col.kind else {
                continue;
            };
            if row.group.is_none() && dst != row.track && m.sends_in(p, r, c).is_empty() {
                return Some((dir, f, o, r, c));
            }
        }
    }
    panic!("no empty cell among {} rows", m.rows().len())
}

fn centre(o: zonus_ui::Point, r: zonus_app_core::geometry::Rect) -> zonus_ui::Point {
    zonus_ui::Point::new(o.x + (r.x + r.w / 2) as f32, o.y + (r.y + r.h / 2) as f32)
}

fn sends(f: &Fixture, track: Uuid) -> Vec<zonus_model::project::TrackSend> {
    f.app.session.project.sends(track)
}

#[test]
fn an_empty_cell_makes_a_send_whose_level_drags_live_wheels_and_deletes() {
    let Some((dir, mut f, o, row, col)) = fixture("matrix") else {
        return;
    };
    let track = f.app.routing_views.edit.rows()[row].track;
    let before = sends(&f, track).len();
    let cell = f.app.routing_views.edit.grid().cell_bounds(row, col);
    f.h.click(centre(o, cell));
    f.deliver();
    let after = sends(&f, track);
    assert_eq!(after.len(), before + 1, "a send made");
    let index = after.len() - 1;
    assert_eq!(after[index].gain, 1.0, "at unity");
    snapshot_if_asked(&mut f, "-matrix");
    // The column names stand upright over their columns, as C++ turned them (bottom to top).
    {
        use zonus_app_ui::send_matrix_paint::{Align, Step, steps};
        let scene = zonus_app_core::send_matrix_scene::scene(
            &f.app.routing_views.edit,
            &f.app.session.project,
        );
        let st = steps(f.h.ui.theme(), &scene, 1000.0, 1000.0);
        let upright: Vec<&str> = st
            .steps
            .iter()
            .filter_map(|s| match s {
                Step::Text(i, _, Align::Upward) => Some(st.texts[*i].text.as_str()),
                _ => None,
            })
            .collect();
        let names: Vec<&str> = scene.columns.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(upright, names, "every column's name, upright");
    }

    // The level dragged down 40 px: heard, not written, then written once.
    let level = centre(o, cell_buttons(cell).level);
    let to = zonus_ui::Point::new(level.x, level.y + 40.0);
    f.h.press(zonus_ui::PointerButton::Primary, level);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    let want = zonus_app_core::send_level::dragged_knob(1.0, -40, 160);
    assert_eq!(sends(&f, track)[index].gain, 1.0, "not written while held");
    let heard = f
        .app
        .audio
        .handle
        .track_params(track)
        .map(|t| t.send_live(index).0)
        .expect("a playing track");
    println!("dragged to {want}, the engine hears {heard:?}");
    assert_eq!(heard, Some(want), "heard while held");
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let got = sends(&f, track)[index].gain;
    assert!((got - want).abs() < 1e-6, "committed {got} vs {want}");

    // The wheel: live, then written once it rests.
    f.h.wheel(level, 0.0, 1.0);
    f.deliver();
    assert_eq!(sends(&f, track)[index].gain, got, "not before it rests");
    f.h.advance(std::time::Duration::from_millis(200));
    f.deliver();
    let wheeled = sends(&f, track)[index].gain;
    println!("wheeled {got} -> {wheeled}");
    assert!(wheeled > got, "a notch up raised it");
    f.command(commands::UNDO);
    assert_eq!(sends(&f, track)[index].gain, got, "one undo step");

    // A double-click on a knob puts it back: the level to 0 dB, the pan to the centre.
    f.h.double_click(level);
    f.deliver();
    assert_eq!(sends(&f, track)[index].gain, 1.0, "double-click: 0 dB");
    let pan = centre(o, cell_buttons(cell).pan);
    f.h.press(zonus_ui::PointerButton::Primary, pan);
    f.deliver();
    f.h.move_to(zonus_ui::Point::new(pan.x, pan.y - 40.0));
    f.deliver();
    f.h.release(
        zonus_ui::PointerButton::Primary,
        zonus_ui::Point::new(pan.x, pan.y - 40.0),
    );
    f.deliver();
    assert_eq!(sends(&f, track)[index].pan, 0.5, "dragged half way right");
    f.h.double_click(pan);
    f.deliver();
    assert_eq!(sends(&f, track)[index].pan, 0.0, "double-click: the centre");

    // Its menu: Delete send.
    f.h.right_click(level);
    f.deliver();
    assert!(
        matches!(
            f.app.routing_views.menu,
            Some((zonus_app_core::send_matrix_edit::MenuFor::Cell { .. }, ..))
        ),
        "the cell's menu"
    );
    f.h.click_on(Role::MenuItem, Some("Delete send"));
    f.deliver();
    assert_eq!(sends(&f, track).len(), before, "deleted");

    // A six-channel track into the stereo master: the engine's facts make 3-6 lost, and the
    // row carries the marker.
    f.app.session.project.set_track_channels(track, 6);
    f.with(|a, h| a.after_send_edit(h.ui()));
    f.deliver();
    let lost = f.app.routing_views.edit.lost_of(track);
    println!("lost on the six-channel track: {lost}");
    assert_eq!(lost, 4);
    let _ = std::fs::remove_dir_all(dir);
}
