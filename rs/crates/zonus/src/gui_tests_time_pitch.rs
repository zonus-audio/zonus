//! Time & Pitch driven as the app is: a command on the selected clip, its number typed in the field
//! over the clip's header, a refusal said.

use super::*;
use zonus_app_core::arrangement_naming::Kind;

/// The corpus project open, its first audio clip selected and on screen.
fn with_a_clip(f: &mut Fixture, copy: &std::path::Path) -> zonus_box::Uuid {
    f.with(|a, _| a.open_path(copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let p = &f.app.session.project;
    let clip = (p.tracks().into_iter())
        .find_map(|t| p.clip_ids(t).first().copied())
        .expect("an audio clip");
    f.app.view.select_clip(clip);
    f.with(|a, h| a.show_arrangement(h.ui()));
    f.deliver();
    clip
}

#[test]
fn transpose_opens_a_field_over_the_clip_and_the_typed_number_is_applied() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "transpose") else {
        return;
    };
    let mut f = Fixture::new();
    let clip = with_a_clip(&mut f, &copy);
    f.command(commands::TRANSPOSE_CLIP);
    assert!(
        matches!(f.app.naming, Some(crate::gui::clips::NameTarget::Lanes(t)) if t.kind == Kind::ClipTranspose && t.id == clip),
        "{:?}",
        f.app.naming
    );
    f.h.type_text("3");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    assert_eq!(f.app.session.project.clip_transpose(clip), 3.0, "applied");
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.clip_transpose(clip),
        0.0,
        "one undo step"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_warp_marker_at_the_playhead_and_its_verbs_greyed_away_from_one() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "warp-cmd") else {
        return;
    };
    let mut f = Fixture::new();
    let clip = with_a_clip(&mut f, &copy);
    let p = &f.app.session.project;
    let b = p.graph().get_box(clip).unwrap();
    let tc = p.time_conv();
    let mid = zonus_model::boxtime::start(b, &tc) + zonus_model::boxtime::length(b, &tc) / 2;
    let past = zonus_model::boxtime::start(b, &tc) + zonus_model::boxtime::length(b, &tc);
    // Add needs the playhead over the clip (C++ `playheadOverSelectedClip`).
    f.app.audio.transport().set_position(past);
    assert!(
        !f.app.command_enabled(commands::ADD_WARP_MARKER),
        "past its end"
    );
    f.app.audio.transport().set_position(mid);
    assert!(f.app.command_enabled(commands::ADD_WARP_MARKER));
    f.command(commands::ADD_WARP_MARKER);
    assert_eq!(f.app.session.project.hand_placed_warp_marker_count(clip), 1);
    // Drawn in the clip's band, under the playhead (C++ `drawWarpMarkers`).
    let scene = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    let a = &f.app.arrangement;
    let band = (scene.clips.iter())
        .find(|c| c.id == clip)
        .and_then(|c| c.warp.clone())
        .expect("a warp band on the clip");
    let rate = f.app.session.project.time_conv().rate();
    let at = (a.x_of_seconds(&f.app.view, mid as f64 / rate) - a.scroll_x).round() as f32;
    assert_eq!(band.marks.len(), 1);
    assert!(
        (band.marks[0].x - at).abs() <= 1.0,
        "under the playhead: {} against {at}",
        band.marks[0].x
    );
    assert!(!band.marks[0].generated, "a handle");
    // Delete is live over the marker, and greyed with none under the playhead (C++
    // `warpMarkerAtPlayhead`): a key does nothing there.
    assert!(f.app.command_enabled(commands::DELETE_WARP_MARKER));
    f.app.audio.transport().set_position(0);
    assert!(!f.app.command_enabled(commands::DELETE_WARP_MARKER));
    f.command(commands::DELETE_WARP_MARKER);
    assert_eq!(
        f.app.session.project.hand_placed_warp_marker_count(clip),
        1,
        "none at 0: kept"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_slowed_clip_draws_its_waveform_to_its_end_through_its_map() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "slowed") else {
        return;
    };
    let mut f = Fixture::new();
    let clip = with_a_clip(&mut f, &copy);
    let p = &f.app.session.project;
    let tc = p.time_conv();
    let len = zonus_model::boxtime::length(p.graph().get_box(clip).unwrap(), &tc);
    f.app.session.project.stretch_clip_to_length(clip, 2 * len);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let p = &f.app.session.project;
    let after = zonus_model::boxtime::length(p.graph().get_box(clip).unwrap(), &tc);
    assert!(
        (after - 2 * len).abs() <= 2,
        "twice as long: {len} -> {after}"
    );
    let scene = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    let c = (scene.clips.iter()).find(|c| c.id == clip).unwrap();
    let wave = &c.wave.as_ref().expect("a waveform").wave;
    let per = wave.lanes.max(1);
    let cols = wave.cols.len() / per;
    assert!(cols > 20, "room to measure: {cols} columns");
    // The tone is steady: the last tenth is as loud as the first. Read 1:1 the window would run
    // past the source halfway and the second half would be flat.
    let level = |range: std::ops::Range<usize>| {
        let n = range.len() as f32;
        range
            .map(|i| wave.cols[i * per].1 - wave.cols[i * per].0)
            .sum::<f32>()
            / n
    };
    let (head, tail) = (
        level(cols / 20..cols / 10),
        level(cols - cols / 10..cols - cols / 20),
    );
    assert!(
        tail > head * 0.5 && head > 0.0,
        "drawn to its end: head {head}, tail {tail} over {cols} columns"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Three audio clips on a track of the open (empty) project, all selected.
fn three_clips(f: &mut Fixture) -> [zonus_box::Uuid; 3] {
    use zonus_model::project::ClipInput;
    let sr = 48000i64;
    let p = &mut f.app.session.project;
    p.set_sample_rate(sr as f64);
    let track = p.add_track("One", zonus_box::Uuid::nil());
    let mut ids = Vec::new();
    for i in 0..3i64 {
        let file = format!("take{i}.wav");
        let input = ClipInput {
            name: format!("take{i}"),
            start: i * 3 * sr,
            length: 2 * sr,
            media: file.clone(),
            ..Default::default()
        };
        ids.push(p.add_clip(track, &input, &file));
        p.note_media_length(&file, Some(10 * sr));
    }
    f.app.view.select_clip(ids[0]);
    f.app.view.add_clip_to_selection(ids[1]);
    f.app.view.add_clip_to_selection(ids[2]);
    [ids[0], ids[1], ids[2]]
}

/// The clip menu opened over `clicked`, the way a right-click leaves it.
fn menu_over(f: &mut Fixture, clicked: zonus_box::Uuid) {
    f.app.menu_hit = Some(zonus_app_core::clip_hit::ClipHit {
        id: clicked,
        kind: zonus_app_core::arrangement::ClipKind::Audio,
        zone: zonus_app_core::clip_hit::ClipZone::Body,
        track: 0,
        neighbor: None,
    });
}

#[test]
fn time_and_pitch_menu_items_reach_every_selected_clip_and_one_undo_takes_them_back() {
    let mut f = Fixture::new();
    let c = three_clips(&mut f);
    // The keys and the menu bar stay on one clip: a group does nothing from them.
    f.command(commands::TOGGLE_CLIP_FORMANTS);
    assert!(
        c.iter()
            .all(|x| !f.app.session.project.is_clip_preserving_formants(*x))
    );
    f.app.session.project.graph_mut().clear_history();
    let on = |f: &Fixture, id: commands::CommandId| -> Vec<bool> {
        let p = &f.app.session.project;
        c.iter()
            .map(|x| match id {
                commands::TOGGLE_FOLLOW_TEMPO => p.is_clip_following_tempo(*x),
                _ => p.is_clip_preserving_formants(*x),
            })
            .collect()
    };
    for id in [
        commands::TOGGLE_FOLLOW_TEMPO,
        commands::TOGGLE_CLIP_FORMANTS,
    ] {
        menu_over(&mut f, c[1]);
        f.with(|a, h| a.lane_menu_command(h, id));
        assert_eq!(on(&f, id), [true, true, true], "{id:?} on all three");
        f.command(commands::UNDO);
        assert_eq!(on(&f, id), [false, false, false], "{id:?}: one undo step");
    }
    let depth = f.app.session.project.graph().history_mark().depth;
    // Reset and Clear Warp Markers likewise: nothing to change here, so no step.
    for id in [
        commands::RESET_CLIP_TIME_AND_PITCH,
        commands::CLEAR_WARP_MARKERS,
    ] {
        menu_over(&mut f, c[2]);
        f.with(|a, h| a.lane_menu_command(h, id));
    }
    assert!(f.app.menu_hit.is_none(), "the menu is closed");
    assert_eq!(
        f.app.session.project.graph().history_mark().depth,
        depth + 1,
        "Reset is one step for all three; Clear had no markers to clear"
    );
}
