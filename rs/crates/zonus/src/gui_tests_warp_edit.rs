//! Warp markers edited in a clip's band, driven as the app is: pointer events into the lanes (a
//! drag, ⇧-click, a double click) and the at-mouse verbs with the pointer over a clip.

use super::*;

/// The corpus project open, snap off, zoomed in until its first audio clip is a few hundred pixels
/// wide (it is 56 at the default zoom), and that clip with the lanes' origin.
fn open(f: &mut Fixture, copy: &std::path::Path) -> (zonus_box::Uuid, zonus_ui::Rect) {
    f.with(|a, _| a.open_path(copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.app.view.set_snap_enabled(false);
    f.app.view.set_zoom_x(f.app.view.zoom_x() * 8.0);
    f.with(|a, h| a.show_arrangement(h.ui()));
    f.deliver();
    let p = &f.app.session.project;
    let clip = (p.tracks().into_iter())
        .find_map(|t| p.clip_ids(t).first().copied())
        .expect("an audio clip");
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    (clip, f.h.ui.rect(lanes).unwrap())
}

/// The clip's band as the lanes draw it now.
fn band(f: &mut Fixture, clip: zonus_box::Uuid) -> Option<zonus_app_core::warp_band::WarpBand> {
    let scene = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    (scene.clips.iter())
        .find(|c| c.id == clip)
        .and_then(|c| c.warp.clone())
}

fn dsts(f: &Fixture, clip: zonus_box::Uuid) -> Vec<i64> {
    (f.app.session.project.warp_markers(clip).iter())
        .filter(|m| !m.automatic)
        .map(|m| m.dst)
        .collect()
}

/// A marker at the clip's middle, by the playhead verb.
fn marker_in_the_middle(f: &mut Fixture, clip: zonus_box::Uuid) {
    let p = &f.app.session.project;
    let b = p.graph().get_box(clip).unwrap();
    let tc = p.time_conv();
    let mid = zonus_model::boxtime::start(b, &tc) + zonus_model::boxtime::length(b, &tc) / 2;
    f.app.view.select_clip(clip);
    f.app.audio.transport().set_position(mid);
    f.command(commands::ADD_WARP_MARKER);
    f.with(|a, h| a.show_arrangement(h.ui()));
    f.deliver();
}

#[test]
fn a_marker_dragged_in_its_band_previews_moves_once_and_one_undo_takes_it_back() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "warp-drag") else {
        return;
    };
    let mut f = Fixture::new();
    let (clip, o) = open(&mut f, &copy);
    marker_in_the_middle(&mut f, clip);
    let before = dsts(&f, clip);
    assert_eq!(before.len(), 1);
    let b = band(&mut f, clip).expect("a band");
    let from = zonus_ui::Point::new(o.x + b.marks[0].x, o.y + b.y + b.h / 2.0);
    let to = zonus_ui::Point::new(from.x + 30.0, from.y);
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    assert!(
        f.app.arrangement.warp_drag.is_some(),
        "the press grabbed it"
    );
    f.h.move_to(to);
    f.deliver();
    assert_eq!(dsts(&f, clip), before, "a drag only previews");
    let shown = band(&mut f, clip).unwrap();
    assert!(
        (shown.marks[0].x - (b.marks[0].x + 30.0)).abs() <= 1.0 && shown.marks[0].active,
        "the band shows it where it would land: {} from {}",
        shown.marks[0].x,
        b.marks[0].x
    );
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let after = dsts(&f, clip);
    assert!(
        after.len() == 1 && after[0] > before[0],
        "moved later: {before:?} -> {after:?}"
    );
    assert!(f.app.arrangement.warp_drag.is_none());
    f.command(commands::UNDO);
    assert_eq!(dsts(&f, clip), before, "one undo takes it back");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn shift_in_the_band_adds_and_removes_and_a_double_click_removes() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "warp-shift") else {
        return;
    };
    let mut f = Fixture::new();
    let (clip, o) = open(&mut f, &copy);
    marker_in_the_middle(&mut f, clip);
    let b = band(&mut f, clip).expect("a band");
    let on = zonus_ui::Point::new(o.x + b.marks[0].x, o.y + b.y + b.h / 2.0);
    let beside = zonus_ui::Point::new(on.x - 40.0, on.y);
    let shift_click = |f: &mut Fixture, at| {
        f.h.hold(zonus_ui::Modifiers {
            shift: true,
            ..Default::default()
        });
        f.h.click(at);
        f.h.release_modifiers();
        f.deliver();
    };
    shift_click(&mut f, beside);
    assert_eq!(dsts(&f, clip).len(), 2, "⇧ beside a marker adds one");
    shift_click(&mut f, on);
    assert_eq!(dsts(&f, clip).len(), 1, "⇧ on a marker removes it");
    let left = band(&mut f, clip).unwrap();
    let at = zonus_ui::Point::new(o.x + left.marks[0].x, on.y);
    f.h.double_click(at);
    f.deliver();
    assert!(dsts(&f, clip).is_empty(), "a double click removes it");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_at_mouse_verbs_add_and_delete_under_the_pointer() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "warp-mouse") else {
        return;
    };
    let mut f = Fixture::new();
    let (clip, o) = open(&mut f, &copy);
    let p = &f.app.session.project;
    let scene = f.app.arrangement.lanes_scene(p, &f.app.view);
    let c = (scene.clips.iter()).find(|c| c.id == clip).unwrap().clone();
    let at = zonus_ui::Point::new(o.x + c.x + c.w / 2.0, o.y + c.y + c.h * 0.85);
    f.h.move_to(at);
    f.deliver();
    f.command(commands::ADD_WARP_MARKER_AT_MOUSE);
    assert_eq!(dsts(&f, clip).len(), 1, "added under the pointer");
    let b = band(&mut f, clip).expect("a band");
    assert!(
        (b.marks[0].x - (c.x + c.w / 2.0)).abs() <= 1.0,
        "where the pointer is: {} against {}",
        b.marks[0].x,
        c.x + c.w / 2.0
    );
    f.command(commands::DELETE_WARP_MARKER_AT_MOUSE);
    assert!(dsts(&f, clip).is_empty(), "deleted under the pointer");
    assert!(f.s.alerts.is_empty(), "silent, as C++ is");
    // Greyed when they cannot run (C++ `clipUnderMouseCanWarp`, a marker within reach), and off
    // the lanes there is no mouse cursor at all.
    assert!(f.app.command_enabled(commands::ADD_WARP_MARKER_AT_MOUSE));
    assert!(
        !f.app.command_enabled(commands::DELETE_WARP_MARKER_AT_MOUSE),
        "no marker there now"
    );
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let hr = f.h.ui.rect(headers).unwrap();
    f.h.move_to(zonus_ui::Point::new(hr.x + 10.0, hr.y + 10.0));
    f.deliver();
    assert!(
        !f.app.command_enabled(commands::ADD_WARP_MARKER_AT_MOUSE),
        "off the lanes: no clip under the mouse"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn shift_on_an_unwarped_clip_puts_its_first_marker_under_the_pointer() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "warp-first") else {
        return;
    };
    let mut f = Fixture::new();
    let (clip, o) = open(&mut f, &copy);
    assert!(dsts(&f, clip).is_empty());
    let p = &f.app.session.project;
    let scene = f.app.arrangement.lanes_scene(p, &f.app.view);
    let c = (scene.clips.iter()).find(|c| c.id == clip).unwrap().clone();
    assert!(c.warp.is_none(), "nothing drawn on a clip nobody warped");
    let x = c.x + c.w / 3.0;
    let band_y = c.y + 2.0 + zonus_app_core::warp_band::BAND_TOP + 5.0;
    f.h.hold(zonus_ui::Modifiers {
        shift: true,
        ..Default::default()
    });
    f.h.click(zonus_ui::Point::new(o.x + x, o.y + band_y));
    f.h.release_modifiers();
    f.deliver();
    assert_eq!(
        dsts(&f, clip).len(),
        1,
        "⇧ in the empty band adds the first"
    );
    let b = band(&mut f, clip).expect("drawn now");
    assert!(
        (b.marks[0].x - x).abs() <= 1.0,
        "under the pointer: {} against {x}",
        b.marks[0].x
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_take_in_its_fold_has_a_band_and_its_marker_drags_in_the_takes_frame() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "warp-take") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let cg = {
        let p = &f.app.session.project;
        (p.tracks().iter())
            .flat_map(|t| p.comp_group_ids(*t))
            .next()
            .unwrap()
    };
    f.app.session.project.set_comp_expanded(cg, true);
    f.app.view.set_snap_enabled(false);
    f.app.view.set_zoom_x(f.app.view.zoom_x() * 4.0);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let takes = f.app.session.project.take_ids(cg);
    let s = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    let t = (s.clips.iter())
        .filter(|c| takes.contains(&c.id) && c.x >= 0.0)
        .max_by(|a, b| a.w.total_cmp(&b.w))
        .expect("a take on screen")
        .clone();
    assert!(t.w > 120.0, "wide enough to edit: {}", t.w);
    // ⌥ over the take's body slides it: the holding hand (C++ `hoverCursorAt`).
    let (bx, by) = (t.x + t.w / 2.0, t.y + t.h - 6.0);
    let (a, p) = (&f.app.arrangement, &f.app.session.project);
    assert_eq!(
        a.lane_cursor(p, &f.app.view, bx, by, false, true),
        zonus_app_core::lane_cursor::LaneCursor::Grab
    );
    // ⇧ in the take's band: the first marker, on the take, where the pointer is.
    let x = t.x + t.w / 2.0;
    let at = zonus_ui::Point::new(
        o.x + x,
        o.y + t.y + 2.0 + zonus_app_core::warp_band::BAND_TOP + 5.0,
    );
    f.h.hold(zonus_ui::Modifiers {
        shift: true,
        ..Default::default()
    });
    f.h.click(at);
    f.h.release_modifiers();
    f.deliver();
    assert_eq!(dsts(&f, t.id).len(), 1, "a marker on the take");
    let b = band(&mut f, t.id).expect("the take draws its band");
    assert!(
        (b.marks[0].x - x).abs() <= 1.0,
        "under the pointer, in the take's frame: {} against {x}",
        b.marks[0].x
    );
    // Dragged by its diamond: previewed in the fold, moved on the release.
    let before = dsts(&f, t.id);
    let to = zonus_ui::Point::new(at.x + 25.0, at.y);
    // Past the double-click interval: a second press there would otherwise remove it.
    f.h.advance(std::time::Duration::from_secs(1));
    f.h.press(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    assert!(
        f.app.arrangement.warp_drag.is_some(),
        "grabbed, not a take edit"
    );
    f.h.move_to(to);
    f.deliver();
    let shown = band(&mut f, t.id).unwrap();
    assert!(
        (shown.marks[0].x - (x + 25.0)).abs() <= 1.0,
        "previewed: {} against {}",
        shown.marks[0].x,
        x + 25.0
    );
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let after = dsts(&f, t.id);
    assert!(after[0] > before[0], "moved later: {before:?} -> {after:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_cursor_says_what_a_press_in_the_band_would_do() {
    use zonus_app_core::lane_cursor::LaneCursor as C;
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "warp-cursor") else {
        return;
    };
    let mut f = Fixture::new();
    let (clip, _) = open(&mut f, &copy);
    marker_in_the_middle(&mut f, clip);
    let b = band(&mut f, clip).expect("a band");
    let (on, y) = (b.marks[0].x, b.y + b.h / 2.0);
    let beside = on - 40.0;
    let a = &f.app.arrangement;
    let p = &f.app.session.project;
    let at = |x: f32, y: f32, tool: bool| a.lane_cursor(p, &f.app.view, x, y, tool, false);
    assert_eq!(at(on, y, false), C::Sideways, "a marker drags sideways");
    assert_eq!(at(on, y, true), C::RemovePoint, "⇧ on a marker removes it");
    assert_eq!(at(beside, y, true), C::AddPoint, "⇧ off one adds");
    assert_eq!(
        at(beside, b.bottom - 4.0, false),
        C::Grab,
        "the body moves the clip"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Over a warp band ⇧ shows the point tool's own cursors, the diamond with a plus off a marker
/// and a minus on one (C++ `EditToolCursors`), and the cursor follows ⇧ with the mouse still.
#[test]
fn shift_over_the_band_shows_the_point_tools_cursor_with_the_mouse_still() {
    use zonus_ui::CursorIcon as I;
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "warp-shift-cursor") else {
        return;
    };
    let mut f = Fixture::new();
    let (clip, o) = open(&mut f, &copy);
    marker_in_the_middle(&mut f, clip);
    let b = band(&mut f, clip).expect("a band");
    let y = o.y + b.y + b.h / 2.0;
    let shift = zonus_ui::Modifiers {
        shift: true,
        ..Default::default()
    };
    let mut seen = Vec::new();
    for x in [b.marks[0].x - 40.0, b.marks[0].x] {
        f.h.move_to(zonus_ui::Point::new(o.x + x, y));
        f.deliver();
        let before = f.h.ui.cursor(f.h.window);
        f.h.hold(shift);
        f.deliver();
        let held = f.h.ui.cursor(f.h.window);
        f.h.release_modifiers();
        f.deliver();
        seen.push((before, held, f.h.ui.cursor(f.h.window)));
    }
    assert_eq!(
        seen,
        [
            (I::Grab, I::AddPoint, I::Grab),
            (I::EwResize, I::RemovePoint, I::EwResize)
        ],
        "(before, with ⇧, after) off a marker, then on one"
    );
    let _ = std::fs::remove_dir_all(dir);
}
