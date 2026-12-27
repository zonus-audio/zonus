//! The View menu driven as the app is: the marker lane put away and back, the ticks, Auto-scroll
//! following the playhead while the transport rolls, Scroll to Playhead.

use super::*;

#[test]
fn view_toggles_hide_the_marker_lane_tick_and_the_view_follows_the_playhead() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "viewcmds") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    // The tempo lane sits under the marker lane: it moves up by the marker lane's row and bar
    // when that goes, and back when it returns.
    let tempo = f.app.views[0].1.arrangement.as_ref().unwrap().tempo;
    let shown = f.app.model.settings.marker_lane_visible;
    let tempo_y = |f: &Fixture| f.h.ui.rect(tempo).unwrap().y;
    let before = tempo_y(&f);
    f.command(commands::SHOW_MARKERS);
    assert_ne!(f.app.model.settings.marker_lane_visible, shown);
    let moved = tempo_y(&f) - before;
    assert!(
        if shown { moved < -20.0 } else { moved > 20.0 },
        "the marker lane came or went: the tempo lane moved {moved}"
    );
    f.command(commands::SHOW_MARKERS);
    assert_eq!(tempo_y(&f), before, "and back");

    let tick = |f: &Fixture, id| (f.app.ticked())(id);
    let snap = tick(&f, commands::TOGGLE_SNAP);
    f.command(commands::TOGGLE_SNAP);
    assert_eq!(
        tick(&f, commands::TOGGLE_SNAP),
        snap.map(|s| !s),
        "the menu's tick follows"
    );

    // Zoomed in, rolling from far right of the view: Auto-scroll takes the view along.
    f.app.view.set_zoom_x(f.app.view.zoom_x() * 16.0);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    assert!(!f.app.model.settings.autoscroll);
    f.command(commands::AUTOSCROLL);
    assert_eq!(tick(&f, commands::AUTOSCROLL), Some(true));
    let t = f.app.audio.transport().clone();
    let rate = t.sample_rate().max(1.0);
    let w = f.app.arrangement.width;
    // A time well past the first screen, inside the content.
    let seconds = f.app.arrangement.seconds_at_x(&f.app.view, w * 1.5);
    t.set_position((seconds * rate) as i64);
    t.play();
    f.with(|a, h| a.follow_playhead(h.ui(), Instant::now()));
    let px = f.app.arrangement.x_of_seconds(&f.app.view, seconds);
    t.stop();
    assert!(
        (f.app.arrangement.scroll_x - (px - (w * 0.4).floor())).abs() < 2.0,
        "the playhead held 40 % in: scroll {} for a playhead at {px}",
        f.app.arrangement.scroll_x
    );
    f.with(|a, h| {
        a.arrangement.scroll_to(&a.view, 0.0, 0.0);
        a.view_command(h.ui(), commands::SCROLL_TO_PLAYHEAD);
    });
    assert!(
        (f.app.arrangement.scroll_x - (px - w / 2.0).floor()).abs() < 2.0,
        "Scroll to Playhead centres it: {}",
        f.app.arrangement.scroll_x
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn manual_horizontal_scroll_takes_priority_over_playhead_follow() {
    for mode in [0, 1] {
        let mut f = Fixture::new();
        let project = &mut f.app.session.project;
        let track = project.add_track("Track", zonus_box::Uuid::nil());
        let mut clip = zonus_model::midi_clip::MidiClip::default();
        clip.window_length_ticks = 64 * i64::from(zonus_model::tempo_map::PPQN);
        project.add_midi_clip_box(track, &clip);
        f.app.view.set_zoom_x(8.0);
        f.app.model.settings.autoscroll = true;
        f.app.model.settings.autoscroll_mode = mode;
        f.with(|a, h| a.refresh_arrangement(h.ui()));
        f.deliver();

        let lanes = f.app.main_arrangement().unwrap().lanes;
        let rect = f.h.ui.rect(lanes).unwrap();
        let at = zonus_ui::Point::new(rect.x + 100.0, rect.y + 20.0);
        let t = f.app.audio.transport().clone();
        let width = f.app.arrangement.width;
        let now = Instant::now();
        let tick_at = |f: &mut Fixture, x, ms| {
            t.set_position(
                f.app
                    .arrangement
                    .sample_at_x(&f.app.session.project, &f.app.view, x),
            );
            f.with(|a, h| a.follow_playhead(h.ui(), now + Duration::from_millis(ms)));
        };
        let px = width * 2.0;
        t.play();
        tick_at(&mut f, px, 0);
        let followed = f.app.arrangement.scroll_x;

        // A small leftward scroll leaves the playhead visible, beyond the smooth follow line.
        f.h.scroll_pixels(at, 24.0, 0.0);
        f.deliver();
        let left = f.app.arrangement.scroll_x;
        assert!(left < followed && px < left + width);
        tick_at(&mut f, px + 2.0, 33);
        assert_eq!(f.app.arrangement.scroll_x, left, "mode {mode}");
        let px_before_page = if mode == 0 {
            tick_at(&mut f, left + width * 0.8, 99);
            assert_eq!(f.app.arrangement.scroll_x, left);
            let near_edge = left + width * 0.86;
            tick_at(&mut f, near_edge, 132);
            assert_eq!(f.app.arrangement.scroll_x, left, "no jump as it starts");
            let during_return = near_edge + 4.0;
            tick_at(&mut f, during_return, 832);
            let partial = f.app.arrangement.scroll_x;
            assert!(partial > left && during_return - partial > width * 0.4 + 2.0);

            f.h.scroll_pixels(at, 24.0, 0.0);
            f.deliver();
            let interrupted = f.app.arrangement.scroll_x;
            assert!(interrupted < partial);
            tick_at(&mut f, during_return + 2.0, 900);
            assert_eq!(f.app.arrangement.scroll_x, interrupted);

            let near_edge = interrupted + width * 0.86;
            tick_at(&mut f, near_edge, 933);
            assert_eq!(f.app.arrangement.scroll_x, interrupted);
            let finished_at = near_edge + 8.0;
            tick_at(&mut f, finished_at, 1933);
            let expected = finished_at - (width * 0.4).floor();
            assert!((f.app.arrangement.scroll_x - expected).abs() < 2.0);
            finished_at
        } else {
            let edge = left + width + 2.0;
            tick_at(&mut f, edge, 99);
            assert!(f.app.arrangement.scroll_x > left, "page mode jumps");
            edge
        };

        // Paging ahead with the scrollbar holds the view until the playhead catches up.
        let bar =
            f.h.access()
                .all(Role::ScrollBar)
                .iter()
                .filter_map(|node| f.h.ui.rect(node.widget()))
                .find(|bar| bar.x == rect.x && bar.w == rect.w && bar.y >= rect.bottom())
                .unwrap();
        f.h.click(zonus_ui::Point::new(bar.right() - 2.0, bar.y + bar.h / 2.0));
        f.deliver();
        let right = f.app.arrangement.scroll_x;
        assert!(right > px_before_page + 2.0);
        tick_at(&mut f, px_before_page + 2.0, 1966);
        assert_eq!(f.app.arrangement.scroll_x, right);
        tick_at(&mut f, right + 2.0, 1999);

        // A small manual pan with the playhead still visible must respect the follow line.
        let before_pan = right;
        f.h.scroll_pixels(at, -1.0, 0.0);
        f.deliver();
        let right = f.app.arrangement.scroll_x;
        assert!(right > before_pan && right < before_pan + 2.0);
        let resume_at = right
            + if mode == 0 {
                (width * 0.4).floor()
            } else {
                width
            };
        tick_at(&mut f, resume_at - 2.0, 2032);
        assert_eq!(f.app.arrangement.scroll_x, right, "mode {mode}");
        tick_at(&mut f, resume_at + 2.0, 2065);
        assert!(
            f.app.arrangement.scroll_x > right,
            "follow resumes in mode {mode}"
        );

        f.h.scroll_pixels(at, (width * 2.0) as f32, 0.0);
        f.deliver();
        let far_left = f.app.arrangement.scroll_x;
        assert!(far_left + width < resume_at + 2.0);
        tick_at(&mut f, resume_at + 4.0, 2098);
        assert_eq!(f.app.arrangement.scroll_x, far_left);
        f.command(commands::SCROLL_TO_PLAYHEAD);
        assert!(f.app.arrangement.scroll_x > far_left);
    }
}

#[test]
fn a_drag_on_the_ruler_loops_that_span_and_the_lanes_shade_it() {
    let mut f = Fixture::new();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let ruler = f.app.views[0].1.arrangement.as_ref().unwrap().ruler;
    let r = f.h.ui.rect(ruler).unwrap();
    let at = |x: f32| zonus_ui::Point::new(r.x + x, r.y + r.h / 2.0);
    f.h.press(zonus_ui::PointerButton::Primary, at(100.0));
    f.deliver();
    f.h.move_to(at(200.0));
    f.deliver();
    let t = f.app.audio.transport().clone();
    assert!(t.is_looping(), "live while dragging");
    f.h.release(zonus_ui::PointerButton::Primary, at(200.0));
    f.deliver();
    let (s, e, on) = f.app.session.project.view_loop_region();
    assert!(on && e > s, "kept with the project: {s}..{e}");
    assert_eq!((t.loop_start(), t.loop_end()), (s, e));
    let lanes = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let band = f
        .app
        .arrangement
        .region_band(&f.app.session.project, &f.app.view, Some((s, e)));
    assert!(
        band.is_some() && lanes.loop_band.is_none(),
        "the scene's band is the app's to set"
    );
    assert!(
        !f.app.session.project.graph().can_undo(),
        "a loop region is no undo step"
    );
}

#[test]
fn a_double_click_adds_a_tempo_point_and_delete_takes_the_tempo_lanes_selection() {
    let mut f = Fixture::new();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let tempo = f.app.views[0].1.arrangement.as_ref().unwrap().tempo;
    let r = f.h.ui.rect(tempo).unwrap();
    let n = f.app.session.project.tempo_map().points().len();
    f.h.double_click(zonus_ui::Point::new(r.x + 112.0, r.y + 4.0));
    f.deliver();
    assert_eq!(
        f.app.session.project.tempo_map().points().len(),
        n + 1,
        "a point"
    );
    // Pressed, it is selected and the tempo lane has the keys: Delete takes it, not a clip.
    let (px, py) = {
        let s = f
            .app
            .arrangement
            .tempo_scene(&f.app.session.project, &f.app.view, r.h);
        let d = s.dots.last().unwrap();
        (d.x, d.y)
    };
    f.h.click(zonus_ui::Point::new(r.x + px, r.y + py));
    f.deliver();
    assert!(
        f.app.view.is_tempo_point_selected(n as i32),
        "selected by the press"
    );
    assert!(f.key("Backspace"));
    f.deliver();
    assert_eq!(
        f.app.session.project.tempo_map().points().len(),
        n,
        "deleted by the key"
    );
}

#[test]
fn while_an_envelope_plays_a_control_shows_its_value_and_a_drag_is_not_committed() {
    use zonus_app_core::track_slots::Slot;
    let Some((dir, copy)) = corpus_copy("automation.zproj", "follow") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let track = {
        let p = &f.app.session.project;
        p.tracks()
            .into_iter()
            .find(|t| {
                !p.find_automation_lane(*t, zonus_model::schema::key::GAIN)
                    .is_nil()
            })
            .expect("a track with a volume envelope")
    };
    // Rolled for half a second, the engine plays the envelope and the header follows it.
    f.command(commands::RETURN_TO_START);
    f.key("Space");
    let block = f.app.audio.config.as_ref().unwrap().max_frames as usize;
    f.backend
        .pump(&zonus_io_api::DeviceId("speakers".into()), 24000 / block);
    f.app.idle(&mut f.h.ui, std::time::Instant::now());
    let shown = f
        .app
        .arrangement
        .automated
        .iter()
        .find(|(t, _)| *t == track)
        .and_then(|(_, a)| a.gain);
    assert!(shown.is_some(), "the header shows the envelope's gain");
    f.key("Space");
    f.deliver();

    // A fader drag on it is heard while held and not kept: the envelope reads that control.
    let before = f
        .app
        .session
        .project
        .track_box(track)
        .unwrap()
        .get(zonus_model::schema::key::GAIN)
        .to_double();
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let (_, _, r) = (0..200)
        .flat_map(|x| (0..o.h as i32).map(move |y| (x, y)))
        .find_map(|(x, y)| {
            f.app
                .arrangement
                .slot_at(x as f32, y as f32)
                .filter(|(id, s, _)| *id == track && *s == Slot::Fader)
        })
        .expect("the track's fader");
    let at = zonus_ui::Point::new(o.x + r.x as f32 + 4.0, o.y + (r.y + r.h / 2) as f32);
    f.h.press(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    let after = f
        .app
        .session
        .project
        .track_box(track)
        .unwrap()
        .get(zonus_model::schema::key::GAIN)
        .to_double();
    assert_eq!(
        after, before,
        "not committed while the envelope reads the fader"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn snap_the_view_toggles_and_the_dock_layout_are_kept_in_ui_json() {
    use zonus_app_core::dock_layout::DockLayout;
    use zonus_app_core::ui_settings::UiSettings;
    let dir = std::env::temp_dir().join(format!("zonus-view-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Another program's key, there before: kept.
    std::fs::write(dir.join("ui.json"), r#"{"exportTailSeconds": 7.5}"#).unwrap();
    let mut f = Fixture::new();
    f.app.model.dir = Some(dir.clone());
    let snap = f.app.view.is_snap_enabled();
    let markers = f.app.model.settings.marker_lane_visible;
    f.command(commands::TOGGLE_SNAP);
    f.command(commands::SHOW_MARKERS);
    let (on_disk, read) = UiSettings::load(&dir);
    assert!(read);
    assert_eq!(on_disk.snap_enabled, !snap, "snap kept");
    assert_eq!(
        on_disk.marker_lane_visible, !markers,
        "the marker lane kept"
    );
    assert_eq!(
        on_disk.export_tail_seconds, 7.5,
        "another program's key left alone"
    );

    let text = |l: &DockLayout| {
        zonus_box::json::to_string(&l.to_value(), zonus_box::json::Spacing::Compact)
    };
    let before = text(&f.app.model.layout);
    f.command(commands::SHOW_MIXER);
    let (on_disk, _) = UiSettings::load(&dir);
    let stored = text(&DockLayout::from_value(&on_disk.dock_layout));
    assert_ne!(before, text(&f.app.model.layout), "the mixer came or went");
    assert_eq!(
        stored,
        text(&f.app.model.layout),
        "the dock layout kept as it is now"
    );
    assert_eq!(on_disk.export_tail_seconds, 7.5);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_panel_opened_on_a_track_is_never_kept_in_ui_json() {
    use zonus_app_core::dock_layout::{DockLayout, DockNode, DockWindow, Orientation};
    use zonus_app_core::fx_track_panels::panel_id_for;
    use zonus_app_core::shell_model::ShellModel;
    use zonus_app_core::ui_settings::UiSettings;
    let dir = std::env::temp_dir().join(format!("zonus-owned-panels-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    f.app.model.dir = Some(dir.clone());
    let id = panel_id_for(zonus_box::Uuid::new_v4());
    // Docked in the main window and floating in one of its own, as a person leaves them.
    let docked = panel_id_for(zonus_box::Uuid::new_v4());
    let layout = &mut f.app.model.layout;
    layout.windows[0]
        .root
        .split_insert(&docked, Orientation::Horizontal, false);
    layout.windows.push(DockWindow {
        id: "float-1".into(),
        is_main: false,
        x: 80,
        y: 80,
        w: 480,
        h: 360,
        always_on_top: false,
        root: DockNode::tabs(&[&id], 0),
    });
    // A change of its own writes the layout.
    f.command(commands::SHOW_MIXER);
    let (on_disk, read) = UiSettings::load(&dir);
    assert!(read, "the layout was written");
    let stored = DockLayout::from_value(&on_disk.dock_layout);
    assert_eq!(stored.count_panel(&id), 0, "{id} not written");
    assert_eq!(stored.count_panel(&docked), 0, "{docked} not written");
    assert_eq!(
        stored.windows.len(),
        1,
        "its floating window not written either"
    );
    assert!(stored.mentions_panel("mixer"), "the rest written");

    // An older ui.json that holds one: the next start drops it rather than show an empty panel.
    let mut old = on_disk.clone();
    old.dock_layout = f.app.model.layout.to_value();
    assert_eq!(DockLayout::from_value(&old.dock_layout).count_panel(&id), 1);
    let model = ShellModel::from_parts(
        None,
        old,
        f.app.model.keymap.clone(),
        f.app.model.macros.clone(),
    );
    assert_eq!(model.layout.count_panel(&id), 0, "{id} not restored");
    assert_eq!(
        model.layout.count_panel(&docked),
        0,
        "{docked} not restored"
    );
    assert_eq!(model.layout.windows.len(), 1, "nor its empty window");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_arrangement_shows_the_project_and_scrolls_zooms_and_locates_as_one() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "arrangement") else {
        return;
    };
    let mut f = Fixture::new();
    f.s.folders.push_back(copy);
    f.command(commands::OPEN_PROJECT);
    // The lanes report their size on the first frame; the app sizes the arrangement by it.
    f.deliver();
    let panel_rect = |f: &Fixture, w: zonus_ui::WidgetId| f.h.ui.rect(w).unwrap();
    let panel = f.app.views[0].1.arrangement.as_ref().unwrap();
    let (ruler, lanes, headers) = (panel.ruler, panel.lanes, panel.headers);
    let lane_r = panel_rect(&f, lanes);
    assert_eq!(
        (f.app.arrangement.width, f.app.arrangement.height),
        (f64::from(lane_r.w), f64::from(lane_r.h)),
        "the viewport is the lanes strip"
    );
    assert!(
        !f.app.arrangement.lanes().is_empty(),
        "the project's tracks are lanes"
    );
    // One scroll for every strip: the ruler, the headers and the lanes start where it says.
    assert_eq!(panel_rect(&f, ruler).x, lane_r.x);
    assert_eq!(panel_rect(&f, headers).y, lane_r.y);

    // Zoomed in from the View menu's command until there is room to scroll, and scrolled into it.
    while f.app.arrangement.content_width(&f.app.view) < f.app.arrangement.width * 3.0 {
        f.command(commands::ZOOM_IN_HORIZONTAL);
    }
    let zoom = f.app.view.zoom_x();
    let mid = f.app.arrangement.width;
    f.app.arrangement.scroll_to(&f.app.view, mid, 0.0);

    // ⌘ and the wheel over the lanes: zoomed, the time under the pointer held still.
    let at = zonus_ui::Point::new(lane_r.x + 300.0, lane_r.y + 20.0);
    let before = f
        .app
        .arrangement
        .seconds_at_x(&f.app.view, f.app.arrangement.scroll_x + 300.0);
    f.h.hold(zonus_ui::Modifiers {
        meta: true,
        ..Default::default()
    });
    f.h.wheel(at, 0.0, 1.0);
    f.h.release_modifiers();
    f.deliver();
    assert_eq!(f.app.view.zoom_x(), zoom * 1.25);
    let after = f
        .app
        .arrangement
        .seconds_at_x(&f.app.view, f.app.arrangement.scroll_x + 300.0);
    assert!((before - after).abs() < 1e-6, "{before} -> {after}");

    // ⇧ and the wheel scroll sideways, over the header column too.
    let x0 = f.app.arrangement.scroll_x;
    f.h.hold(zonus_ui::Modifiers {
        shift: true,
        ..Default::default()
    });
    f.h.wheel(at, 0.0, -2.0);
    f.h.release_modifiers();
    f.deliver();
    assert!(f.app.arrangement.scroll_x > x0, "scrolled right from {x0}");

    // The wheel's roles are the keymap's: given ⇧, the horizontal zoom takes the wheel from it.
    use zonus_app_core::keymap_defaults::role;
    let km = &mut f.app.model.keymap;
    km.set_gesture(role::WHEEL_ZOOM_H, zonus_app_core::keys::Mods::SHIFT);
    let zoom = f.app.view.zoom_x();
    f.h.hold(zonus_ui::Modifiers {
        shift: true,
        ..Default::default()
    });
    f.h.wheel(at, 0.0, 1.0);
    f.h.release_modifiers();
    f.deliver();
    assert_eq!(f.app.view.zoom_x(), zoom * 1.25, "⇧ now zooms");

    // A click on the ruler puts the playhead there, on the grid as the view snaps (C++
    // `TimeRuler::mouseUp`), and the lanes draw it on that grid line.
    let r = panel_rect(&f, ruler);
    f.h.click(zonus_ui::Point::new(r.x + 200.0, r.y + 10.0));
    f.deliver();
    let a = &f.app.arrangement;
    let want = a.grid_sample_at_x(
        &f.app.session.project,
        &f.app.view,
        a.scroll_x + 200.0,
        f.app.view.is_snap_enabled(),
    );
    assert_eq!(
        f.app.audio.transport().position(),
        want,
        "the playhead on the click's grid line"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cycle_snap_resolution_names_the_resolution_it_moved_to() {
    let mut f = Fixture::new();
    let before = f.app.view.snap_grid();
    f.command(commands::CYCLE_SNAP_RESOLUTION);
    assert_eq!(f.app.view.snap_grid(), before.next());
    assert_eq!(
        f.app.ctx.snap_grid,
        before.next(),
        "the command's name follows"
    );
    let (name, _) = commands::display(commands::CYCLE_SNAP_RESOLUTION, &f.app.ctx).unwrap();
    assert!(name.ends_with(before.next().label()), "{name}");
    f.command(commands::SNAP_TARGET_PLAYHEAD);
    assert_eq!(
        f.app.view.snap_to_playhead(),
        !zonus_app_core::ui_settings::UiSettings::default().snap_to_playhead
    );
}
