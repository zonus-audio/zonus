//! What a gesture in the lanes snaps to, driven as the app is (C++ `snapSample`): a new clip's
//! anchor is where the mouse snapped, a take's trim and fade edits snap, and the outline of a file
//! about to be dropped is drawn where the drop would land -- each to the grid, and to the stopped
//! playhead when it is nearer, but never to a playhead that rolls. The expected sample is worked
//! out here from the tempo and the meter, not by asking the snap, and each case picks a pointer
//! whose raw position is far from it, so a gesture that did not snap would be seen.

use super::*;
use zonus_app_core::take_edit::TakeEditKind;

/// What the snap has to offer the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Offer {
    /// The grid, the playhead being at 0 or far away.
    Grid,
    /// A stopped playhead just beside the pointer's raw position, nearer than the grid.
    StoppedPlayhead,
    /// A rolling playhead just beside the pointer's raw position: not a target.
    RollingPlayhead,
}

const OFFERS: [Offer; 3] = [Offer::Grid, Offer::StoppedPlayhead, Offer::RollingPlayhead];

/// The grid sample the snap should land on for `raw`, from the tempo and the meter.
fn grid_of(f: &Fixture, raw: i64) -> i64 {
    let p = &f.app.session.project;
    let rate = p.time_conv().rate();
    let tempo = p.tempo_map();
    let beat = tempo.time_to_beat(raw as f64 / rate);
    let view = &f.app.view;
    let grid = view
        .meter_map()
        .nearest_grid_beat_step(beat, view.snap_step_at(beat));
    (tempo.beat_to_time(grid) * rate).round() as i64
}

/// The sample under viewport x of the lanes, unsnapped.
fn raw_at(f: &Fixture, x: f32) -> i64 {
    f.app.arrangement.sample_at_x(
        &f.app.session.project,
        &f.app.view,
        f64::from(x) + f.app.arrangement.scroll_x,
    )
}

/// A project opened with snapping on for the grid and the playhead only.
fn snapping_fixture(corpus: &str, tag: &str) -> Option<(Fixture, PathBuf)> {
    let (dir, copy) = corpus_copy(corpus, tag)?;
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.app.view.set_snap_enabled(true);
    f.app.view.set_magnetic_snap(false);
    f.app.view.set_snap_targets(true, false, false, true);
    f.app.audio.transport().set_position(0);
    Some((f, dir))
}

/// The first x from `xs` whose raw sample is at least `gap` samples from its grid sample.
fn far_from_the_grid(f: &Fixture, xs: impl Iterator<Item = f32>, gap: i64) -> f32 {
    xs.into_iter()
        .find(|x| {
            let raw = raw_at(f, *x);
            (raw - grid_of(f, raw)).abs() >= gap
        })
        .expect("a pixel far enough from the grid")
}

/// Puts the transport as `offer` says, next to `raw`, and returns the playhead's sample.
fn place_playhead(f: &Fixture, offer: Offer, raw: i64, near: i64) -> i64 {
    let t = f.app.audio.transport();
    let at = raw + near;
    match offer {
        Offer::Grid => {}
        Offer::StoppedPlayhead => t.set_position(at),
        Offer::RollingPlayhead => {
            t.set_position(at);
            t.play();
        }
    }
    at
}

/// The sample the snap is expected to give: the playhead when it counts, else the grid.
fn expected(f: &Fixture, offer: Offer, raw: i64, playhead: i64) -> i64 {
    if offer == Offer::StoppedPlayhead {
        playhead
    } else {
        grid_of(f, raw)
    }
}

#[test]
fn a_new_clip_is_made_where_the_mouse_snapped() {
    for offer in OFFERS {
        let Some((mut f, dir)) = snapping_fixture("audio-plain.zproj", "snapclip") else {
            return;
        };
        let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
        let o = f.h.ui.rect(lanes_id).unwrap();
        let lane = f.app.arrangement.lanes()[0];
        let track = f.app.arrangement.rows.tracks[lane.index].id;
        let y = lane.top as f32 + 20.0;
        let x = far_from_the_grid(&f, (0..40).map(|i| o.w - 40.0 - i as f32), 400);
        assert!(
            f.app
                .arrangement
                .clip_at(&f.app.session.project, &f.app.view, x, y)
                .is_none(),
            "an empty stretch at ({x}, {y})"
        );
        let raw = raw_at(&f, x);
        let playhead = place_playhead(&f, offer, raw, 40);
        f.h.right_click(zonus_ui::Point::new(o.x + x, o.y + y));
        f.deliver();
        // The menu's Add MIDI Clip Here, by the keys: past the header and Freeze.
        f.h.key(zonus_ui::NamedKey::ArrowDown);
        f.h.key(zonus_ui::NamedKey::ArrowDown);
        f.h.key(zonus_ui::NamedKey::Enter);
        f.deliver();
        let clips = f.app.session.project.midi_clip_ids(track);
        assert_eq!(clips.len(), 1, "{offer:?}: a MIDI clip on the track");
        let c = f.app.session.project.midi_clip(clips[0]).unwrap();
        let rate = f.app.session.project.time_conv().rate();
        let tempo = f.app.session.project.tempo_map();
        let at = zonus_model::timeline_mapping::sample_for_tick(c.timeline_start_tick, rate, |b| {
            tempo.beat_to_time(b)
        });
        // A clip starts on a tick: as near as one gets.
        let tick = (rate * 60.0 / (120.0 * 960.0)).ceil() as i64;
        let want = expected(&f, offer, raw, playhead);
        assert!(
            (at - want).abs() <= tick,
            "{offer:?}: the clip starts at {at}; the mouse was at {raw}, the playhead at {playhead}, \
             the grid at {}, so it should start at {want} (a tick is {tick})",
            grid_of(&f, raw)
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Where a press on a take's `kind` is, in the lanes' viewport, and what its drag moves.
struct TakeGrab {
    press: (f32, f32),
    /// The sign of the drag, in pixels along x.
    dir: f32,
}

#[test]
fn a_takes_trim_and_fade_edits_snap_to_the_grid_and_the_stopped_playhead() {
    for kind in [
        TakeEditKind::TrimLeft,
        TakeEditKind::TrimRight,
        TakeEditKind::FadeIn,
        TakeEditKind::FadeOut,
    ] {
        for offer in OFFERS {
            take_edit_snaps(kind, offer);
        }
    }
}

fn take_edit_snaps(kind: TakeEditKind, offer: Offer) {
    let Some((mut f, dir)) = snapping_fixture("comps.zproj", "snaptake") else {
        return;
    };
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
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let takes = f.app.session.project.take_ids(cg);
    let t = scene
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
    let re = rs + {
        let p = &f.app.session.project;
        zonus_model::boxtime::loop_length(p.graph().get_box(cg).unwrap(), &p.time_conv())
    };
    let window = |f: &Fixture| {
        zonus_app_core::arrangement_folds::take_window(&f.app.session.project, t.id, rs).unwrap()
    };
    let before = window(&f);
    // The grips: an edge in the row's lower half, a fade just inside the edge in its top.
    let (low, high) = (t.y + t.h - 6.0, t.y + 4.0);
    let grab = match kind {
        TakeEditKind::TrimLeft => TakeGrab {
            press: (t.x + 1.0, low),
            dir: 1.0,
        },
        TakeEditKind::TrimRight => TakeGrab {
            press: (t.x + t.w - 1.0, low),
            dir: -1.0,
        },
        TakeEditKind::FadeIn => TakeGrab {
            press: (t.x + 7.0, high),
            dir: 1.0,
        },
        _ => TakeGrab {
            press: (t.x + t.w - 7.0, high),
            dir: -1.0,
        },
    };
    let press = zonus_ui::Point::new(o.x + grab.press.0, o.y + grab.press.1);
    f.h.press(zonus_ui::PointerButton::Primary, press);
    f.deliver();
    let held = f.app.arrangement.take_edit.as_ref().map(|e| e.hit.kind);
    assert_eq!(held, Some(Some(kind)), "{kind:?}: the grip is grabbed");
    // A pointer 20 to 90 px along the drag whose raw sample is far from the grid.
    let x = far_from_the_grid(
        &f,
        (20..90).map(|d| grab.press.0 + grab.dir * d as f32),
        400,
    );
    let raw = raw_at(&f, x);
    let playhead = place_playhead(&f, offer, raw, 40);
    let to = zonus_ui::Point::new(o.x + x, press.y);
    f.h.move_to(to);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let after = window(&f);
    let want = expected(&f, offer, raw, playhead);
    // The sample each edit puts at the pointer: an edge, or where the fade ends.
    let (vs, ve) = (rs.max(before.start), re.min(before.start + before.length));
    let got = match kind {
        TakeEditKind::TrimLeft => after.start,
        TakeEditKind::TrimRight => after.start + after.length,
        TakeEditKind::FadeIn => vs + after.fade_in,
        _ => ve - after.fade_out,
    };
    assert!(
        (got - want).abs() <= 1,
        "{kind:?} with {offer:?}: the edit ended at {got}; the pointer was at {raw}, the playhead \
         at {playhead}, the grid at {}, so {want} was due ({before:?} -> {after:?})",
        grid_of(&f, raw)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_outline_of_a_file_being_dragged_is_drawn_where_the_drop_snapped() {
    for offer in OFFERS {
        let Some((mut f, dir)) = snapping_fixture("audio-plain.zproj", "snapdrop") else {
            return;
        };
        let rate = f.app.audio.rate() as u32;
        let wav = dir.join("kick.wav");
        super::import::tone(&wav, rate);
        let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
        let o = f.h.ui.rect(lanes_id).unwrap();
        let lane = f.app.arrangement.lanes()[0];
        let y = lane.top as f32 + 20.0;
        // Four pixels from the grid at least: the outline is drawn on whole pixels.
        let x = far_from_the_grid(&f, (0..60).map(|i| 200.0 + i as f32), 4 * 857);
        let raw = raw_at(&f, x);
        let playhead = place_playhead(&f, offer, raw, 1500);
        let at = zonus_ui::Point::new(o.x + x, o.y + y);
        let effect = f.h.drag_files_over(std::slice::from_ref(&wav), at);
        assert_eq!(effect, zonus_ui::DropEffect::Copy, "the lanes take it");
        f.deliver();
        // What the lanes strip painted: the one rounded rectangle with a 1.5 px border.
        let drawn: Vec<zonus_ui::Rect> =
            f.h.ui
                .display_list(lanes_id)
                .unwrap()
                .items()
                .iter()
                .filter_map(|p| match p {
                    zonus_ui::Primitive::Rect {
                        rect,
                        border: Some(b),
                        ..
                    } if (b.width - 1.5).abs() < 1e-3 => Some(*rect),
                    _ => None,
                })
                .collect();
        assert_eq!(drawn.len(), 1, "{offer:?}: one outline drawn: {drawn:?}");
        let want = expected(&f, offer, raw, playhead);
        let px = |s: i64| {
            (f64::from(
                f.app
                    .arrangement
                    .x_of_sample(&f.app.session.project, &f.app.view, s),
            ) - f.app.arrangement.scroll_x) as f32
        };
        let (r, want_x, raw_x, grid_x) = (drawn[0], px(want), px(raw), px(grid_of(&f, raw)));
        assert!(
            (r.x - want_x).abs() <= 1.0
                && (r.w - (px(want + i64::from(rate)) - want_x)).abs() <= 1.0,
            "{offer:?}: outline drawn at x {} w {}; the pointer was at x {raw_x}, the grid is at \
             x {grid_x}, the playhead at x {}, so it belongs at x {want_x}",
            r.x,
            r.w,
            px(playhead)
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
