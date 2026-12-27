//! A name opened by a second plain click on it (`ClickToEdit.h`): the first click selects, the
//! second, on the name of what is now selected, opens its field.

use super::*;
use crate::gui::clips::NameTarget;
use zonus_app_core::arrangement_naming as naming;

fn click(f: &mut Fixture, at: zonus_ui::Point) {
    f.h.advance(std::time::Duration::from_millis(600));
    f.h.click(at);
    f.deliver();
}

#[test]
fn a_second_click_on_a_markers_name_names_it() {
    let mut f = Fixture::new();
    f.app.session.project.add_marker(48000, "Intro", 0, 0);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let markers = f.app.views[0].1.arrangement.as_ref().unwrap().markers;
    let Some(markers) = markers else {
        return;
    };
    let m = f.h.ui.rect(markers).unwrap();
    let x0 = f.app.arrangement.on_screen(&f.app.view, 1.0).unwrap();
    // On the name's text, right of the flag: once it was no target at all.
    let on_name = zonus_ui::Point::new(m.x + x0 + 16.0, m.y + 7.0);
    click(&mut f, on_name);
    assert_eq!(
        f.app.view.selected_markers(),
        [0],
        "the first click selects"
    );
    assert_eq!(f.app.naming, None);
    // The second click, with the twitch of a real hand: a pixel is no drag.
    f.h.advance(std::time::Duration::from_millis(600));
    f.h.press(zonus_ui::PointerButton::Primary, on_name);
    f.deliver();
    let twitch = zonus_ui::Point::new(on_name.x + 1.0, on_name.y);
    f.h.move_to(twitch);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, twitch);
    f.deliver();
    assert_eq!(
        f.app.session.project.markers().markers()[0].start,
        48000,
        "not moved"
    );
    assert!(
        matches!(f.app.naming, Some(NameTarget::Marker { index: 0, .. })),
        "{:?}",
        f.app.naming
    );
    f.h.type_text("Verse");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    assert_eq!(f.app.session.project.markers().markers()[0].name, "Verse");
    assert_eq!(
        f.app.session.project.markers().markers().len(),
        1,
        "no new marker"
    );
}

#[test]
fn a_second_click_on_a_takes_name_names_it_and_leaves_the_comp() {
    let Some((dir, copy)) = corpus_copy("comps.zproj", "take-name") else {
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
    let p = &f.app.session.project;
    let take = zonus_app_core::arrangement_folds::first_take_on(p, cg, 0).expect("a take");
    let r = f
        .app
        .arrangement
        .take_name_rect(p, &f.app.view, take)
        .unwrap();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let on_name = zonus_ui::Point::new(o.x + r.0 + 6.0, o.y + r.1 + r.3 / 2.0);

    click(&mut f, on_name);
    assert!(
        f.app.view.is_take_selected(take),
        "the first click selects the take"
    );
    let segments = |f: &Fixture| f.app.session.project.comp_segments(cg);
    let comped = segments(&f);
    click(&mut f, on_name);
    let want = naming::Target {
        kind: naming::Kind::Take,
        id: take,
        index: None,
    };
    assert_eq!(f.app.naming, Some(NameTarget::Lanes(want)));
    assert_eq!(segments(&f), comped, "naming does not comp");
    f.h.type_text("Best take");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let name = f.app.session.project.graph().get_box(take).unwrap();
    assert_eq!(
        name.get(zonus_model::schema::key::NAME).to_text(),
        "Best take"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_double_click_on_a_tracks_bare_header_names_it() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "headername") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.app.view.select_track(None);
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let lane = f.app.arrangement.lanes()[0];
    let track = f.app.arrangement.rows.tracks[lane.index].id;
    // Somewhere on the header with no control under it: the bare body.
    let a = &f.app.arrangement;
    let top = (f64::from(lane.top) - a.scroll_y) as f32;
    let (lo, hi) = (top + 4.0, top + lane.height as f32 - 8.0);
    let bare = (0..60)
        .flat_map(|j| (0..40).map(move |i| (4.0 + i as f32 * 6.0, lo + j as f32 * 2.0)))
        .filter(|(_, y)| *y < hi)
        .find(|&(x, y)| a.slot_at(x, y).is_none() && a.on_disclosure(x, y).is_none())
        .expect("a bare spot on the header");
    f.h.advance(std::time::Duration::from_millis(600));
    f.h.double_click(zonus_ui::Point::new(o.x + bare.0, o.y + bare.1));
    f.deliver();
    assert_eq!(f.app.naming, Some(NameTarget::Track(track)), "at {bare:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A name field stays over its name (C++ `keepNameEntryAnchored`): the arrangement drawn again
/// with nothing moved leaves it open; a zoom moves the name, and the field closes keeping what was
/// typed -- a clip's in the lanes, a track's in the headers.
#[test]
fn a_zoom_that_moves_a_name_closes_its_field_keeping_what_was_typed() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "anchored") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lane = f.app.arrangement.lanes()[0];
    let track = f.app.arrangement.rows.tracks[lane.index].id;
    let clip = f.app.session.project.clip_ids(track)[0];
    let name_of = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(clip)
            .map(|b| b.get(zonus_model::schema::key::NAME).to_text())
            .unwrap_or_default()
    };

    f.with(|a, h| a.open_clip_name(h.ui(), clip));
    f.deliver();
    assert!(
        matches!(f.app.naming, Some(NameTarget::Lanes(t)) if t.kind == naming::Kind::Clip),
        "the clip's field is open: {:?}",
        f.app.naming
    );
    f.h.type_text("Typed");
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    assert!(f.app.naming.is_some(), "nothing moved: still open");
    f.command(commands::ZOOM_IN_HORIZONTAL);
    assert_eq!(
        f.app.naming, None,
        "the zoom moved the name: the field closed"
    );
    assert_eq!(name_of(&f), "Typed", "and kept what was typed");

    f.with(|a, h| a.open_track_name(h.ui(), track));
    f.deliver();
    assert_eq!(f.app.naming, Some(NameTarget::Track(track)));
    f.h.type_text("Lead");
    f.command(commands::ZOOM_IN_VERTICAL);
    assert_eq!(
        f.app.naming, None,
        "a vertical zoom moves the header's name"
    );
    assert_eq!(f.app.session.project.track_name(track), "Lead");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tab_to_a_name_off_screen_scrolls_the_view_to_it_first() {
    use zonus_model::midi_clip::MidiClip;
    use zonus_model::tempo_map::PPQN;
    let mut f = Fixture::new();
    for _ in 0..14 {
        f.command(commands::ADD_TRACK);
    }
    let p = &mut f.app.session.project;
    let first = (p.tracks().into_iter())
        .find(|t| p.caps(*t).is_some_and(|c| c.allows_clips()))
        .unwrap();
    let clip = |bar: i64, name: &str| {
        let mut c = MidiClip::default();
        c.name = name.into();
        c.timeline_start_tick = bar * 4 * i64::from(PPQN);
        c.window_length_ticks = 4 * i64::from(PPQN);
        c
    };
    let a = p.add_midi_clip_box(first, &clip(0, "Near"));
    let b = p.add_midi_clip_box(first, &clip(200, "Far"));
    p.add_marker(0, "Intro", 0, 0);
    p.add_marker(48000 * 400, "Outro", 0, 0);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let inside = |f: &Fixture, r: Option<(f32, f32, f32, f32)>| {
        let a = &f.app.arrangement;
        r.is_some_and(|(x, y, w, h)| {
            x >= 0.0 && y >= 0.0 && x + w <= a.width as f32 && y + h <= a.height as f32
        })
    };

    // A clip: Tab from the first one's name to the next, 200 bars on.
    f.app.view.select_clip(a);
    f.with(|app, h| app.open_clip_name(h.ui(), a));
    f.deliver();
    println!(
        "opened {:?}, rect {:?}, next {:?}",
        f.app.naming,
        f.app
            .arrangement
            .clip_name_rect(&f.app.session.project, &f.app.view, a),
        zonus_app_core::name_tab::next_clip(&f.app.session.project, a, true)
    );
    let x0 = f.app.arrangement.scroll_x;
    f.h.key(zonus_ui::NamedKey::Tab);
    f.deliver();
    let p = &f.app.session.project;
    let rect = f.app.arrangement.clip_name_rect(p, &f.app.view, b);
    println!(
        "clip: scroll {x0} -> {}, name {rect:?} in {} x {}",
        f.app.arrangement.scroll_x, o.w, o.h
    );
    assert!(
        matches!(f.app.naming, Some(NameTarget::Lanes(t)) if t.id == b),
        "{:?}",
        f.app.naming
    );
    assert!(inside(&f, rect), "the far clip's name on screen");
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();

    // A track: Tab from the last whose name shows to the one below the view.
    f.app.arrangement.scroll_to(&f.app.view, 0.0, 0.0);
    f.with(|a, h| a.show_arrangement(h.ui()));
    f.deliver();
    let ids: Vec<_> = (f.app.arrangement.rows.tracks.iter())
        .filter(|t| t.caps.can_be_renamed())
        .map(|t| t.id)
        .collect();
    let shown = (ids.iter())
        .rposition(|t| inside(&f, f.app.arrangement.track_name_rect(*t)))
        .expect("a track name on screen");
    assert!(shown + 1 < ids.len(), "a track below the view");
    let below = ids[shown + 1];
    assert!(!inside(&f, f.app.arrangement.track_name_rect(below)));
    f.with(|a, h| a.open_track_name(h.ui(), ids[shown]));
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Tab);
    f.deliver();
    let rect = f.app.arrangement.track_name_rect(below);
    println!(
        "track: scroll y {}, name {rect:?}",
        f.app.arrangement.scroll_y
    );
    assert_eq!(f.app.naming, Some(NameTarget::Track(below)));
    assert!(inside(&f, rect), "its name on screen");
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();

    // A marker: Tab from the first to the one 400 seconds on; the lanes scroll across.
    let Some(markers) = f.app.views[0].1.arrangement.as_ref().unwrap().markers else {
        return;
    };
    let mh = f.h.ui.rect(markers).unwrap().h;
    f.app.arrangement.scroll_to(&f.app.view, 0.0, 0.0);
    f.with(|a, h| a.show_arrangement(h.ui()));
    f.with(|a, h| a.open_marker_name(h.ui(), 0));
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Tab);
    f.deliver();
    let p = &f.app.session.project;
    let rect = f.app.arrangement.marker_name_rect(p, &f.app.view, 1, mh);
    println!(
        "marker: scroll x {}, name {rect:?}",
        f.app.arrangement.scroll_x
    );
    assert!(
        matches!(f.app.naming, Some(NameTarget::Marker { index: 1, .. })),
        "{:?}",
        f.app.naming
    );
    assert!(
        rect.is_some_and(|(x, ..)| x >= 0.0 && x < f.app.arrangement.width as f32),
        "the outro's name on screen"
    );
}
