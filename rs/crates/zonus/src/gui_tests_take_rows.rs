//! A folder's new-row strip as the app drives it: where the dropped take lands when the comp's last
//! row holds a take whose file is gone.

use super::*;
use zonus_box::Uuid;
use zonus_model::schema::key;

/// C++ drops on the strip at `cg->getNumLanes()`, and its reconcile makes a row only for a take it
/// can build (`ProjectTakes.cpp`, `ensureLanes`): a take whose file is gone makes none, so the take
/// dropped there lands on that take's lane, not one below it.
#[test]
fn a_clip_dropped_on_the_strip_lands_after_the_rows_that_play() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "strip-missing") else {
        return;
    };
    // The file of the take on the comp's last row goes.
    let doc = zonus_box::json::parse(&std::fs::read_to_string(copy.join("project.json")).unwrap())
        .unwrap();
    let boxes = doc.get("graph").get("boxes");
    let last = (boxes.as_array().unwrap().iter())
        .filter(|b| b.get("type").to_text() == "AudioClip")
        .max_by_key(|b| b.get("props").get(key::TAKE_LANE).to_int())
        .unwrap();
    let media = last.get("props").get(key::MEDIA).to_text();
    std::fs::remove_file(copy.join("media").join(&media)).unwrap();

    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let (track, cg) = {
        let p = &f.app.session.project;
        (p.tracks().into_iter())
            .find_map(|t| p.comp_group_ids(t).first().map(|cg| (t, *cg)))
            .expect("a comp")
    };
    // The take that plays goes out onto the track as the clip to drag; the comp keeps the one whose
    // file is gone, on row 0 once the rows close up.
    let clip = {
        let p = &mut f.app.session.project;
        let tc = p.time_conv();
        let b = p.graph().get_box(cg).unwrap();
        let end = zonus_model::boxtime::start(b, &tc) + zonus_model::boxtime::loop_length(b, &tc);
        let plays = (p.take_ids(cg).into_iter())
            .find(|t| !p.is_clip_media_missing(*t))
            .expect("a take that plays");
        let clip = p.move_take_to_track(plays, track, end + tc.rate() as i64);
        p.set_comp_expanded(cg, true);
        clip
    };
    let missing: Vec<(Uuid, i32)> = {
        let p = &f.app.session.project;
        (p.take_ids(cg).into_iter())
            .map(|t| (t, p.take_lane(t)))
            .collect()
    };
    assert!(
        !clip.is_nil() && missing.len() == 1,
        "a clip, and one take left: {missing:?}"
    );
    assert!(f.app.session.project.is_clip_media_missing(missing[0].0));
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
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(zonus_ui::Point::new(from.x - 30.0, from.y));
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let p = &f.app.session.project;
    let made = (p.take_ids(cg).into_iter())
        .find(|t| *t != missing[0].0)
        .expect("a take made by the drop");
    println!(
        "the missing take on lane {}; the dropped one on lane {}",
        missing[0].1,
        p.take_lane(made)
    );
    assert_eq!(
        p.take_lane(made),
        0,
        "C++'s row count is 0: the missing take makes no row"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// C++ builds a runtime clip for a take only when its file resolves, and its reconcile makes a row
/// (`ensureLanes`) only for a take it built, so `getNumLanes()` -- what the arrangement draws, the
/// folder's height and what a click can hit -- counts the takes that play: a last row whose only
/// take has no file is not drawn, and Locate... brings it back.
#[test]
fn a_take_whose_file_is_missing_draws_no_row_until_it_is_located() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "rows-missing") else {
        return;
    };
    let doc = zonus_box::json::parse(&std::fs::read_to_string(copy.join("project.json")).unwrap())
        .unwrap();
    let boxes = doc.get("graph").get("boxes");
    let last = (boxes.as_array().unwrap().iter())
        .filter(|b| b.get("type").to_text() == "AudioClip")
        .max_by_key(|b| b.get("props").get(key::TAKE_LANE).to_int())
        .unwrap();
    let media = last.get("props").get(key::MEDIA).to_text();
    let moved = dir.join("found elsewhere.wav");
    std::fs::rename(copy.join("media").join(&media), &moved).unwrap();

    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let cg = {
        let p = &mut f.app.session.project;
        let cg = (p.tracks().into_iter())
            .find_map(|t| p.comp_group_ids(t).first().copied())
            .expect("a comp");
        p.set_comp_expanded(cg, true);
        cg
    };
    let rows = |f: &mut Fixture| -> (usize, usize, Vec<(f32, f32)>, f32) {
        f.with(|a, h| a.refresh_arrangement(h.ui()));
        f.deliver();
        let s = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
        assert!(!s.folds.is_empty(), "the folder is on screen");
        let fold = s.folds[0].clone();
        let takes = s
            .clips
            .iter()
            .filter(|c| c.y >= fold.y && c.y < fold.y + fold.h && c.x >= fold.x)
            .count();
        (fold.rows.len(), takes, fold.rows.clone(), fold.strip.0)
    };
    // What C++ counts: the highest lane of a take that plays, plus one.
    let playing = |f: &Fixture| -> i32 {
        let p = &f.app.session.project;
        (p.take_ids(cg).into_iter())
            .filter(|t| p.plays_media(*t))
            .map(|t| p.take_lane(t) + 1)
            .max()
            .unwrap_or(0)
    };
    let every = {
        let p = &f.app.session.project;
        (p.take_ids(cg).into_iter())
            .map(|t| p.take_lane(t) + 1)
            .max()
            .unwrap()
    };
    let want = playing(&f);
    let (n, takes, rects, strip) = rows(&mut f);
    println!(
        "every take {every} rows, playing {want}; drawn {n} rows, {takes} takes: {rects:?}, strip at {strip}"
    );
    assert!(want < every, "the fixture's last row is missing its file");
    assert_eq!(n as i32, want.max(1), "the rows C++ draws: {rects:?}");
    assert_eq!(takes as i32, want, "a take with no file is not drawn");
    assert_eq!(
        zonus_app_core::track_layout::take_lane_count(&f.app.session.project, cg),
        want
    );

    // Locate... finds the file: the row comes back.
    f.s.answers.push_back(Some(0));
    f.s.files.push_back(vec![moved]);
    f.with(|a, h| a.report_missing(h));
    let (n, takes, rects, _) = rows(&mut f);
    println!("located: {n} rows, {takes} takes: {rects:?}");
    assert_eq!(n as i32, every, "the row is back once its file is");
    assert_eq!(takes as i32, every);
    let _ = std::fs::remove_dir_all(&dir);
}
