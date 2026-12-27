//! The clip verbs that read the audio, driven as the app is: Normalize, Glue Clips and Explode to
//! Tracks on corpus projects, through the commands, each one undo step.

use super::*;

fn open(name: &str, tag: &str) -> Option<(PathBuf, Fixture)> {
    let (dir, copy) = corpus_copy(name, tag)?;
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    Some((dir, f))
}

fn depth(f: &Fixture) -> usize {
    f.app.session.project.graph().history_mark().depth
}

#[test]
fn normalize_sets_a_clips_gain_to_its_peak_and_glue_makes_one_clip_of_two() {
    let Some((dir, mut f)) = open("audio-plain.zproj", "normglue") else {
        return;
    };
    let p = &f.app.session.project;
    let track = *p
        .tracks()
        .iter()
        .find(|t| p.clip_ids(**t).len() >= 2)
        .expect("a track with two clips");
    let clips = p.clip_ids(track);
    let gain = |f: &Fixture, c| {
        zonus_app_core::clip_hit::gain_of(f.app.session.project.graph().get_box(c).unwrap())
    };
    let peak = {
        let p = &mut f.app.session.project;
        f.app
            .audio
            .handle
            .clip_window_peak(p, clips[0])
            .expect("a peak")
    };
    assert!(
        peak > 0.0 && peak < 1.0,
        "the tone peaks below full scale: {peak}"
    );
    f.app.view.select_clip(clips[0]);
    let d = depth(&f);
    f.command(commands::NORMALIZE_CLIPS);
    assert!(
        (gain(&f, clips[0]) - 1.0 / peak).abs() < 1e-3,
        "gain {} for peak {peak}",
        gain(&f, clips[0])
    );
    assert_eq!(depth(&f), d + 1, "one undo step");

    // Both clips of the track glued: one clip, its audio a new file in the project's media.
    f.app.view.select_clips(clips.clone());
    let d = depth(&f);
    f.command(commands::GLUE_CLIPS);
    let after = f.app.session.project.clip_ids(track);
    assert_eq!(after.len(), clips.len() - 1, "two became one: {after:?}");
    assert_eq!(depth(&f), d + 1, "one undo step");
    let glued = f.app.view.selected_clips().to_vec();
    assert_eq!(glued.len(), 1, "the glued clip selected");
    let media = f
        .app
        .session
        .project
        .graph()
        .get_box(glued[0])
        .unwrap()
        .get(zonus_model::schema::key::MEDIA)
        .to_text();
    let dir_media = f.app.session.project.media_dir().unwrap().to_path_buf();
    assert!(
        dir_media.join(&media).is_file(),
        "{media} written into {}",
        dir_media.display()
    );
    // And drawn: its peak summary was written beside it (C++ `writeWfcSidecar`), which the
    // arrangement draws a waveform from.
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let drawn = (scene.clips.iter())
        .find(|c| c.id == glued[0])
        .and_then(|c| c.wave.as_ref())
        .map_or(0, |w| w.wave.cols.len());
    assert!(drawn > 0, "the glued clip's waveform: {drawn} columns");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn explode_makes_a_track_per_channel_and_mutes_the_original() {
    let Some((dir, mut f)) = open("multichannel.zproj", "explode") else {
        return;
    };
    let p = &f.app.session.project;
    let before = p.tracks().len();
    let all: Vec<_> = p.tracks().iter().flat_map(|t| p.clip_ids(*t)).collect();
    let clip = all
        .into_iter()
        .find(|c| {
            let p = &mut f.app.session.project;
            f.app
                .audio
                .handle
                .clip_source_channels(p, *c)
                .is_some_and(|n| n >= 2)
        })
        .expect("a multichannel clip");
    let channels = {
        let p = &mut f.app.session.project;
        f.app.audio.handle.clip_source_channels(p, clip).unwrap()
    };
    let enabled = |f: &Fixture| f.app.command_enabled(commands::EXPLODE_CLIP_TO_TRACKS);
    assert!(!enabled(&f), "nothing selected");
    f.app.view.select_clip(clip);
    assert!(f.app.can_explode_selection());
    assert!(enabled(&f), "a multichannel clip selected");
    let d = depth(&f);
    f.command(commands::EXPLODE_CLIP_TO_TRACKS);
    let p = &f.app.session.project;
    assert_eq!(p.tracks().len(), before + channels, "a track per channel");
    assert_eq!(depth(&f), d + 1, "one undo step");
    let muted = p
        .graph()
        .get_box(clip)
        .unwrap()
        .get(zonus_model::schema::key::MUTED)
        .to_bool();
    assert!(muted, "the original muted");
    assert_eq!(
        f.app.view.selected_clips().len(),
        channels,
        "the new clips selected"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_folder_lane_summarises_its_childrens_audio_stronger_when_collapsed() {
    let Some((dir, mut f)) = open("audio-plain.zproj", "folder") else {
        return;
    };
    let p = &mut f.app.session.project;
    let kids: Vec<_> = p
        .tracks()
        .into_iter()
        .filter(|t| !p.clip_ids(*t).is_empty())
        .collect();
    assert!(!kids.is_empty(), "tracks with clips");
    let folder = p.add_track("Group", zonus_box::Uuid::nil());
    for k in &kids {
        p.set_track_parent(*k, folder);
    }
    f.app.adopt_engine().unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let summary = |f: &mut Fixture| {
        let scene = f
            .app
            .arrangement
            .lanes_scene(&f.app.session.project, &f.app.view);
        scene.folder_summaries.first().cloned()
    };
    let open = summary(&mut f).expect("the folder's lane has a summary");
    assert!(!open.blocks.is_empty(), "blocks over its children's clips");
    assert!(
        open.wave.iter().any(|(mn, mx)| mx - mn > 0.1),
        "their waveforms merged in"
    );
    f.app.session.project.set_track_collapse(folder, 2);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let shut = summary(&mut f).expect("still summarised, collapsed");
    assert!(
        shut.block_alpha > open.block_alpha && shut.wave_alpha > open.wave_alpha,
        "fuller when it is all there is: {} > {}",
        shut.block_alpha,
        open.block_alpha
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_inspectors_normalize_sets_the_clips_gain_to_its_peak() {
    let Some((dir, mut f)) = open("audio-plain.zproj", "inspector-normalize") else {
        return;
    };
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::INSPECTOR)
    {
        f.command(commands::SHOW_INSPECTOR);
    }
    let p = &f.app.session.project;
    let track = *p
        .tracks()
        .iter()
        .find(|t| !p.clip_ids(**t).is_empty())
        .expect("a track with a clip");
    let clip = p.clip_ids(track)[0];
    let peak = {
        let p = &mut f.app.session.project;
        f.app
            .audio
            .handle
            .clip_window_peak(p, clip)
            .expect("a peak")
    };
    f.app.view.select_clip(clip);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let d = depth(&f);
    f.h.click_on(Role::Button, Some("Normalize"));
    f.deliver();
    let gain =
        zonus_app_core::clip_hit::gain_of(f.app.session.project.graph().get_box(clip).unwrap());
    assert!(
        (gain - 1.0 / peak).abs() < 1e-3,
        "gain {gain} for peak {peak}"
    );
    assert_eq!(depth(&f), d + 1, "one undo step");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn flatten_comps_bakes_the_selected_tracks_comps_into_clips_in_one_step() {
    let Some((dir, mut f)) = open("comps.zproj", "flatten") else {
        return;
    };
    let p = &f.app.session.project;
    let track = *(p.tracks().iter())
        .find(|t| !p.comp_group_ids(**t).is_empty())
        .expect("a track with a comp");
    let comps = p.comp_group_ids(track).len();
    let clips = p.clip_ids(track).len();
    // Not on a track without comps.
    let other = (p.tracks().into_iter()).find(|t| p.comp_group_ids(*t).is_empty());
    if let Some(t) = other {
        f.app.view.select_track(Some(t));
        let d = depth(&f);
        f.command(commands::FLATTEN_COMPS);
        assert_eq!(depth(&f), d, "nothing to flatten there");
    }
    f.app.view.select_track(Some(track));
    let d = depth(&f);
    f.command(commands::FLATTEN_COMPS);
    let p = &f.app.session.project;
    assert!(p.comp_group_ids(track).is_empty(), "the comps are gone");
    let made = p.clip_ids(track);
    assert_eq!(made.len(), clips + comps, "a clip per comp: {made:?}");
    assert_eq!(depth(&f), d + 1, "one undo step");
    let baked = f.app.view.selected_clips().to_vec();
    assert_eq!(baked.len(), comps, "the baked clips selected");
    let b = p.graph().get_box(baked[0]).unwrap();
    assert_eq!(b.get(zonus_model::schema::key::NAME).to_text(), "Comp");
    let media = b.get(zonus_model::schema::key::MEDIA).to_text();
    let dir_media = p.media_dir().unwrap().to_path_buf();
    assert!(
        dir_media.join(&media).is_file(),
        "{media} written into the project's media"
    );
    f.command(commands::UNDO);
    let p = &f.app.session.project;
    assert_eq!(
        p.comp_group_ids(track).len(),
        comps,
        "undo brings the comps back"
    );
    assert_eq!(p.clip_ids(track).len(), clips);
    let _ = std::fs::remove_dir_all(dir);
}

/// A multichannel clip folded to one lane looks stacked: two lines above it and two below, each
/// shorter than the one nearer it (C++ `drawFoldedStack`); with the grid over the clips, none of
/// its lines cross the strips they sit in.
#[test]
fn a_folded_clip_draws_its_stacked_edges_clear_of_the_grid() {
    let Some((dir, mut f)) = open("multichannel.zproj", "stack") else {
        return;
    };
    if !f.app.view.is_grid_over_clips() {
        f.command(commands::GRID_OVER_CLIPS);
    }
    // Thin lanes: its channels fold into one.
    f.app.view.set_zoom_y(0.5);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let scene = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    let c = (scene.clips.iter())
        .find(|c| c.badges.folded > 0 && c.w > 40.0)
        .expect("a folded clip on screen")
        .clone();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let list = f.h.ui.display_list(lanes).unwrap();
    let rects: Vec<zonus_ui::Rect> = (list.items().iter())
        .filter_map(|p| match p {
            zonus_ui::Primitive::Rect { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    let line = |y: f32, inset: f32| {
        rects.iter().any(|r| {
            r.h == 1.0
                && (r.y - y.round()).abs() < 0.5
                && (r.x - (c.x + inset)).abs() < 0.5
                && (r.w - (c.w - 2.0 * inset)).abs() < 0.5
        })
    };
    let (top, bottom) = (c.y, c.y + c.h);
    println!(
        "clip {:?}, {} ch folded",
        (c.x, c.y, c.w, c.h),
        c.badges.folded
    );
    assert!(
        line(top - 2.0, 4.0) && line(top - 4.0, 8.0),
        "two lines above"
    );
    assert!(
        line(bottom + 1.0, 4.0) && line(bottom + 3.0, 8.0),
        "two lines below"
    );
    // The grid is drawn behind the lanes; the strips are painted over it before the lines.
    let grid_after = (list.items().iter()).rposition(|p| {
        matches!(p, zonus_ui::Primitive::Rect { rect, .. }
            if rect.w == 1.0 && rect.x > c.x + 8.0 && rect.x < c.x + c.w - 8.0
                && rect.y <= top - 4.0 && rect.y + rect.h >= top)
    });
    let strip = (list.items().iter()).rposition(|p| {
        matches!(p, zonus_ui::Primitive::Rect { rect, .. }
            if (rect.y - (top - 4.0)).abs() < 0.5 && rect.h == 4.0)
    });
    println!("last grid line through the strip at {grid_after:?}, the strip at {strip:?}");
    assert!(strip.is_some(), "the strip above kept clear");
    assert!(grid_after < strip, "no grid line through it after");
    let main = f.app.main_window().unwrap();
    snapshot_window_into(&mut f, main, "ZONUS_FX_SNAPSHOT", "-folded-stack");
    let _ = std::fs::remove_dir_all(dir);
}
