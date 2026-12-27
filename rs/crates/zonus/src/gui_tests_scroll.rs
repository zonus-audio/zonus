//! A drag held at the lanes' edge scrolls the arrangement, and the gesture follows the content.

use super::*;

#[test]
fn clicks_locate_while_playback_scrolls_the_lanes() {
    use zonus_model::midi_clip::MidiClip;
    use zonus_model::tempo_map::PPQN;
    use zonus_ui::{Point, PointerButton};

    for on_clip in [false, true] {
        let mut f = Fixture::new();
        let p = &mut f.app.session.project;
        let track = p.add_track("Track", zonus_box::Uuid::nil());
        let mut midi = MidiClip::default();
        midi.window_length_ticks = 64 * i64::from(PPQN);
        if !on_clip {
            midi.timeline_start_tick = 64 * i64::from(PPQN);
        }
        p.add_midi_clip_box(track, &midi);
        f.app.view.set_zoom_x(8.0);
        f.app.view.set_snap_enabled(false);
        f.app.model.settings.autoscroll = true;
        f.with(|a, h| a.refresh_arrangement(h.ui()));
        f.deliver();

        let t = f.app.audio.transport().clone();
        let width = f.app.arrangement.width;
        let position_at = |f: &Fixture, x| {
            f.app
                .arrangement
                .sample_at_x(&f.app.session.project, &f.app.view, x)
        };
        t.set_position(position_at(&f, width));
        t.play();
        f.with(|a, h| a.follow_playhead(h.ui(), Instant::now()));
        f.deliver();

        let lanes = f.app.main_arrangement().unwrap().lanes;
        let rect = f.h.ui.rect(lanes).unwrap();
        let x = (rect.w * 0.6).floor();
        let y = f.app.arrangement.lanes()[0].base as f32 * 0.65;
        let hit = f
            .app
            .arrangement
            .clip_at(&f.app.session.project, &f.app.view, x, y);
        assert_eq!(hit.is_some(), on_clip);
        let at = Point::new(rect.x + x, rect.y + y);
        let scroll = f.app.arrangement.scroll_x;
        let expected = position_at(&f, scroll + f64::from(x));
        let history = f.app.session.project.graph().history_mark().depth;
        f.h.press(PointerButton::Primary, at);
        f.deliver();

        t.set_position(position_at(&f, width + 20.0));
        f.with(|a, h| a.follow_playhead(h.ui(), Instant::now()));
        assert!(f.app.arrangement.scroll_x > scroll + 3.0);
        let release = Point::new(at.x, at.y + 1.0);
        f.h.move_to(release);
        f.deliver();
        f.h.release(PointerButton::Primary, release);
        f.deliver();

        assert_eq!(t.position(), expected, "on clip: {on_clip}");
        assert!(t.is_playing());
        assert_eq!(f.app.session.project.graph().history_mark().depth, history);
    }
}

#[test]
fn a_clip_held_at_the_right_edge_scrolls_the_view_and_moves_with_it() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "edgescroll") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    // Zoomed in, so the timeline is wider than the view and there is somewhere to scroll to.
    f.app.view.set_zoom_x(f.app.view.zoom_x() * 8.0);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.app.view.set_snap_enabled(false);
    assert!(
        f.app.arrangement.content_width(&f.app.view) > f.app.arrangement.width + 200.0,
        "room to scroll"
    );
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let p = &f.app.session.project;
    let c = f
        .app
        .arrangement
        .lanes_scene(p, &f.app.view)
        .clips
        .into_iter()
        .find(|c| c.w > 60.0 && c.x >= 0.0)
        .expect("a clip on screen");
    let tc = p.time_conv();
    let start = |p: &zonus_model::project::Project| {
        zonus_model::boxtime::start(p.graph().get_box(c.id).unwrap(), &tc)
    };
    let before = start(p);
    let at = zonus_ui::Point::new(o.x + c.x + c.w / 2.0, o.y + c.y + c.h * 0.85);
    f.h.press(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    // 5 px from the right edge: 19 px into the 24 px border, a 19 px step every 40 ms.
    let edge = zonus_ui::Point::new(o.x + o.w - 5.0, at.y);
    f.h.move_to(edge);
    f.deliver();
    let scroll0 = f.app.arrangement.scroll_x;
    for _ in 0..5 {
        f.h.advance(std::time::Duration::from_millis(40));
        f.deliver();
    }
    let scrolled = f.app.arrangement.scroll_x - scroll0;
    assert_eq!(scrolled, 5.0 * 19.0, "five steps of 19 px");
    f.h.release(zonus_ui::PointerButton::Primary, edge);
    f.deliver();
    f.h.advance(std::time::Duration::from_millis(200));
    f.deliver();
    assert_eq!(
        f.app.arrangement.scroll_x - scroll0,
        scrolled,
        "the release stops it"
    );
    let ppb = f.app.view.pixels_per_beat();
    let bpm = f.app.session.project.tempo_map().points()[0].bpm;
    let px = f64::from(edge.x - at.x) + scrolled;
    let expected = (px / ppb * 60.0 / bpm * tc.rate()) as i64;
    let after = start(&f.app.session.project);
    assert!(
        (after - before - expected).abs() <= 1,
        "the pointer's {} px and the {scrolled} px scrolled: {before} -> {after}, +{expected}",
        edge.x - at.x
    );
    let _ = std::fs::remove_dir_all(dir);
}
