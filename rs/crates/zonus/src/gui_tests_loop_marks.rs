//! A looped clip as the app shows and plays it. Its seams (`paint_loop_seams`): each seam's notch
//! under the top edge is seen, on a selected clip as on one that is not (the person's report,
//! 2026-10-26: a selected clip's 2-point ring hid it), drawn at 2x, the person's screen. And what
//! it repeats: the window it was switched on over (the person's loop, 2026-10-27).

use super::*;

/// A looped clip, twice its source long, selected or not; the window drawn, and the lanes' origin
/// and the clip as the scene places it.
fn looped(
    selected: bool,
) -> Option<(
    Fixture,
    zonus_ui_wgpu::Snapshot,
    zonus_ui::Rect,
    zonus_app_core::arrangement::ClipBox,
)> {
    let (dir, copy) = corpus_copy(
        "audio-plain.zproj",
        if selected { "seam-sel" } else { "seam" },
    )?;
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let p = &mut f.app.session.project;
    let t = (p.tracks().into_iter())
        .find(|t| !p.clip_ids(*t).is_empty())
        .unwrap();
    let clip = p.clip_ids(t)[0];
    let tc = p.time_conv();
    let b = p.graph().get_box(clip).unwrap();
    let (start, offset, len) = (
        zonus_model::boxtime::start(b, &tc),
        zonus_model::boxtime::offset(b, &tc),
        zonus_model::boxtime::length(b, &tc),
    );
    assert!(zonus_app_core::clip_commands::toggle_clip_loop(p, clip));
    p.trim_clip(clip, start, offset, len * 3);
    if selected {
        f.app.view.select_clips(vec![clip]);
    } else {
        f.app.view.select_clips(Vec::new());
    }
    let win = f.app.main_window().unwrap();
    f.h.ui
        .resize_window(win, zonus_ui::Size::new(1280.0, 800.0), 2.0);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let c = scene.clips.iter().find(|c| c.id == clip).unwrap().clone();
    let gpu = zonus_ui_wgpu::Gpu::headless().expect("a GPU");
    let now = f.h.now();
    let bg = f.h.ui.theme().window_background();
    let shot = zonus_ui_wgpu::Snapshot::take(&gpu, &mut f.h.ui, win, now, bg);
    snapshot_window_into(
        &mut f,
        win,
        "ZONUS_SEAM_SNAPSHOT",
        if selected { "-selected" } else { "" },
    );
    let _ = std::fs::remove_dir_all(dir);
    Some((f, shot, o, c))
}

fn luma(c: u32) -> i32 {
    ((c >> 16) & 0xff) as i32 + ((c >> 8) & 0xff) as i32 + (c & 0xff) as i32
}

#[test]
fn a_loop_seams_notch_is_seen_on_a_selected_clip_and_on_one_that_is_not() {
    for selected in [false, true] {
        let Some((f, shot, o, c)) = looped(selected) else {
            return;
        };
        let scale = f.h.ui.scale(f.app.main_window().unwrap()).unwrap_or(1.0);
        // Under the clip's edge: 1 point, a selected clip's ring 2.
        let edge = if selected { 2.0 } else { 1.0 };
        let px = |x: f32, y: f32| shot.pixel((x * scale) as u32, (y * scale) as u32);
        let seam = c.loop_edges[0].round() + 0.25;
        let y = o.y + c.y + edge + 0.25;
        let (notch, ground) = (px(o.x + seam + 1.5, y), px(o.x + seam + 6.0, y));
        println!(
            "selected {selected} at {scale}x: seam {seam}, notch row {notch:06x}, ground {ground:06x}"
        );
        assert!(
            luma(notch) > luma(ground) + 30,
            "the notch shows on the {} clip: {notch:06x} over {ground:06x}",
            if selected { "selected" } else { "unselected" }
        );
    }
}

/// The person's report (2026-10-27): a clip showing a part of its file, looped, first played the
/// file on to its end and only then repeated. Switched on through Loop Clips, it repeats the part
/// shown then -- heard while the transport plays, and drawn so.
#[test]
fn a_loop_repeats_the_part_shown_when_it_was_switched_on() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "loop-part") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let p = &mut f.app.session.project;
    let t = (p.tracks().into_iter())
        .find(|t| !p.clip_ids(*t).is_empty())
        .unwrap();
    // Only this track heard (the master is not one to mute).
    let master = |o: zonus_box::Uuid| p.caps(o).is_some_and(|c| c.is_master());
    let others: Vec<_> = (p.tracks().into_iter())
        .filter(|o| *o != t && !master(*o))
        .collect();
    for other in others {
        p.set_track_muted(other, true);
    }
    let clip = p.clip_ids(t)[0];
    let tc = p.time_conv();
    let b = p.graph().get_box(clip).unwrap();
    let (start, offset) = (
        zonus_model::boxtime::start(b, &tc),
        zonus_model::boxtime::offset(b, &tc),
    );
    // A part of the file, an odd length so no tone period fits it a whole number of times.
    let part = 4801;
    let head = offset + 3001;
    assert!(
        p.played_media_length_of(clip) > head + 2 * part,
        "the file goes on past the part"
    );
    p.trim_clip(clip, start, head, part);
    f.with(|a, _| a.adopt_engine()).unwrap();
    f.app.view.select_clips(vec![clip]);
    f.command(commands::LOOP_CLIPS);
    // Pulled out to twelve repeats: playback starts after a short silence, so the later ones are
    // compared.
    f.app
        .session
        .project
        .trim_clip(clip, start, head, 12 * part);
    f.with(|a, _| a.adopt_engine()).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();

    let speakers = zonus_io_api::DeviceId("speakers".into());
    let block = f.app.audio.config.as_ref().unwrap().max_frames as usize;
    f.app.audio.transport().set_position(start);
    f.app.audio.transport().play();
    f.backend.pump(&speakers, (12 * part as usize) / block);
    let out = f.backend.take_output(&speakers, 0);
    // The ninth and tenth repeats against each other, clear of the seams.
    let n = part as usize;
    let diff = (100..n - 100)
        .map(|k| (out[8 * n + k] - out[9 * n + k]).abs())
        .fold(0.0f32, f32::max);
    let level = (8 * n..9 * n).map(|k| out[k].abs()).fold(0.0f32, f32::max);
    println!("repeats differ by at most {diff}, the level {level}");
    assert!(level > 0.01, "it plays: {level}");
    assert!(
        diff < 1e-4,
        "each repeat is the part shown: they differ by {diff}"
    );

    let scene = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    let edges = (scene.clips.iter().find(|c| c.id == clip)).map(|c| c.loop_edges.len());
    assert_eq!(edges, Some(11), "a seam drawn at each repeat");
    let _ = std::fs::remove_dir_all(dir);
}
