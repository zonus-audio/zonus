//! Warp markers on a looped clip (the person's decision of 2026-10-27, Rust only; C++ refused
//! them as a stretch): added and moved as on any clip, while a stretch of the whole clip is still
//! refused; and the waveform drawn through the warp, as the engine plays it.

use super::*;

fn wave_of(f: &mut Fixture, clip: zonus_box::Uuid) -> zonus_app_core::waveform::Wave {
    let scene = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    (scene.clips.iter().find(|c| c.id == clip))
        .and_then(|c| c.wave.as_ref())
        .map(|w| w.wave.clone())
        .expect("its waveform")
}

#[test]
fn a_looped_clip_takes_warp_markers_and_draws_through_them() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "loop-warp") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let p = &f.app.session.project;
    let clip = (p.tracks().into_iter())
        .find_map(|t| p.clip_ids(t).first().copied())
        .expect("an audio clip");
    let tc = p.time_conv();
    let b = p.graph().get_box(clip).unwrap();
    let (start, len) = (
        zonus_model::boxtime::start(b, &tc),
        zonus_model::boxtime::length(b, &tc),
    );
    f.app.view.select_clip(clip);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.command(commands::LOOP_CLIPS);
    assert!(
        f.app.session.project.clip_loop_cycle(clip).is_some(),
        "looped"
    );

    // Add Warp Marker at the playhead, as on any clip.
    f.app.audio.transport().set_position(start + len / 2);
    let enabled = f.app.command_enabled(commands::ADD_WARP_MARKER);
    f.command(commands::ADD_WARP_MARKER);
    let p = &f.app.session.project;
    let count = p.hand_placed_warp_marker_count(clip);
    println!("looped: Add enabled {enabled}, markers {count}");
    assert!(enabled, "offered on a looped clip");
    assert_eq!(count, 1, "and added");
    // Moved a quarter of the clip later: the first half plays slower.
    let markers = p.warp_markers(clip);
    let i = markers.iter().position(|m| !m.automatic).unwrap();
    let dst = markers[i].dst + len / 4;
    let landed = f.app.session.project.move_warp_marker(clip, i as i32, dst);
    println!("moved to {landed} (asked {dst})");
    assert!(landed >= 0, "moved");
    let refused = f.app.session.project.can_stretch_clip(clip).err();
    println!("a stretch: {refused:?}");
    assert!(
        refused.is_some(),
        "a stretch of the whole clip is still refused"
    );

    // The window is one cycle, so the looped picture is the unlooped one: both through the warp.
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let looped = wave_of(&mut f, clip);
    f.app.session.project.set_clip_looped(clip, false);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let plain = wave_of(&mut f, clip);
    println!(
        "columns: looped {} plain {}",
        looped.cols.len(),
        plain.cols.len()
    );
    assert_eq!(looped, plain, "the looped clip drawn through its warp");
    let _ = std::fs::remove_dir_all(dir);
}
