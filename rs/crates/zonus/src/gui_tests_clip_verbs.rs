//! The clip verbs of the menu bar and the keys, driven as the app is: Reverse, Mute, Loop, Remove
//! Fades, Reset Gain and Rename on the one selected clip, and Cycle Ripple Mode.

use super::*;
use zonus_model::schema::key;

#[test]
fn the_clip_verbs_act_on_the_one_selected_clip_and_ripple_cycles_its_label() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "clipverbs") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let clips: Vec<_> = {
        let p = &f.app.session.project;
        p.tracks()
            .iter()
            .flat_map(|t| p.clip_ids(*t))
            .take(2)
            .collect()
    };
    assert_eq!(clips.len(), 2, "two clips in the corpus project");
    let flag = |f: &Fixture, k: &str| {
        f.app
            .session
            .project
            .graph()
            .get_box(clips[0])
            .unwrap()
            .get(k)
            .to_bool()
    };

    f.app.view.select_clip(clips[0]);
    for (command, k) in [
        (commands::REVERSE_CLIPS, key::REVERSED),
        (commands::MUTE_CLIPS, key::MUTED),
        (commands::LOOP_CLIPS, key::LOOP_ENABLED),
    ] {
        let before = flag(&f, k);
        let depth = f.app.session.project.graph().history_mark().depth;
        f.command(command);
        assert_eq!(flag(&f, k), !before, "{k} toggled");
        assert_eq!(
            f.app.session.project.graph().history_mark().depth,
            depth + 1,
            "{k}: one undo step"
        );
    }

    // Two selected: C++ greys the verbs, and nothing changes.
    f.app.view.select_clips(clips.clone());
    let reversed = flag(&f, key::REVERSED);
    f.command(commands::REVERSE_CLIPS);
    assert_eq!(flag(&f, key::REVERSED), reversed, "not on two clips");

    // Rename opens the name field over the one selected clip.
    f.app.view.select_clip(clips[0]);
    f.command(commands::RENAME_CLIP);
    assert!(f.app.naming.is_some(), "the name field is open");

    // Off -> per track -> all tracks -> off, and the menu says which.
    let name = |f: &Fixture| {
        f.app
            .model
            .command_name(commands::CYCLE_RIPPLE_MODE, &f.app.ctx)
            .unwrap()
            .0
    };
    f.app.model.settings.ripple_mode = 0;
    f.app.ctx.ripple_mode = 0;
    f.command(commands::CYCLE_RIPPLE_MODE);
    assert_eq!(f.app.model.settings.ripple_mode, 1);
    assert_eq!(name(&f), "Ripple Edit: Per-Track");
    f.command(commands::CYCLE_RIPPLE_MODE);
    f.command(commands::CYCLE_RIPPLE_MODE);
    assert_eq!(name(&f), "Ripple Edit: Off");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_on_a_clips_loop_switch_loops_it_without_selecting_it() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "loopbadge") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let p = &f.app.session.project;
    let scene = f.app.arrangement.lanes_scene(p, &f.app.view);
    let (c, (bx, by, bw, bh), on) = scene
        .clips
        .iter()
        .find_map(|c| c.loop_badge.map(|(r, on)| (c.clone(), r, on)))
        .expect("a clip wide and tall enough for its loop switch");
    let (cx, cy) = (bx + bw / 2.0, by + bh / 2.0);
    let zone = f
        .app
        .arrangement
        .clip_at(p, &f.app.view, cx, cy)
        .map(|h| h.zone);
    assert_eq!(
        zone,
        Some(zonus_app_core::clip_hit::ClipZone::LoopToggle),
        "the switch at ({cx}, {cy}) of clip at ({}, {}, {}, {})",
        c.x,
        c.y,
        c.w,
        c.h
    );
    let looped = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(c.id)
            .unwrap()
            .get(key::LOOP_ENABLED)
            .to_bool()
    };
    assert_eq!(looped(&f), on, "the switch shows the clip's state");
    f.app.view.select_clips(Vec::new());
    let depth = f.app.session.project.graph().history_mark().depth;
    f.h.click(zonus_ui::Point::new(o.x + cx, o.y + cy));
    f.deliver();
    assert_eq!(looped(&f), !on, "the click flips it");
    assert_eq!(
        f.app.session.project.graph().history_mark().depth,
        depth + 1,
        "one undo step"
    );
    assert!(
        !f.app.view.is_clip_selected(c.id),
        "a control's click selects nothing"
    );
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let shown = scene
        .clips
        .iter()
        .find(|x| x.id == c.id)
        .and_then(|x| x.loop_badge);
    assert_eq!(shown.map(|(_, on)| on), Some(!on), "and it is drawn so");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_empty_lanes_menu_adds_a_midi_clip_where_it_was_clicked_and_a_tracks_menu_at_the_playhead() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "addmidi") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.app.view.set_snap_enabled(false);
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    // The first lane, right of its clips.
    let lane = f.app.arrangement.lanes()[0];
    let track = f.app.arrangement.rows.tracks[lane.index].id;
    let (x, y) = (o.w - 40.0, lane.top as f32 + 20.0);
    assert!(
        f.app
            .arrangement
            .clip_at(&f.app.session.project, &f.app.view, x, y)
            .is_none(),
        "an empty stretch at ({x}, {y})"
    );
    let midi = |f: &Fixture| f.app.session.project.midi_clip_ids(track);
    assert!(midi(&f).is_empty());
    f.h.right_click(zonus_ui::Point::new(o.x + x, o.y + y));
    f.deliver();
    assert_eq!(
        f.app.lane_menu_track,
        Some(track),
        "the lane's menu is open"
    );
    // The menu's Add MIDI Clip Here, by the keys: past the header and Freeze.
    f.h.key(zonus_ui::NamedKey::ArrowDown);
    f.h.key(zonus_ui::NamedKey::ArrowDown);
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let clips = midi(&f);
    assert_eq!(clips.len(), 1, "a MIDI clip on the track");
    let c = f.app.session.project.midi_clip(clips[0]).unwrap();
    let want = f.app.arrangement.sample_at_x(
        &f.app.session.project,
        &f.app.view,
        f64::from(x) + f.app.arrangement.scroll_x,
    );
    let rate = f.app.session.project.time_conv().rate();
    let tempo = f.app.session.project.tempo_map();
    let at = zonus_model::timeline_mapping::sample_for_tick(c.timeline_start_tick, rate, |b| {
        tempo.beat_to_time(b)
    });
    // A clip starts on a tick: as near as one gets.
    let tick = (rate * 60.0 / (120.0 * 960.0)).ceil() as i64;
    assert!(
        (at - want).abs() <= tick,
        "where it was clicked: {at} vs {want}"
    );
    assert_eq!(c.window_length_ticks, 16 * 960, "four bars");
    assert_eq!(
        c.name,
        f.app.session.project.track_name(track),
        "named after its track"
    );
    assert!(f.app.view.is_clip_selected(clips[0]), "selected");
    assert!(
        f.app
            .model
            .layout
            .is_shown(zonus_app_core::dock_layout::PIANO_ROLL),
        "the MIDI editor shown"
    );

    // From the menu bar: on the selected track, at the playhead -- the pointer left the lanes on
    // its way to the bar, and with it the mouse line.
    f.app.audio.transport().set_position(rate as i64 * 3);
    f.h.move_to(zonus_ui::Point::new(o.x + x, o.y - 40.0));
    f.deliver();
    assert_eq!(f.app.mouse_x, None, "no mouse line off the lanes");
    f.command(commands::ADD_MIDI_CLIP);
    assert_eq!(midi(&f).len(), 2, "a second clip");
    let second = midi(&f)
        .into_iter()
        .find(|id| *id != clips[0])
        .and_then(|id| f.app.session.project.midi_clip(id))
        .unwrap();
    let at =
        zonus_model::timeline_mapping::sample_for_tick(second.timeline_start_tick, rate, |b| {
            tempo.beat_to_time(b)
        });
    assert!(
        (at - rate as i64 * 3).abs() <= tick,
        "at the playhead: {at}"
    );

    // ⌘ held: the playhead, though an empty lane's menu named a place (the next lane's: the
    // first now has a clip there).
    // The MIDI editor took room: the strip is laid out again.
    f.deliver();
    let o = f.h.ui.rect(lanes_id).unwrap();
    let x = o.w - 40.0;
    let lane2 = f.app.arrangement.lanes()[1];
    let y2 = lane2.top as f32 + 20.0;
    assert!(
        f.app
            .arrangement
            .clip_at(&f.app.session.project, &f.app.view, x, y2)
            .is_none(),
        "an empty stretch at ({x}, {y2})"
    );
    f.h.right_click(zonus_ui::Point::new(o.x + x, o.y + y2));
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    assert!(f.app.new_clip_anchor.is_some(), "the click's place is kept");
    let track2 = f.app.arrangement.rows.tracks[lane2.index].id;
    f.app.view.select_track(Some(track2));
    f.app.audio.transport().set_position(rate as i64 * 5);
    f.h.ui.set_modifiers(zonus_ui::Modifiers {
        meta: true,
        ctrl: true,
        ..Default::default()
    });
    f.command(commands::ADD_MIDI_CLIP);
    f.h.ui.set_modifiers(zonus_ui::Modifiers::default());
    let starts: Vec<i64> = f
        .app
        .session
        .project
        .midi_clip_ids(track2)
        .iter()
        .filter_map(|id| f.app.session.project.midi_clip(*id))
        .map(|c| {
            zonus_model::timeline_mapping::sample_for_tick(c.timeline_start_tick, rate, |b| {
                tempo.beat_to_time(b)
            })
        })
        .collect();
    assert!(
        starts.iter().any(|s| (s - rate as i64 * 5).abs() <= tick),
        "one at the playhead with the command key: {starts:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn custom_colour_opens_a_picker_that_colours_the_clip_live_and_keeps_one_undo_step() {
    use zonus_app_core::clip_menu;
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "custom") else {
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
    let c = scene
        .clips
        .iter()
        .find(|c| c.kind == zonus_app_core::arrangement::ClipKind::Audio && c.w > 60.0)
        .expect("an audio clip on screen")
        .clone();
    f.h.right_click(zonus_ui::Point::new(
        o.x + c.x + 20.0,
        o.y + c.y + c.h * 0.85,
    ));
    f.deliver();
    assert!(f.app.menu_anchor.is_some(), "the menu's place is kept");
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    let colour = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(c.id)
            .unwrap()
            .get(key::COLOUR)
            .to_int() as u32
    };
    let before = colour(&f);
    let depth = f.app.session.project.graph().history_mark().depth;
    f.app.menu_hit = Some(zonus_app_core::clip_hit::ClipHit {
        id: c.id,
        kind: c.kind,
        zone: zonus_app_core::clip_hit::ClipZone::Body,
        track: 0,
        neighbor: None,
    });
    f.with(|a, h| a.lane_menu(h.ui(), clip_menu::COLOUR_CUSTOM));
    assert!(f.app.colour_pick.is_some(), "the picker is open");
    // Dragged round: each colour lands at once, all of it one undo step.
    let pick = |f: &mut Fixture, argb: u32, done: bool| {
        let c = zonus_app_ui::colours::from_argb(argb);
        let a = if done {
            zonus_ui::ColourAction::Committed(c)
        } else {
            zonus_ui::ColourAction::Changed(c)
        };
        f.with(|app, h| app.colour_event(h.ui(), a));
    };
    pick(&mut f, 0xff11_2233, false);
    assert_eq!(colour(&f), 0xff11_2233, "live");
    pick(&mut f, 0xff44_5566, false);
    pick(&mut f, 0xff77_8899, true);
    assert_eq!(colour(&f), 0xff77_8899, "kept");
    assert_eq!(
        f.app.session.project.graph().history_mark().depth,
        depth + 1,
        "one undo step"
    );
    assert!(f.app.colour_pick.is_none(), "closed");

    // Escape: back to the colour it opened with, and no step at all.
    f.app.session.project.undo();
    assert_eq!(colour(&f), before);
    f.app.menu_hit = Some(zonus_app_core::clip_hit::ClipHit {
        id: c.id,
        kind: c.kind,
        zone: zonus_app_core::clip_hit::ClipZone::Body,
        track: 0,
        neighbor: None,
    });
    f.with(|a, h| a.lane_menu(h.ui(), clip_menu::COLOUR_CUSTOM));
    let shown = f.app.colour_pick.unwrap().shown;
    pick(&mut f, 0xff11_2233, false);
    pick(&mut f, shown, false); // what Escape sends
    assert_eq!(
        colour(&f),
        before,
        "reverted, a default colour still the default"
    );
    assert_eq!(
        f.app.session.project.graph().history_mark().depth,
        depth,
        "nothing left in the history"
    );
    let _ = std::fs::remove_dir_all(dir);
}
