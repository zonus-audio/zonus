//! The mouse line and the cursor commands driven as the app is: the pointer over the lanes is the
//! second cursor; Add Marker at Mouse Cursor puts a marker under it, Add Region from Mouse to
//! Playhead spans the two, Add Tempo Point / Time Signature at Mouse Cursor change nothing that
//! plays until edited; leaving the lanes takes the line, and the commands then do nothing.

use super::*;

#[test]
fn the_cursor_commands_act_where_the_mouse_and_the_playhead_are() {
    let mut f = Fixture::new();
    f.app.session.project.add_track("A", zonus_box::Uuid::nil());
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let panel = f.app.views[0].1.arrangement.as_ref().unwrap();
    let (lanes, headers) = (panel.lanes, panel.headers);
    let o = f.h.ui.rect(lanes).unwrap();
    let ppb = f.app.view.pixels_per_beat() as f32;
    // Beat 8 (bar 3), 4 s at 120 BPM.
    f.h.move_to(zonus_ui::Point::new(o.x + 8.0 * ppb, o.y + 10.0));
    f.deliver();
    assert_eq!(
        f.app.mouse_x,
        Some(8.0 * ppb),
        "the mouse line under the pointer"
    );
    // From the top: on the ruler's layer as on the lanes', as the playhead is.
    let layers = f.app.views[0]
        .1
        .arrangement
        .as_ref()
        .unwrap()
        .playhead_layers();
    let dashed = |f: &Fixture, id| {
        f.h.ui.display_list(id).is_some_and(|l| {
            l.items().iter().any(|p| {
                matches!(p, zonus_ui::Primitive::Rect { rect, .. }
                    if rect.x == (8.0 * ppb).round() && rect.y == 0.0 && rect.h == 3.0)
            })
        })
    };
    assert!(layers.len() >= 2);
    for id in &layers {
        assert!(dashed(&f, *id), "a dash at the top of every layer");
    }
    let rate = f.app.session.project.time_conv().rate();
    let at = (4.0 * rate) as i64;

    f.command(commands::ADD_MARKER_AT_MOUSE);
    let markers = f.app.session.project.markers().markers().to_vec();
    assert_eq!(markers.len(), 1);
    assert!(
        (markers[0].start - at).abs() <= 1,
        "{} vs {at}",
        markers[0].start
    );
    assert_eq!(markers[0].length, 0);

    // The playhead at 1 s: a region from it to the mouse.
    f.app.audio.transport().set_position(rate as i64);
    f.command(commands::ADD_REGION_MOUSE_TO_PLAYHEAD);
    let markers = f.app.session.project.markers().markers().to_vec();
    let region = markers.iter().find(|m| m.length > 0).expect("a region");
    assert_eq!(region.start, rate as i64);
    assert!((region.start + region.length - at).abs() <= 1);
    f.command(commands::ADD_MARKER_AT_PLAYHEAD);
    assert!(
        f.app
            .session
            .project
            .markers()
            .markers()
            .iter()
            .any(|m| m.start == rate as i64 && m.length == 0)
    );

    let tempo_before = f.app.session.project.tempo_map();
    f.command(commands::ADD_TEMPO_POINT_AT_MOUSE);
    let tempo = f.app.session.project.tempo_map();
    assert_eq!(tempo.points().len(), tempo_before.points().len() + 1);
    assert!(
        (tempo.beat_to_time(16.0) - tempo_before.beat_to_time(16.0)).abs() < 1e-9,
        "the tempo in force there: nothing moves"
    );
    f.command(commands::ADD_METER_POINT_AT_MOUSE);
    let bars: Vec<i32> = f
        .app
        .session
        .project
        .meter_map()
        .points()
        .iter()
        .map(|p| p.bar)
        .collect();
    assert_eq!(bars, [0, 2], "a change on the bar under the mouse");

    // Off the lanes: no line, and the mouse commands do nothing.
    let h = f.h.ui.rect(headers).unwrap();
    f.h.move_to(zonus_ui::Point::new(h.x + 10.0, h.y + 10.0));
    f.deliver();
    assert_eq!(f.app.mouse_x, None, "the line left with the pointer");
    let n = f.app.session.project.markers().markers().len();
    f.command(commands::ADD_MARKER_AT_MOUSE);
    assert_eq!(f.app.session.project.markers().markers().len(), n);
}

#[test]
fn add_midi_clip_from_a_key_goes_under_the_mouse_line_snapped_else_to_the_playhead() {
    let mut f = Fixture::new();
    let t = f.app.session.project.add_track("A", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let ppb = f.app.view.pixels_per_beat() as f32;
    let rate = f.app.session.project.time_conv().rate();
    let start_of = |f: &Fixture| {
        let p = &f.app.session.project;
        let mut starts: Vec<i64> = p
            .midi_clip_ids(t)
            .iter()
            .filter_map(|id| p.midi_clip(*id))
            .map(|c| {
                zonus_model::timeline_mapping::sample_for_tick(c.timeline_start_tick, rate, |b| {
                    p.tempo_map().beat_to_time(b)
                })
            })
            .collect();
        starts.sort();
        starts
    };
    f.app.audio.transport().set_position(rate as i64);
    // A little past beat 8 (4 s at 120 BPM), with the snap on: the clip starts on the beat.
    f.app.view.set_snap_enabled(true);
    f.h.move_to(zonus_ui::Point::new(o.x + 8.1 * ppb, o.y + 10.0));
    f.deliver();
    f.command(commands::ADD_MIDI_CLIP);
    let at = (4.0 * rate) as i64;
    let starts = start_of(&f);
    assert!(
        starts.len() == 1 && (starts[0] - at).abs() <= 1,
        "under the mouse line, snapped: {starts:?} vs {at}"
    );
    // Off the lanes there is no mouse line: the playhead.
    f.h.move_to(zonus_ui::Point::new(o.x + 8.1 * ppb, o.y - 40.0));
    f.deliver();
    assert_eq!(f.app.mouse_x, None, "the line gone with the pointer");
    f.command(commands::ADD_MIDI_CLIP);
    let starts = start_of(&f);
    assert!(
        starts.len() == 2 && (starts[0] - rate as i64).abs() <= 1,
        "the second at the playhead (1 s): {starts:?}"
    );
}
