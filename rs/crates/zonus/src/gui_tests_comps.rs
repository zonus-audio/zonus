//! The take folder's menus driven as the app is: a right-click on a take in its row and on a comp's
//! chip, a choice, and a name typed where it is drawn.

use super::*;
use zonus_app_core::comp_menus::{self as cm, CompMenuTarget};
use zonus_box::Uuid;
use zonus_model::project::Project;

#[test]
fn take_drop_uses_the_probe_track_and_take_ids() {
    use zonus_box::{Value, uuid_to_string};
    use zonus_ui::{Modifiers, Point, PointerButton};

    let Some((dir, copy)) = corpus_copy("comps.zproj", "take-drop-probe") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let win = f.app.main_window().unwrap();
    f.h.ui.set_window_position(win, Some(Point::ZERO));
    let group = f
        .app
        .session
        .project
        .tracks()
        .into_iter()
        .flat_map(|t| f.app.session.project.comp_group_ids(t))
        .next()
        .unwrap();
    f.app.session.project.set_comp_expanded(group, true);
    f.command(commands::ADD_TRACK);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let target = *f.app.view.selected_tracks().last().unwrap();
    let scene = f.app.probe_scene(&f.h.ui);
    let rows = |key| scene.get("arrangement").get(key).as_array().unwrap();
    let take = rows("clips")
        .iter()
        .find(|c| c.get("name").as_str() == Some("Take B"))
        .unwrap();
    assert_eq!(take.get("kind").as_str(), Some("Audio"));
    let target_id = uuid_to_string(target);
    let track = rows("tracks")
        .iter()
        .find(|t| t.get("id").as_str() == Some(&target_id))
        .unwrap();
    let inside = |rect: &Value, y: f32| {
        let r = rect.as_array().unwrap();
        Point::new(
            (r[0].to_double() + r[2].to_double() * 0.5) as f32,
            r[1].to_double() as f32 + y * r[3].to_double() as f32,
        )
    };
    let from = inside(take.get("rect"), 0.85);
    let to = inside(track.get("lane"), 0.5);
    f.h.hold(Modifiers {
        alt: true,
        ..Default::default()
    });
    f.h.press(PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    assert!(
        f.app
            .arrangement
            .lanes_scene(&f.app.session.project, &f.app.view)
            .track_ghost
            .is_some()
    );
    f.h.release(PointerButton::Primary, to);
    f.deliver();
    let graph = f.app.session.project.graph().to_value();
    let boxes = graph.get("boxes").as_array().unwrap();
    let by_id = |id: &Value| {
        boxes
            .iter()
            .find(|b| b.get("id").as_str() == id.as_str())
            .unwrap()
    };
    let clips = by_id(track.get("id"))
        .get("props")
        .get("clips")
        .as_array()
        .unwrap();
    assert_eq!(clips.len(), 1);
    assert_ne!(clips[0].as_str(), take.get("id").as_str());
    assert_eq!(by_id(&clips[0]).get("type").as_str(), Some("AudioClip"));
    assert_eq!(
        by_id(&clips[0]).get("props").get("name").as_str(),
        Some("Take B")
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Closes the open popup as a person's Esc would, leaving the app's record of what it was on.
fn dismiss(f: &mut Fixture) {
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
}

#[test]
fn a_takes_menu_reverses_and_renames_it_and_a_chips_duplicates_and_renames_its_comp() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "compmenus") else {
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
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let fold = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view)
        .folds[0]
        .clone();
    let (y0, h0) = fold.rows[0];
    let on_take = zonus_ui::Point::new(o.x + fold.x + fold.w * 0.6, o.y + y0 + h0 * 0.7);

    f.h.right_click(on_take);
    f.deliver();
    let Some(CompMenuTarget::Take { comp, take, .. }) = f.app.comp_menu else {
        panic!("the take's menu: {:?}", f.app.comp_menu);
    };
    assert_eq!(comp, cg);
    dismiss(&mut f);
    f.with(|a, h| a.lane_menu(h.ui(), cm::TAKE_REVERSE));
    let reversed = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(take)
            .unwrap()
            .get(zonus_model::schema::key::REVERSED)
            .to_bool()
    };
    assert!(reversed(&f), "reversed");
    f.command(commands::UNDO);
    assert!(!reversed(&f), "one undo");

    f.h.right_click(on_take);
    f.deliver();
    dismiss(&mut f);
    f.with(|a, h| a.lane_menu(h.ui(), cm::TAKE_RENAME));
    assert!(f.app.naming.is_some(), "the take's name field is open");
    f.h.type_text("Lead");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let name = f
        .app
        .session
        .project
        .graph()
        .get_box(take)
        .unwrap()
        .get(zonus_model::schema::key::NAME)
        .to_text();
    assert_eq!(name, "Lead");

    // The first chip, where the last paint drew it.
    let chip = f
        .with(|a, h| a.main_arrangement().unwrap().chip_rect(h.ui(), cg, 0))
        .expect("the first chip is drawn");
    let comps = f.app.session.project.comps(cg).len();
    f.h.right_click(zonus_ui::Point::new(
        o.x + chip.0 + chip.2 / 2.0,
        o.y + chip.1 + chip.3 / 2.0,
    ));
    f.deliver();
    assert_eq!(
        f.app.comp_menu,
        Some(CompMenuTarget::Chip { comp: cg, index: 0 })
    );
    dismiss(&mut f);
    f.with(|a, h| a.lane_menu(h.ui(), cm::CHIP_DUPLICATE));
    assert_eq!(
        f.app.session.project.comps(cg).len(),
        comps + 1,
        "duplicated"
    );

    f.h.right_click(zonus_ui::Point::new(
        o.x + chip.0 + chip.2 / 2.0,
        o.y + chip.1 + chip.3 / 2.0,
    ));
    f.deliver();
    dismiss(&mut f);
    f.with(|a, h| a.lane_menu(h.ui(), cm::CHIP_RENAME));
    assert!(f.app.naming.is_some(), "the chip's name field is open");
    f.h.type_text("Best");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    assert_eq!(f.app.session.project.comps(cg)[0].name, "Best");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_comp_results_menu_opens_its_name_field_where_it_is_drawn() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "resultname") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let comp = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view)
        .clips
        .into_iter()
        .find(|c| c.disclosure.is_some())
        .expect("a comp result");
    // Low in its body: clear of the chips, the gain line and the fade corners.
    f.h.right_click(zonus_ui::Point::new(
        o.x + comp.x + comp.w / 2.0,
        o.y + comp.y + comp.h * 0.8,
    ));
    f.deliver();
    assert_eq!(
        f.app.menu_hit.map(|h| h.id),
        Some(comp.id),
        "the comp's menu"
    );
    dismiss(&mut f);
    f.with(|a, h| a.lane_menu(h.ui(), zonus_app_core::clip_menu::RENAME));
    assert!(f.app.naming.is_some(), "the result's name field is open");
    f.h.type_text("Chorus");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let name = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(comp.id)
            .unwrap()
            .get(zonus_model::schema::key::NAME)
            .to_text()
    };
    assert_eq!(name(&f), "Chorus");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_splice_is_dragged_in_the_result_and_bracket_nudges_it_at_the_playhead() {
    use zonus_model::timeline::CompSegment;
    let Some((dir, copy)) = corpus_copy("comps.zproj", "splices") else {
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
    // Two parts, split at the middle of the region.
    let p = &mut f.app.session.project;
    let tc = p.time_conv();
    let b = p.graph().get_box(cg).unwrap();
    let (rs, rl) = (
        zonus_model::boxtime::start(b, &tc),
        zonus_model::boxtime::loop_length(b, &tc),
    );
    let mid = rs + rl / 2;
    p.set_comp_segments(
        cg,
        &[
            CompSegment {
                from: rs,
                to: mid,
                lane: 0,
            },
            CompSegment {
                from: mid,
                to: rs + rl,
                lane: 1,
            },
        ],
    );
    f.app.view.set_snap_enabled(false);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let comp = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view)
        .clips
        .into_iter()
        .find(|c| c.id == cg)
        .expect("the comp on screen");
    let a = &f.app.arrangement;
    let sx = (a.x_of_sample(&f.app.session.project, &f.app.view, mid) as f64 - a.scroll_x) as f32;
    let at = zonus_ui::Point::new(o.x + sx, o.y + comp.y + comp.h * 0.85);
    f.h.press(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    assert!(
        f.app.arrangement.splice_drag.is_some(),
        "the splice is grabbed"
    );
    let to = zonus_ui::Point::new(at.x + 20.0, at.y);
    f.h.move_to(to);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let moved = f.app.session.project.comp_segments(cg)[0].to;
    assert!(moved > mid, "moved later: {mid} -> {moved}");

    // Selected, with the playhead inside it: ] moves the splice nearest the playhead 10 ms later.
    f.app.view.set_selection(Vec::new(), vec![cg]);
    f.app.audio.transport().set_position(moved);
    assert!(f.key("]"));
    f.deliver();
    let rate = f.app.session.project.time_conv().rate();
    assert_eq!(
        f.app.session.project.comp_segments(cg)[0].to,
        moved + (0.01 * rate) as i64
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_second_click_on_the_active_chip_names_it_and_a_narrow_comp_switches_by_its_dropdown() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "chipdrop") else {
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
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let chip = |f: &mut Fixture, index: i32| {
        f.with(|a, h| a.main_arrangement().unwrap().chip_rect(h.ui(), cg, index))
    };
    let active = f.app.session.project.active_comp(cg);
    let r = chip(&mut f, active).expect("the active chip is drawn");
    f.h.click(zonus_ui::Point::new(
        o.x + r.0 + r.2 / 2.0,
        o.y + r.1 + r.3 / 2.0,
    ));
    f.deliver();
    assert!(
        f.app.naming.is_some(),
        "the active chip's name field is open"
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();

    // Six comps: the chips no longer fit the comp, one "▾ active" switcher stands for them.
    for _ in 0..5 {
        let p = &mut f.app.session.project;
        let a = p.active_comp(cg);
        p.duplicate_comp(cg, a, "");
    }
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let d = chip(&mut f, -2).expect("the compact switcher is drawn");
    assert!(chip(&mut f, 0).is_none(), "no single chips");
    f.h.click(zonus_ui::Point::new(
        o.x + d.0 + d.2 / 2.0,
        o.y + d.1 + d.3 / 2.0,
    ));
    f.deliver();
    assert_eq!(
        f.app.comp_menu,
        Some(zonus_app_core::comp_menus::CompMenuTarget::Dropdown { comp: cg })
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    f.with(|a, h| a.lane_menu(h.ui(), cm::DROPDOWN_PICK + 1));
    assert_eq!(
        f.app.session.project.active_comp(cg),
        1,
        "picked from the dropdown"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn convert_to_comp_makes_the_selected_clip_a_comp_and_unpack_puts_its_takes_on_tracks() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "convert") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let p = &f.app.session.project;
    let (track, clip) = p
        .tracks()
        .into_iter()
        .find_map(|t| p.clip_ids(t).first().map(|c| (t, *c)))
        .expect("a clip");
    f.app.view.set_selection(vec![clip], Vec::new());
    f.command(commands::CONVERT_TO_COMP);
    let p = &f.app.session.project;
    assert!(!p.clip_ids(track).contains(&clip), "the clip is a take now");
    let cg = *p.comp_group_ids(track).last().expect("a comp on its track");
    assert_eq!(p.take_ids(cg).len(), 1);
    assert_eq!(
        f.app.view.selected_comps(),
        [cg],
        "and the comp is selected"
    );

    let n = f.app.session.project.tracks().len();
    f.command(commands::UNPACK_TAKES);
    assert_eq!(
        f.app.session.project.tracks().len(),
        n + 1,
        "a track for its one take row"
    );
    f.command(commands::UNDO);
    assert_eq!(f.app.session.project.tracks().len(), n, "one undo");
    let _ = std::fs::remove_dir_all(dir);
}

/// A clip whose file is gone has no audio to play, so Convert to Comp leaves it as it is (C++
/// `clipsToComp` takes only a clip with a runtime clip, `ProjectTakes.cpp:296-303`): alone, nothing
/// happens and there is no undo step; with a clip that plays, only that one becomes a take.
#[test]
fn convert_to_comp_leaves_a_clip_whose_file_is_gone_where_it_is() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "convert-missing") else {
        return;
    };
    let media = copy.join("media");
    let gone = std::fs::read_dir(&media)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "wav"))
        .expect("the corpus has a WAV");
    std::fs::remove_file(&gone).unwrap();
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let p = &f.app.session.project;
    let clips: Vec<(Uuid, Uuid)> = p
        .tracks()
        .into_iter()
        .flat_map(|t| p.clip_ids(t).into_iter().map(move |c| (t, c)))
        .collect();
    let (track, missing) = *clips
        .iter()
        .find(|(_, c)| p.is_clip_media_missing(*c))
        .expect("the clip of the removed file is noted missing");
    let (_, present) = *clips
        .iter()
        .find(|(_, c)| !p.is_clip_media_missing(*c))
        .expect("a clip that plays");
    let state = |p: &Project| {
        let comps: usize = p.tracks().iter().map(|t| p.comp_group_ids(*t).len()).sum();
        (p.graph().history_steps().0, comps, p.clip_ids(track).len())
    };
    let before = state(p);

    f.app.view.set_selection(vec![missing], Vec::new());
    f.command(commands::CONVERT_TO_COMP);
    let alone = state(&f.app.session.project);
    println!("missing clip alone: (undo steps, comps, clips on its track) {before:?} -> {alone:?}");
    assert_eq!(alone, before, "nothing changes, and no undo step");

    f.app.view.set_selection(vec![missing, present], Vec::new());
    f.command(commands::CONVERT_TO_COMP);
    let p = &f.app.session.project;
    let cg = *p
        .comp_group_ids(track)
        .last()
        .expect("a comp on the first clip's track");
    let takes = p.take_ids(cg);
    let after = state(p);
    println!(
        "with a clip that plays: {before:?} -> {after:?}, {} take(s)",
        takes.len()
    );
    assert_eq!(takes.len(), 1, "one take, of the clip that plays");
    assert!(
        p.clip_ids(track).contains(&missing),
        "the missing clip stays on its track"
    );
    assert_eq!(after.0, before.0 + 1, "one undo step");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_comp_commands_act_on_the_selected_comps_active_comp() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "compcmds") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let cg = {
        let p = &f.app.session.project;
        p.tracks()
            .iter()
            .flat_map(|t| p.comp_group_ids(*t))
            .next()
            .expect("a comp")
    };
    // Assign Take and the splice nudges need the selected comp under the playhead (C++
    // `hasSelectedCompAtPlayhead`).
    let live = |f: &Fixture| {
        [
            commands::ASSIGN_TAKE1,
            commands::NUDGE_SPLICE_LEFT,
            commands::NUDGE_SPLICE_RIGHT,
        ]
        .map(|c| f.app.command_enabled(c))
    };
    let (start, length) = {
        let p = &f.app.session.project;
        let tc = p.time_conv();
        let b = p.graph().get_box(cg).unwrap();
        (
            zonus_model::boxtime::start(b, &tc),
            zonus_model::boxtime::loop_length(b, &tc),
        )
    };
    f.app.audio.transport().set_position(start + length / 2);
    assert_eq!(live(&f), [false; 3], "none selected");
    f.app.view.set_selection(Vec::new(), vec![cg]);
    assert_eq!(live(&f), [true; 3], "selected, under the playhead");
    f.app.audio.transport().set_position(start + length);
    assert_eq!(live(&f), [false; 3], "the playhead past it");
    let n = f.app.session.project.comps(cg).len();
    f.command(commands::DUPLICATE_COMP);
    assert_eq!(f.app.session.project.comps(cg).len(), n + 1);
    f.command(commands::DELETE_COMP);
    assert_eq!(f.app.session.project.comps(cg).len(), n);
    f.command(commands::RENAME_COMP);
    assert!(f.app.naming.is_some(), "the active chip's field");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_comp_results_menu_turns_follow_tempo_on_the_comp_clicked() {
    use zonus_app_core::clip_menu::{self, MenuRow};
    let Some((dir, copy)) = corpus_copy("comps.zproj", "compfollow") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let comp = (f.app.arrangement)
        .lanes_scene(&f.app.session.project, &f.app.view)
        .clips
        .into_iter()
        .find(|c| c.disclosure.is_some())
        .expect("a comp result");
    f.h.right_click(zonus_ui::Point::new(
        o.x + comp.x + comp.w / 2.0,
        o.y + comp.y + comp.h * 0.8,
    ));
    f.deliver();
    let hit = f.app.menu_hit.expect("the comp's menu");
    let follows = |f: &Fixture| {
        zonus_app_core::time_pitch::comp_follows_tempo(&f.app.session.project, comp.id)
    };
    let row = |f: &Fixture| {
        clip_menu::clip_menu(&f.app.session.project, &f.app.view, &hit, false, None)
            .into_iter()
            .find_map(|r| match r {
                MenuRow::Item {
                    id,
                    enabled,
                    checked,
                    ..
                } if id == clip_menu::COMP_FOLLOW_TEMPO => Some((enabled, checked)),
                _ => None,
            })
    };
    assert_eq!(row(&f), Some((true, Some(false))), "offered, unticked");
    dismiss(&mut f);
    f.with(|a, h| a.lane_menu(h.ui(), clip_menu::COMP_FOLLOW_TEMPO));
    assert!(follows(&f), "the comp follows the tempo");
    assert_eq!(row(&f), Some((true, Some(true))), "ticked now");
    f.command(commands::UNDO);
    assert!(!follows(&f), "one undo step");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_plain_clip_dragged_onto_a_folders_strip_becomes_a_take_in_one_step() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "cliptotake") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let (track, cg) = {
        let p = &f.app.session.project;
        (p.tracks().into_iter())
            .find_map(|t| p.comp_group_ids(t).first().map(|cg| (t, *cg)))
            .expect("a comp")
    };
    // A plain clip of the same audio beside the comp: a take moved out onto the track.
    let (takes, clip) = {
        let p = &mut f.app.session.project;
        let tc = p.time_conv();
        let b = p.graph().get_box(cg).unwrap();
        let end = zonus_model::boxtime::start(b, &tc) + zonus_model::boxtime::loop_length(b, &tc);
        let take = *p.take_ids(cg).last().unwrap();
        let clip = p.move_take_to_track(take, track, end + tc.rate() as i64);
        p.set_comp_expanded(cg, true);
        (p.take_ids(cg).len(), clip)
    };
    assert!(!clip.is_nil(), "a plain clip to drag");
    f.app.view.set_snap_enabled(false);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let s = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    let c = (s.clips.iter())
        .find(|c| c.id == clip)
        .expect("the clip on screen")
        .clone();
    let fold = s.folds[0].clone();
    let from = zonus_ui::Point::new(o.x + c.x + 10.0, o.y + c.y + c.h * 0.85);
    let to = zonus_ui::Point::new(o.x + fold.x + 20.0, o.y + fold.strip.0 + fold.strip.1 / 2.0);
    let d = f.app.session.project.graph().history_mark().depth;
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(zonus_ui::Point::new(from.x - 30.0, from.y));
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    assert_eq!(
        f.app
            .arrangement
            .clip_drag
            .as_ref()
            .and_then(|d| d.drop_take),
        Some((cg, -1)),
        "over the folder's strip: a new row"
    );
    // Aimed at: the strip lit, the clip's ghost on it, and the clip itself left where it was --
    // the ghost is the only preview (C++ `dropTargetComp`).
    let now = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    let fold_now = &now.folds[0];
    let left = now.clips.iter().find(|x| x.id == clip).map(|x| x.x);
    println!(
        "aimed {}, ghost {:?} in strip {}, strip {:?}; clip at {left:?} (was {})",
        fold_now.aimed, fold_now.ghost, fold_now.ghost_in_strip, fold_now.strip, c.x
    );
    assert!(fold_now.aimed && fold_now.ghost_in_strip);
    let ghost = fold_now.ghost.clone().expect("a ghost");
    let (gx, gy, gw) = (ghost.x, ghost.y, ghost.w);
    // The clip itself, not a block (C++ `drawClip` in the ghost's layer).
    assert_eq!(ghost.id, clip, "the dragged clip ghosted");
    assert_eq!(ghost.opacity, 0.6);
    assert_eq!(ghost.name, c.name, "its name");
    // The strip is 14 px, under the 15 px name strip a waveform starts below: none fits there,
    // as on any clip that short (a row of the folder has room for one).
    assert!(ghost.wave.is_none() && ghost.h < 15.0, "{ghost:?}");
    assert!(
        (gy - fold_now.strip.0).abs() <= 1.0 && gw > 0.0,
        "on the strip"
    );
    assert!(gx >= fold.x - 0.5, "inside the region's window");
    assert_eq!(left, Some(c.x), "the clip not moved meanwhile");
    let main = f.app.main_window().unwrap();
    snapshot_window_into(&mut f, main, "ZONUS_FX_SNAPSHOT", "-fold-ghost");
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let p = &f.app.session.project;
    assert_eq!(p.take_ids(cg).len(), takes + 1, "a take more");
    assert!(
        !p.clip_ids(track).contains(&clip),
        "the clip is gone from the track"
    );
    assert!(p.tracks().contains(&track), "its track stays");
    assert_eq!(p.graph().history_mark().depth, d + 1, "one undo step");
    f.command(commands::UNDO);
    let p = &f.app.session.project;
    assert_eq!(p.take_ids(cg).len(), takes);
    assert!(p.clip_ids(track).contains(&clip), "undo puts the clip back");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_rows_s_solos_it_for_audition_dims_the_others_and_shutting_the_folder_clears_it() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "rowsolo") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let cg = {
        let p = &f.app.session.project;
        (p.tracks().into_iter())
            .find_map(|t| p.comp_group_ids(t).first().copied())
            .expect("a comp")
    };
    f.app.session.project.set_comp_expanded(cg, true);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let fold = |f: &mut Fixture| {
        (f.app.arrangement)
            .lanes_scene(&f.app.session.project, &f.app.view)
            .folds[0]
            .clone()
    };
    let before = fold(&mut f);
    assert!(before.controls.len() >= 2, "two rows at least");
    let (x, y, w, h) = before.controls[0].solo;
    let d = f.app.session.project.graph().history_mark().depth;
    f.h.advance(std::time::Duration::from_millis(600));
    f.h.click(zonus_ui::Point::new(o.x + x + w / 2.0, o.y + y + h / 2.0));
    f.deliver();
    assert!(
        f.app.audio.handle.is_lane_soloed(cg, 0),
        "row 0 soloed in the engine"
    );
    assert_eq!(
        f.app.session.project.graph().history_mark().depth,
        d,
        "runtime only: no undo step"
    );
    let after = fold(&mut f);
    assert!(
        after.controls[0].soloed && !after.controls[1].soloed,
        "its S lit, the other's not"
    );
    // The other row is silent: dimmed across the whole region.
    let (ry, rh) = after.rows[1];
    let whole = after.dims.iter().any(|&(dx, dy, dw, _)| {
        dy >= ry
            && dy < ry + rh
            && dx <= after.x.max(0.0) + 1.0
            && dx + dw >= after.x + after.w - 1.0
    });
    assert!(whole, "row 1 dimmed whole: {:?}", after.dims);
    // Shut, its rows cannot be heard alone.
    let disclosure = {
        let a = &mut f.app.arrangement;
        let s = a.lanes_scene(&f.app.session.project, &f.app.view);
        let c = s.clips.iter().find(|c| c.id == cg).unwrap().clone();
        c.disclosure.expect("a disclosure")
    };
    // Drawn from its top-left, 18 by 16 (`DISCLOSURE_W`, `DISCLOSURE_H`).
    let (dx, dy, _) = disclosure;
    f.h.advance(std::time::Duration::from_millis(600));
    f.h.click(zonus_ui::Point::new(o.x + dx + 9.0, o.y + dy + 8.0));
    f.deliver();
    assert!(
        !f.app.audio.handle.any_lane_soloed(cg),
        "the solos went with the folder"
    );
    let _ = std::fs::remove_dir_all(dir);
}
