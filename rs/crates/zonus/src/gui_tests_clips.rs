//! The smart tool, the clip commands and the clip menu, driven as the app is: pointer events and
//! keys into the lanes, the project and the engine checked after.

use super::*;
use zonus_app_core::keymap_defaults::{DRAG, DRAG_CANCEL};
use zonus_app_core::keys::{Key, KeyPress, Mods};

use crate::gui::clips::NameTarget;

#[test]
fn a_clip_dragged_in_the_lanes_moves_and_one_undo_takes_it_back() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "clipdrag") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.app.view.set_snap_enabled(false);
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let origin = f.h.ui.rect(lanes_id).unwrap();
    // The first clip on screen, grabbed by its body.
    let p = &f.app.session.project;
    let scene = f.app.arrangement.lanes_scene(p, &f.app.view);
    let c = scene
        .clips
        .iter()
        .find(|c| c.w > 60.0 && c.x >= 0.0)
        .expect("a clip on screen")
        .clone();
    let tc = p.time_conv();
    let start = |p: &zonus_model::project::Project| {
        zonus_model::boxtime::start(p.graph().get_box(c.id).unwrap(), &tc)
    };
    let before = start(p);
    // Low in its body: the middle may be its gain line.
    let (bx, by) = (c.x + c.w / 2.0, c.y + c.h * 0.85);
    let at = zonus_ui::Point::new(origin.x + bx, origin.y + by);
    let hover = f.app.arrangement.clip_at(p, &f.app.view, bx, by);
    assert_eq!(
        hover.map(|h| h.zone),
        Some(zonus_app_core::clip_hit::ClipZone::Body)
    );

    f.h.press(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    assert!(f.app.view.is_clip_selected(c.id), "the press selects it");
    f.h.move_to(zonus_ui::Point::new(at.x + 40.0, at.y));
    f.deliver();
    assert_eq!(
        start(&f.app.session.project),
        before,
        "a drag only previews"
    );
    f.h.release(
        zonus_ui::PointerButton::Primary,
        zonus_ui::Point::new(at.x + 40.0, at.y),
    );
    f.deliver();
    let after = start(&f.app.session.project);
    let ppb = f.app.view.pixels_per_beat();
    let bpm = f.app.session.project.tempo_map().points()[0].bpm;
    let expected = (40.0 / ppb * 60.0 / bpm * tc.rate()) as i64;
    assert!(
        (after - before - expected).abs() <= 1,
        "40 px later: {before} -> {after}, expected +{expected}"
    );
    assert!(f.app.arrangement.clip_drag.is_none());

    f.command(commands::UNDO);
    assert_eq!(
        start(&f.app.session.project),
        before,
        "one undo takes it back"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_keys_and_the_clip_menu_edit_the_selected_clips() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "clipkeys") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let count = |f: &Fixture| {
        let p = &f.app.session.project;
        p.tracks()
            .iter()
            .map(|t| p.clip_ids(*t).len())
            .sum::<usize>()
    };
    let before = count(&f);
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let c = scene
        .clips
        .iter()
        .find(|c| c.w > 60.0 && c.x >= 0.0)
        .unwrap()
        .clone();
    let body = zonus_ui::Point::new(o.x + c.x + c.w / 2.0, o.y + c.y + c.h * 0.85);
    f.h.click(body);
    f.deliver();
    assert!(f.app.view.is_clip_selected(c.id));

    assert!(f.key("Cmd+D"), "⌘D is Duplicate");
    f.deliver();
    assert_eq!(count(&f), before + 1, "a copy");
    assert!(
        !f.app.view.is_clip_selected(c.id),
        "the copy is selected, not the original"
    );
    f.command(commands::UNDO);
    assert_eq!(count(&f), before);

    // The right button selects and opens the menu; Mute from it mutes the clip.
    f.app.view.clear_clip_selection();
    f.h.press(zonus_ui::PointerButton::Secondary, body);
    f.h.release(zonus_ui::PointerButton::Secondary, body);
    f.deliver();
    assert!(
        f.app.view.is_clip_selected(c.id),
        "the right-click selected it"
    );
    assert!(f.app.menu_hit.is_some(), "its menu is open");
    f.with(|a, h| a.lane_menu(h.ui(), zonus_app_core::clip_menu::MUTE));
    let muted = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(c.id)
            .unwrap()
            .get(zonus_model::schema::key::MUTED)
            .to_bool()
    };
    assert!(muted(&f));

    f.app.view.select_clip(c.id);
    assert!(f.key("Backspace"), "⌫ is Delete");
    f.deliver();
    assert_eq!(count(&f), before - 1);
    f.command(commands::UNDO);
    assert_eq!(count(&f), before, "and back");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn names_are_typed_where_they_are_drawn_and_esc_drops_a_drag() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "clipnames") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let panel = f.app.views[0].1.arrangement.as_ref().unwrap();
    let (lanes_id, headers_id) = (panel.lanes, panel.headers);
    let o = f.h.ui.rect(lanes_id).unwrap();
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let c = scene
        .clips
        .iter()
        .find(|c| c.w > 80.0 && c.x >= 0.0)
        .unwrap()
        .clone();
    let name = zonus_ui::Point::new(o.x + c.x + c.w / 2.0, o.y + c.y + 8.0);

    // Two slow clicks on the clip's name: a field over it.
    for _ in 0..2 {
        f.h.advance(std::time::Duration::from_millis(600));
        f.h.click(name);
        f.deliver();
    }
    assert_eq!(
        f.app.naming,
        Some(crate::gui::clips::NameTarget::Lanes(
            zonus_app_core::arrangement_naming::Target {
                kind: zonus_app_core::arrangement_naming::Kind::Clip,
                id: c.id,
                index: None,
            }
        ))
    );
    assert_eq!(
        f.h.ui.children(lanes_id).len(),
        1,
        "the field is the lanes' child"
    );
    // Typed and committed with Return, through the field and back to the app.
    f.h.type_text("  Verse  ");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    assert!(f.app.naming.is_none(), "the field closed");
    assert!(f.h.ui.children(lanes_id).is_empty(), "and is gone");
    let named = f
        .app
        .session
        .project
        .graph()
        .get_box(c.id)
        .unwrap()
        .get(zonus_model::schema::key::NAME)
        .to_text();
    assert_eq!(named, "Verse", "trimmed");

    // A track: its name in the header, clicked twice.
    let lane = f.app.arrangement.lanes()[0];
    let track = f.app.arrangement.rows.tracks[lane.index].id;
    let r = f.app.arrangement.track_name_rect(track).unwrap();
    let h = f.h.ui.rect(headers_id).unwrap();
    let on = zonus_ui::Point::new(h.x + r.0 + 10.0, h.y + r.1 + r.3 / 2.0);
    for _ in 0..2 {
        f.h.advance(std::time::Duration::from_millis(600));
        f.h.click(on);
        f.deliver();
    }
    assert_eq!(
        f.app.naming,
        Some(crate::gui::clips::NameTarget::Track(track))
    );
    f.with(|a, h| {
        a.name_done(
            h.ui(),
            zonus_app_ui::name_field::NameAction::Committed("Lead".into()),
        )
    });
    let lane = f.app.arrangement.lanes()[0];
    assert_eq!(f.app.arrangement.rows.tracks[lane.index].name, "Lead");

    // Esc in the middle of a drag: nothing moves. With none under way it means nothing; and the
    // drag's cancel key is the keymap's (moved to F5 here), not a literal.
    assert!(!f.key("Escape"), "no gesture under way: Esc means nothing");
    let esc = KeyPress::new(Key::Escape, Mods::NONE);
    let f5 = KeyPress::new(Key::F(5), Mods::NONE);
    f.app.model.keymap.remove_action(DRAG, DRAG_CANCEL, &esc);
    f.app.model.keymap.add_action(DRAG, DRAG_CANCEL, f5);
    let tc = f.app.session.project.time_conv();
    let start = |f: &Fixture| {
        zonus_model::boxtime::start(f.app.session.project.graph().get_box(c.id).unwrap(), &tc)
    };
    let before = start(&f);
    let body = zonus_ui::Point::new(name.x, o.y + c.y + c.h * 0.85);
    f.h.press(zonus_ui::PointerButton::Primary, body);
    f.deliver();
    f.h.move_to(zonus_ui::Point::new(body.x + 40.0, body.y));
    f.deliver();
    assert!(!f.key("Escape"), "Esc is no longer the drag's");
    assert!(f.key("F5"), "F5 is taken by the drag");
    f.h.release(
        zonus_ui::PointerButton::Primary,
        zonus_ui::Point::new(body.x + 40.0, body.y),
    );
    f.deliver();
    assert_eq!(start(&f), before, "the drag was dropped");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_on_a_comps_triangle_opens_and_shuts_its_take_folder() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "fold") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let comp = scene
        .clips
        .iter()
        .find(|c| c.disclosure.is_some())
        .expect("a comp with its triangle")
        .clone();
    let (dx, dy, open) = comp.disclosure.unwrap();
    assert!(!open, "shut as saved");
    let height =
        |f: &Fixture| zonus_app_core::track_layout::total_height(f.app.arrangement.lanes());
    let before = height(&f);
    let triangle = zonus_ui::Point::new(o.x + dx + 9.0, o.y + dy + 8.0);
    f.h.click(triangle);
    f.deliver();
    assert!(
        height(&f) > before,
        "the folder takes its rows: {} -> {}",
        before,
        height(&f)
    );
    let s = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    assert_eq!(s.folds.len(), 1);
    assert!(
        s.clips.len() > scene.clips.len(),
        "its takes are drawn: {} -> {}",
        scene.clips.len(),
        s.clips.len()
    );
    f.h.advance(std::time::Duration::from_millis(600));
    f.h.click(triangle);
    f.deliver();
    assert_eq!(height(&f), before, "and shut again");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_swipe_on_a_take_row_changes_the_comp_and_the_plus_adds_one() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "swipe") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let cg = {
        let p = &f.app.session.project;
        p.tracks()
            .iter()
            .flat_map(|t| p.comp_group_ids(*t))
            .next()
            .expect("a comp")
    };
    f.app.session.project.set_comp_expanded(cg, true);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.app.view.set_snap_enabled(false);
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let s = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let fold = s.folds[0].clone();
    let (y0, h0) = fold.rows[0];
    let before = f.app.session.project.comp_segments(cg);
    let from = zonus_ui::Point::new(o.x + fold.x + fold.w * 0.6, o.y + y0 + h0 * 0.7);
    let to = zonus_ui::Point::new(from.x + 30.0, from.y);
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    assert!(
        f.app.arrangement.swipe.is_some(),
        "a swipe is under way on the take row"
    );
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let after = f.app.session.project.comp_segments(cg);
    assert_ne!(
        after, before,
        "the swipe painted the comp: {before:?} -> {after:?}"
    );
    assert!(
        after.iter().any(|s| s.lane == 0),
        "the first row's take plays somewhere: {after:?}"
    );

    let comps = f.app.session.project.comps(cg).len();
    f.with(|a, h| a.comp_chip(h.ui(), cg, -1));
    assert_eq!(
        f.app.session.project.comps(cg).len(),
        comps + 1,
        "+ copies the playing comp"
    );
    assert_eq!(
        f.app.session.project.active_comp(cg),
        comps as i32,
        "and the copy plays"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_takes_left_edge_is_trimmed_in_its_row_by_the_pointer() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "taketrim") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let cg = {
        let p = &f.app.session.project;
        p.tracks()
            .iter()
            .flat_map(|t| p.comp_group_ids(*t))
            .next()
            .unwrap()
    };
    f.app.session.project.set_comp_expanded(cg, true);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.app.view.set_snap_enabled(false);
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let s = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let takes = f.app.session.project.take_ids(cg);
    // A take whose left edge is inside the region, away from the row's switches.
    let t = s
        .clips
        .iter()
        .filter(|c| takes.contains(&c.id))
        .max_by(|a, b| a.x.total_cmp(&b.x))
        .unwrap()
        .clone();
    let rs = {
        let p = &f.app.session.project;
        zonus_model::boxtime::start(p.graph().get_box(cg).unwrap(), &p.time_conv())
    };
    let window = |f: &Fixture| {
        zonus_app_core::arrangement_folds::take_window(&f.app.session.project, t.id, rs).unwrap()
    };
    let before = window(&f);
    let edge = zonus_ui::Point::new(o.x + t.x + 1.0, o.y + t.y + t.h - 6.0);
    f.h.press(zonus_ui::PointerButton::Primary, edge);
    f.deliver();
    assert!(f.app.arrangement.take_edit.is_some(), "the edge is grabbed");
    let to = zonus_ui::Point::new(edge.x + 20.0, edge.y);
    f.h.move_to(to);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let after = window(&f);
    assert!(
        after.start > before.start && after.offset > before.offset,
        "trimmed from the left: {before:?} -> {after:?}"
    );
    assert_eq!(
        after.start - after.offset,
        before.start - before.offset,
        "its audio stays where it was"
    );
    f.command(commands::UNDO);
    assert_eq!(window(&f), before, "one undo");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_envelope_point_is_dragged_in_its_band_by_the_pointer() {
    let Some((dir, copy)) = corpus_copy("automation.zproj", "envpoint") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let (scene, _) = f
        .app
        .arrangement
        .envelopes(&f.app.session.project, &f.app.view);
    // A band of its own with a point on screen, not the first one at the left edge.
    let (env, node) = scene
        .envelopes
        .iter()
        .filter(|e| !e.overlay)
        .find_map(|e| e.nodes.iter().find(|n| n.x > 20.0).map(|n| (e.clone(), *n)))
        .expect("an envelope point");
    let index = env.nodes.iter().position(|n| *n == node).unwrap();
    let points = |f: &Fixture| f.app.session.project.automation_points(env.lane);
    let before = points(&f);
    // The engine's tracks as built now: an edit hands it new ones, carrying the envelopes.
    let owner = f.app.session.project.automation_owner_of(env.lane);
    let params = |f: &Fixture| {
        f.app
            .audio
            .handle
            .track_params(owner)
            .map(|p| std::sync::Arc::as_ptr(p) as usize)
    };
    let built = params(&f);
    let at = zonus_ui::Point::new(o.x + node.x, o.y + env.y + node.y);
    f.h.press(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    assert!(
        f.app.arrangement.envelope_gesture.is_some(),
        "the point is grabbed"
    );
    let to = zonus_ui::Point::new(at.x, at.y + 12.0);
    f.h.move_to(to);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let after = points(&f);
    assert_eq!(after.len(), before.len());
    assert!(
        after[index].value < before[index].value,
        "dragged down, it went down: {} -> {}",
        before[index].value,
        after[index].value
    );
    assert!(built.is_some(), "the engine plays the envelope's track");
    assert_ne!(
        params(&f),
        built,
        "the edit rebuilt the engine's tracks, envelopes and all"
    );
    f.command(commands::UNDO);
    assert_eq!(points(&f), before, "one undo");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn shift_on_the_tempo_lane_adds_a_point_and_a_drag_changes_its_tempo() {
    let mut f = Fixture::new();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let tempo_id = f.app.views[0].1.arrangement.as_ref().unwrap().tempo;
    let r = f.h.ui.rect(tempo_id).unwrap();
    let before = f.app.session.project.tempo_map().points().len();
    let at = zonus_ui::Point::new(r.x + 200.0, r.y + 5.0);
    f.h.hold(zonus_ui::Modifiers {
        shift: true,
        ..Default::default()
    });
    f.h.click(at);
    f.h.release_modifiers();
    f.deliver();
    let pts = f.app.session.project.tempo_map().points().to_vec();
    assert_eq!(pts.len(), before + 1, "⇧-click added a point");
    let added = pts.last().unwrap().bpm;
    // The new point, grabbed where it is drawn and pulled up: faster.
    let s = f
        .app
        .arrangement
        .tempo_scene(&f.app.session.project, &f.app.view, r.h);
    let dot = s.dots.last().unwrap().clone();
    let grab = zonus_ui::Point::new(r.x + dot.x, r.y + dot.y);
    f.h.press(zonus_ui::PointerButton::Primary, grab);
    f.deliver();
    let to = zonus_ui::Point::new(grab.x, r.y + 2.0);
    f.h.move_to(to);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let now = f
        .app
        .session
        .project
        .tempo_map()
        .points()
        .last()
        .unwrap()
        .bpm;
    assert!(now > added, "pulled up, it got faster: {added} -> {now}");
}

#[test]
fn the_marker_lane_adds_a_flag_with_shift_and_draws_a_region_by_a_drag() {
    let mut f = Fixture::new();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let Some(markers_id) = f.app.views[0].1.arrangement.as_ref().unwrap().markers else {
        return; // the marker lane is hidden in these settings
    };
    let r = f.h.ui.rect(markers_id).unwrap();
    let count = |f: &Fixture| f.app.session.project.markers().markers().len();
    f.h.hold(zonus_ui::Modifiers {
        shift: true,
        ..Default::default()
    });
    f.h.click(zonus_ui::Point::new(r.x + 100.0, r.y + r.h / 2.0));
    f.h.release_modifiers();
    f.deliver();
    assert_eq!(count(&f), 1, "⇧-click added a flag");
    let from = zonus_ui::Point::new(r.x + 300.0, r.y + r.h / 2.0);
    let to = zonus_ui::Point::new(r.x + 420.0, from.y);
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    assert_eq!(count(&f), 2, "a drag drew a region");
    assert!(
        f.app
            .session
            .project
            .markers()
            .markers()
            .iter()
            .any(|m| m.length > 0),
        "and it has a length"
    );
}

#[test]
fn a_tempo_and_a_marker_name_are_typed_where_they_are_drawn() {
    let mut f = Fixture::new();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let panel = f.app.views[0].1.arrangement.as_ref().unwrap();
    let (tempo_id, markers_id) = (panel.tempo, panel.markers);
    let r = f.h.ui.rect(tempo_id).unwrap();
    let (lx, ly, ..) = f
        .app
        .arrangement
        .tempo_label_rect(&f.app.session.project, &f.app.view, 0, r.h)
        .unwrap();
    f.h.click(zonus_ui::Point::new(r.x + lx + 8.0, r.y + ly + 6.0));
    f.deliver();
    assert!(f.app.naming.is_some(), "the BPM's field is open");
    f.h.type_text("90");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    assert_eq!(f.app.session.project.tempo_map().points()[0].bpm, 90.0);

    let Some(markers_id) = markers_id else {
        return;
    };
    f.app.session.project.add_marker(48000, "Intro", 0, 0);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let m = f.h.ui.rect(markers_id).unwrap();
    let x = f.app.arrangement.on_screen(&f.app.view, 1.0).unwrap();
    f.h.double_click(zonus_ui::Point::new(m.x + x + 1.0, m.y + m.h / 2.0));
    f.deliver();
    assert!(f.app.naming.is_some(), "the marker's field is open");
    f.h.type_text("Verse");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    assert_eq!(f.app.session.project.markers().markers()[0].name, "Verse");
}

#[test]
fn tab_commits_a_name_and_opens_the_next_of_its_kind() {
    let mut f = Fixture::new();
    f.app.session.project.add_tempo_point(4.0, 120.0, false);
    f.app.session.project.add_tempo_point(8.0, 120.0, false);
    f.command(commands::ADD_TRACK);
    f.command(commands::ADD_TRACK);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let tempo_id = f.app.views[0].1.arrangement.as_ref().unwrap().tempo;
    let r = f.h.ui.rect(tempo_id).unwrap();
    let (lx, ly, ..) = f
        .app
        .arrangement
        .tempo_label_rect(&f.app.session.project, &f.app.view, 0, r.h)
        .unwrap();
    f.h.click(zonus_ui::Point::new(r.x + lx + 8.0, r.y + ly + 6.0));
    f.deliver();

    // Tab: 90 kept for the first point, the second's BPM open; ⇧Tab back; Tab at the end stops.
    f.h.type_text("90");
    f.h.key(zonus_ui::NamedKey::Tab);
    f.deliver();
    let bpm = |f: &Fixture, i: usize| f.app.session.project.tempo_map().points()[i].bpm;
    assert_eq!(bpm(&f, 0), 90.0);
    assert!(
        matches!(f.app.naming, Some(NameTarget::TempoBpm { index: 1, .. })),
        "{:?}",
        f.app.naming
    );
    f.h.type_text("100");
    f.h.hold(zonus_ui::Modifiers {
        shift: true,
        ..Default::default()
    });
    f.h.key(zonus_ui::NamedKey::Tab);
    f.h.release_modifiers();
    f.deliver();
    assert_eq!(bpm(&f, 1), 100.0);
    assert!(matches!(
        f.app.naming,
        Some(NameTarget::TempoBpm { index: 0, .. })
    ));
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    f.with(|a, h| a.open_tempo_bpm(h.ui(), 2));
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Tab);
    f.deliver();
    assert_eq!(f.app.naming, None, "the last point: Tab commits and stops");

    // The track names, down the column, each selected as it opens.
    let ids: Vec<_> = (f.app.arrangement.rows.tracks.iter())
        .filter(|t| t.caps.can_be_renamed())
        .map(|t| t.id)
        .collect();
    f.with(|a, h| a.open_track_name(h.ui(), ids[0]));
    f.deliver();
    f.h.type_text("Bass");
    f.h.key(zonus_ui::NamedKey::Tab);
    f.deliver();
    let rows = &f.app.arrangement.rows;
    assert_eq!(rows.tracks[rows.find(ids[0]).unwrap()].name, "Bass");
    assert_eq!(f.app.naming, Some(NameTarget::Track(ids[1])));
    assert_eq!(f.app.view.selected_track(), Some(ids[1]));
}
