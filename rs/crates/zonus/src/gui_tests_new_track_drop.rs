//! A clip dragged below the last track (the person's request of 2026-10-27, Rust only): the lanes
//! show a placeholder for the track the drop would add, the clip's ghost in it; dropped there, the
//! track is made and the clip lands on it, one undo step -- moved, or copied with ⌥.

use super::*;
use zonus_app_core::arrangement::ClipKind;
use zonus_ui::{Modifiers, Point, PointerButton};

fn open(tag: &str) -> Option<(PathBuf, Fixture)> {
    let (dir, copy) = corpus_copy("audio-plain.zproj", tag)?;
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    Some((dir, f))
}

/// The first audio clip on screen and a point on its body, and a point below the last lane.
fn clip_and_below(f: &mut Fixture) -> (zonus_box::Uuid, Point, Point) {
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let scene = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    let c = (scene.clips.iter())
        .find(|c| c.kind == ClipKind::Audio && c.w > 40.0)
        .expect("an audio clip on screen")
        .clone();
    let last = *f.app.arrangement.lanes().last().unwrap();
    let below = (f64::from(last.top + last.height) - f.app.arrangement.scroll_y) as f32 + 30.0;
    assert!(below < o.h, "room below the last lane: {below} of {}", o.h);
    // On the body, clear of the gain line.
    let at = Point::new(o.x + c.x + c.w / 2.0, o.y + c.y + c.h * 0.3);
    (c.id, at, Point::new(at.x + 40.0, o.y + below))
}

fn drawn(f: &mut Fixture, id: zonus_box::Uuid) -> usize {
    let scene = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    scene.clips.iter().filter(|c| c.id == id).count()
}

#[test]
fn a_clip_dropped_below_the_last_track_lands_on_a_new_one() {
    let Some((dir, mut f)) = open("new-track-drop") else {
        return;
    };
    let (clip, at, below) = clip_and_below(&mut f);
    let p = &f.app.session.project;
    let (tracks, from) = (p.tracks().len(), p.track_of_clip(clip).unwrap());
    let depth = p.graph().history_mark().depth;

    f.h.press(PointerButton::Primary, at);
    f.deliver();
    f.h.move_to(Point::new(at.x + 20.0, at.y));
    f.h.move_to(below);
    f.deliver();
    let scene = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    let bands: Vec<(f32, usize)> = (scene.new_tracks.iter())
        .map(|b| (b.y, b.ghosts.len()))
        .collect();
    println!(
        "placeholders (y, ghosts): {bands:?}, the clip drawn {} times",
        drawn(&mut f, clip)
    );
    assert_eq!(bands.len(), 1, "one placeholder");
    assert_eq!(bands[0].1, 1, "the clip's ghost in it");
    assert_eq!(drawn(&mut f, clip), 0, "not drawn on a lane meanwhile");
    let win = f.app.main_window().unwrap();
    snapshot_window_into(&mut f, win, "ZONUS_NEWTRACK_SNAPSHOT", "");
    f.h.release(PointerButton::Primary, below);
    f.deliver();

    let p = &f.app.session.project;
    let now = p.tracks();
    let on = p.track_of_clip(clip).unwrap();
    println!(
        "tracks {tracks} -> {}, the clip on {:?}",
        now.len(),
        p.track_name(on)
    );
    assert_eq!(now.len(), tracks + 1, "a track made");
    assert!(!p.clip_ids(from).contains(&clip), "moved off its track");
    assert!(
        on != from && !now[..tracks].contains(&on),
        "onto the new one"
    );
    assert_eq!(p.graph().history_mark().depth, depth + 1, "one undo step");
    let left = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    assert!(left.new_tracks.is_empty(), "the placeholder gone");
    f.command(commands::UNDO);
    let p = &f.app.session.project;
    assert_eq!(
        (p.tracks().len(), p.track_of_clip(clip)),
        (tracks, Some(from)),
        "undone"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn with_option_the_clip_stays_and_its_copy_lands_on_the_new_track() {
    let Some((dir, mut f)) = open("new-track-copy") else {
        return;
    };
    let (clip, at, below) = clip_and_below(&mut f);
    let p = &f.app.session.project;
    let (tracks, from) = (p.tracks().len(), p.track_of_clip(clip).unwrap());
    f.h.press(PointerButton::Primary, at);
    f.deliver();
    f.h.move_to(Point::new(at.x + 20.0, at.y));
    f.h.hold(Modifiers {
        alt: true,
        ..Modifiers::default()
    });
    f.h.move_to(below);
    f.deliver();
    f.h.release(PointerButton::Primary, below);
    f.deliver();
    f.h.release_modifiers();
    let p = &f.app.session.project;
    let new = *p.tracks().last().unwrap();
    println!(
        "tracks {tracks} -> {}, the new one holds {}",
        p.tracks().len(),
        p.clip_ids(new).len()
    );
    assert_eq!(p.tracks().len(), tracks + 1);
    assert_eq!(p.track_of_clip(clip), Some(from), "the original stays");
    assert_eq!(p.clip_ids(new).len(), 1, "its copy on the new track");
    let _ = std::fs::remove_dir_all(dir);
}
