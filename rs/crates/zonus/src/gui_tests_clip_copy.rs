//! A clip copied with the mouse (the person's request of 2026-10-27, Rust only): pressed, dragged,
//! the `drag.copy` modifier (⌥) pressed meanwhile -- the clip stays and its copy goes where the
//! pointer takes it, the cursor an arrow with a plus while it does. Let go of ⌥ before the button
//! and it is a move again.

use super::*;
use zonus_app_core::arrangement::ClipKind;
use zonus_ui::{CursorIcon, Modifiers, Point, PointerButton};

const OPTION: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: true,
    meta: false,
};

fn open(tag: &str) -> Option<(PathBuf, Fixture)> {
    let (dir, copy) = corpus_copy("audio-plain.zproj", tag)?;
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    Some((dir, f))
}

/// The widest audio clip on screen: its id, track, start, and a point on its body (window
/// coordinates).
fn a_clip(f: &mut Fixture) -> (zonus_box::Uuid, zonus_box::Uuid, i64, Point) {
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let p = &f.app.session.project;
    let scene = f.app.arrangement.lanes_scene(p, &f.app.view);
    let c = (scene.clips.iter())
        .filter(|c| c.kind == ClipKind::Audio)
        .max_by(|a, b| a.w.total_cmp(&b.w))
        .expect("an audio clip on screen");
    let track = p.track_of_clip(c.id).unwrap();
    let start = zonus_model::boxtime::start(p.graph().get_box(c.id).unwrap(), &p.time_conv());
    (
        c.id,
        track,
        start,
        Point::new(o.x + c.x + c.w / 2.0, o.y + c.y + c.h * 0.6),
    )
}

fn drawn(f: &mut Fixture, id: zonus_box::Uuid) -> usize {
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    scene.clips.iter().filter(|c| c.id == id).count()
}

#[test]
fn option_pressed_while_a_clip_is_dragged_copies_it_and_leaves_it_where_it_was() {
    let Some((dir, mut f)) = open("clip-copy") else {
        return;
    };
    let (clip, track, start, at) = a_clip(&mut f);
    let win = f.app.main_window().unwrap();
    let before = f.app.session.project.clip_ids(track);
    let depth = f.app.session.project.graph().history_mark().depth;

    // A plain drag first: a move, the grab cursor, the clip drawn once.
    f.h.press(PointerButton::Primary, at);
    f.deliver();
    let mid = Point::new(at.x + 40.0, at.y);
    f.h.move_to(mid);
    f.deliver();
    println!(
        "dragging: cursor {:?}, drawn {}",
        f.h.ui.cursor(win),
        drawn(&mut f, clip)
    );
    assert_eq!(f.h.ui.cursor(win), CursorIcon::Grab);
    assert_eq!(drawn(&mut f, clip), 1, "moved, not copied");

    // ⌥ pressed with the pointer still: a copy, the original back in place and the copy where the
    // pointer is, the arrow with a plus.
    f.h.hold(OPTION);
    f.deliver();
    println!(
        "⌥ held: cursor {:?}, drawn {}",
        f.h.ui.cursor(win),
        drawn(&mut f, clip)
    );
    assert_eq!(
        f.h.ui.cursor(win),
        CursorIcon::Copy,
        "the copy cursor at once"
    );
    assert_eq!(
        drawn(&mut f, clip),
        2,
        "the clip where it was, and its copy"
    );
    let to = Point::new(at.x + 120.0, at.y);
    f.h.move_to(to);
    f.deliver();
    f.h.release(PointerButton::Primary, to);
    f.deliver();
    f.h.release_modifiers();

    let p = &f.app.session.project;
    let after = p.clip_ids(track);
    let tc = p.time_conv();
    let starts: Vec<i64> = (after.iter())
        .map(|c| zonus_model::boxtime::start(p.graph().get_box(*c).unwrap(), &tc))
        .collect();
    println!(
        "clips {} -> {}, starts {starts:?}",
        before.len(),
        after.len()
    );
    assert_eq!(after.len(), before.len() + 1, "one clip more");
    let start_of = |c| zonus_model::boxtime::start(p.graph().get_box(c).unwrap(), &tc);
    assert_eq!(start_of(clip), start, "the original where it was");
    let copy = *after.iter().find(|c| !before.contains(c)).unwrap();
    assert!(
        start_of(copy) > start,
        "the copy later, where it was dragged"
    );
    assert_eq!(f.app.view.selected_clips(), [copy], "the copy selected");
    assert_eq!(p.graph().history_mark().depth, depth + 1, "one undo step");
    f.command(commands::UNDO);
    assert_eq!(f.app.session.project.clip_ids(track), before, "undone");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn option_let_go_before_the_button_makes_it_a_move_again() {
    let Some((dir, mut f)) = open("clip-copy-off") else {
        return;
    };
    let (clip, track, start, at) = a_clip(&mut f);
    let win = f.app.main_window().unwrap();
    let before = f.app.session.project.clip_ids(track).len();
    // ⌥ held from the press on, then let go.
    f.h.hold(OPTION);
    f.h.press(PointerButton::Primary, at);
    f.deliver();
    let to = Point::new(at.x + 120.0, at.y);
    f.h.move_to(to);
    f.deliver();
    assert_eq!(f.h.ui.cursor(win), CursorIcon::Copy);
    f.h.release_modifiers();
    f.deliver();
    assert_eq!(f.h.ui.cursor(win), CursorIcon::Grab, "a move again");
    assert_eq!(drawn(&mut f, clip), 1);
    f.h.release(PointerButton::Primary, to);
    f.deliver();
    let p = &f.app.session.project;
    let moved = zonus_model::boxtime::start(p.graph().get_box(clip).unwrap(), &p.time_conv());
    println!("moved from {start} to {moved}");
    assert_eq!(p.clip_ids(track).len(), before, "no copy");
    assert!(moved > start, "the clip itself moved");
    let _ = std::fs::remove_dir_all(dir);
}
