//! Takes and clips crossing between comps and tracks (C++ `moveTakeToComp`, `moveTakeToTrack`,
//! `unpackTakesToTracks`, `clipsToComp`): the window travels, the source tidies up, one undo each.

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::project::{ClipInput, Project};
use zonus_model::schema::key;
use zonus_model::timeline::CompSegment;

const SR: i64 = 48000;

/// A comp from 1 s to 5 s on "Vox" with takes A (row 0) and B (row 1, slid 1 s later) of 10 s
/// files, A playing 1-3 s and B 3-5 s; and an empty track "Dest".
fn fx() -> (Project, Uuid, Uuid, Uuid, Uuid, Uuid) {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    let vox = p.add_track("Vox", Uuid::nil());
    let dest = p.add_track("Dest", Uuid::nil());
    let cg = p.add_comp_group(vox, SR, 4 * SR);
    let a = p.add_take(cg, "a.wav", 0, 10 * SR, "Take A", 0);
    let b = p.add_take(cg, "b.wav", 0, 10 * SR, "Take B", 1);
    for (take, media) in [(a, "a.wav"), (b, "b.wav")] {
        p.graph_mut().set(take, key::MEDIA, media);
        p.note_media_length(media, Some(10 * SR));
    }
    p.set_take_edit(b, SR, 0, 0);
    let seg = |from, to, lane| CompSegment { from, to, lane };
    p.set_comp_segments(cg, &[seg(SR, 3 * SR, 0), seg(3 * SR, 5 * SR, 1)]);
    p.graph_mut().clear_history();
    (p, vox, dest, cg, a, b)
}

fn window(p: &Project, clip: Uuid) -> (i64, i64, i64) {
    let tc = p.time_conv();
    let b = p.graph().get_box(clip).unwrap();
    (
        boxtime::start(b, &tc),
        boxtime::offset(b, &tc),
        boxtime::length(b, &tc),
    )
}

#[test]
fn a_take_moved_onto_a_track_is_a_clip_where_it_was_dropped() {
    let (mut p, _, dest, cg, a, b) = fx();
    assert_eq!(
        p.take_window(b, SR).unwrap().start,
        2 * SR,
        "B starts a second later"
    );
    let clip = p.move_take_to_track(b, dest, 6 * SR);
    assert!(!clip.is_nil());
    assert_eq!(
        window(&p, clip),
        (6 * SR, 0, 10 * SR),
        "its whole media, at the drop"
    );
    assert_eq!(
        p.graph().get_box(clip).unwrap().get(key::MEDIA).to_text(),
        "b.wav"
    );
    assert_eq!(p.take_ids(cg), [a], "out of the comp");
    p.undo();
    assert_eq!(p.take_ids(cg).len(), 2, "one undo");
    assert!(p.clip_ids(dest).is_empty());
}

#[test]
fn a_take_moved_into_another_comp_keeps_its_window_at_the_drop() {
    let (mut p, vox, _, cg, _, b) = fx();
    let other = p.add_comp_group(vox, 20 * SR, 4 * SR);
    let t = p.move_take_to_comp(b, other, -1, 21 * SR);
    assert!(!t.is_nil());
    let w = p.take_window(t, 20 * SR).unwrap();
    assert_eq!((w.start, w.offset, w.length), (21 * SR, 0, 10 * SR));
    assert_eq!(p.take_ids(other), [t]);
    assert_eq!(p.take_ids(cg).len(), 1);
    assert!(
        p.move_take_to_comp(t, other, 0, 0).is_nil(),
        "same comp: a lane move instead"
    );
}

#[test]
fn unpack_copies_each_take_row_onto_a_new_track_and_keeps_the_comp() {
    let (mut p, _, _, cg, _, _) = fx();
    let n = p.tracks().len();
    let made = p.unpack_takes_to_tracks(cg);
    assert_eq!(made.len(), 2);
    assert_eq!(p.tracks().len(), n + 2);
    let names: Vec<String> = made
        .iter()
        .map(|t| p.track_box(*t).unwrap().get(key::NAME).to_text())
        .collect();
    assert_eq!(names, ["Take A", "Take B"]);
    assert_eq!(
        window(&p, p.clip_ids(made[1])[0]),
        (2 * SR, 0, 10 * SR),
        "B where it plays"
    );
    assert_eq!(p.take_ids(cg).len(), 2, "the comp stays");
    p.undo();
    assert_eq!(p.tracks().len(), n, "one undo");
}

#[test]
fn clips_become_the_takes_of_one_new_comp_spanning_them() {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    let t = p.add_track("Gtr", Uuid::nil());
    let clip = |p: &mut Project, start, media: &str| {
        let c = p.add_clip(
            t,
            &ClipInput {
                name: media.into(),
                start,
                offset: SR / 2,
                length: 2 * SR,
                media: media.into(),
                ..Default::default()
            },
            "",
        );
        p.note_media_length(media, Some(10 * SR));
        c
    };
    let c1 = clip(&mut p, SR, "one.wav");
    let c2 = clip(&mut p, 2 * SR, "two.wav");
    p.graph_mut().clear_history();
    let cg = p.clips_to_comp(&[c2, c1]);
    assert!(!cg.is_nil());
    assert!(p.clip_ids(t).is_empty(), "the clips are takes now");
    let tc = p.time_conv();
    let b = p.graph().get_box(cg).unwrap();
    assert_eq!(
        (boxtime::start(b, &tc), boxtime::loop_length(b, &tc)),
        (SR, 3 * SR),
        "the region spans them"
    );
    let takes = p.take_ids(cg);
    let starts: Vec<i64> = takes
        .iter()
        .map(|x| p.take_window(*x, SR).unwrap().start)
        .collect();
    assert_eq!(starts, [SR, 2 * SR], "by start, each where it was");
    assert_eq!(p.take_window(takes[0], SR).unwrap().offset, SR / 2);
    p.undo();
    assert_eq!(p.clip_ids(t).len(), 2, "one undo");

    // The first clip asked for names the comp's track: when it is on none, nothing is made, as in
    // C++ (`ProjectTakes.cpp:290-291`), rather than the comp landing on another clip's track.
    // A take of the undone comp, so on no track; the two clips are back on theirs.
    let take = takes[0];
    let steps = p.graph().history_steps();
    let made = p.clips_to_comp(&[take, c1]);
    println!(
        "a take first: {made:?}, undo steps {steps:?} -> {:?}",
        p.graph().history_steps()
    );
    assert!(made.is_nil(), "nil when the first is on no track");
    assert_eq!(p.graph().history_steps(), steps, "and no undo step");
}

/// A take whose warp runs past media x ratio plays its media out at the warp's length: its window
/// is measured against what it plays (`played_media_length_of`, the engine's window limit), and a
/// move keeps that window. A marker the app places is held inside the window and rescaled with
/// the ratio, so the end stays at media x ratio; one past it comes from a file, written here as a
/// file holds it.
#[test]
fn a_warped_takes_window_is_its_played_length_and_a_move_keeps_it() {
    use zonus_box::{Object, Value};
    let (mut p, vox, _, _, _, b) = fx();
    let marker: Value = Object::new()
        .with("srcSec", 9.0)
        .with("dstSec", 11.0)
        .into();
    p.graph_mut()
        .set(b, key::WARP_MARKERS, Value::from(vec![marker]));
    let played = p.played_media_length_of(b);
    assert_eq!(
        played,
        12 * SR,
        "nine seconds of source in eleven, the last one at its ratio"
    );

    let w = p.take_window(b, SR).unwrap();
    assert_eq!(
        (w.offset, w.length),
        (0, played),
        "the whole take, at its played length"
    );

    let other = p.add_comp_group(vox, 30 * SR, 4 * SR);
    let t = p.move_take_to_comp(b, other, -1, 31 * SR);
    assert!(!t.is_nil());
    let moved = p.take_window(t, 30 * SR).unwrap();
    assert_eq!(
        (moved.start, moved.offset, moved.length),
        (31 * SR, 0, played),
        "the move keeps the played window"
    );
}

/// Switching a comp to follow the tempo mirrors each take's window onto its clip keys (C++
/// `mirrorTakeWindow`), and the mirror is sized by what the take plays, as `take_window` is: a
/// warp past media x ratio (here, from a file) gives 12 s, not the 10 s media x ratio says.
#[test]
fn a_comp_set_to_follow_the_tempo_mirrors_a_warped_takes_played_length() {
    use zonus_box::{Object, Value};
    let (mut p, _, _, cg, _, b) = fx();
    let marker: Value = Object::new()
        .with("srcSec", 9.0)
        .with("dstSec", 11.0)
        .into();
    p.graph_mut()
        .set(b, key::WARP_MARKERS, Value::from(vec![marker]));
    p.set_comp_follow_tempo(cg, true).expect("follows");
    let (_, offset, length) = window(&p, b);
    assert_eq!(
        (offset, length),
        (0, 12 * SR),
        "the mirror is the take's played window"
    );
}

/// The follow-tempo restretch measures the take as it plays BEFORE it restretches it (C++ the
/// restretch's `fullNow`): the same warp past media x ratio (12 s at 120 bpm), the tempo halved,
/// is twice that, 24 s -- not twice the 10 s media x ratio says.
#[test]
fn the_tempo_restretch_measures_a_warped_take_as_it_plays() {
    use zonus_box::{Object, Value};
    let (mut p, _, _, cg, _, b) = fx();
    let marker: Value = Object::new()
        .with("srcSec", 9.0)
        .with("dstSec", 11.0)
        .into();
    p.graph_mut()
        .set(b, key::WARP_MARKERS, Value::from(vec![marker]));
    p.set_comp_follow_tempo(cg, true).expect("follows");
    p.set_tempo(60.0);
    let (_, offset, length) = window(&p, b);
    assert_eq!(
        (offset, length, p.clip_stretch_ratio(b)),
        (0, 24 * SR, 2.0),
        "twice the 12 s it played"
    );
}

/// A plain clip dragged onto a comp becomes one of its takes (C++ `moveClipToCompAsTake`): on the
/// lane asked for -- the lane count is a fresh one -- where it was dropped, its window into the media
/// and its gain kept, the clip gone and its track kept, all one undo step.
#[test]
fn a_clip_moved_into_a_comp_is_a_take_where_it_was_dropped() {
    let (mut p, vox, dest, cg, a, _) = fx();
    let clip = p.add_clip(
        dest,
        &ClipInput {
            name: "Ad lib".into(),
            start: 5 * SR,
            offset: SR,
            length: 3 * SR,
            gain: 0.5,
            media: "c.wav".into(),
            ..ClipInput::default()
        },
        "c.wav",
    );
    p.note_media_length("c.wav", Some(10 * SR));
    p.graph_mut().clear_history();

    let t = p.move_clip_to_comp_as_take(clip, cg, 2, 2 * SR);
    assert!(!t.is_nil());
    let w = p.take_window(t, SR).unwrap();
    let got = (w.start, w.offset, w.length, w.gain, p.take_lane(t));
    assert_eq!(
        got,
        (2 * SR, SR, 3 * SR, 0.5, 2),
        "at the drop, its window and gain, a fresh lane"
    );
    assert_eq!(p.take_ids(cg).len(), 3);
    assert!(
        p.clip_ids(dest).is_empty() && p.tracks().contains(&dest),
        "the clip is gone, its track stays"
    );

    p.undo();
    assert_eq!(
        (p.clip_ids(dest), p.take_ids(cg).len()),
        (vec![clip], 2),
        "one undo step"
    );
    assert!(
        p.move_clip_to_comp_as_take(a, cg, 0, 0).is_nil() && p.tracks().contains(&vox),
        "a take is no track clip: refused"
    );
}

/// Whether a moved clip or take follows the tempo is where it lands (C++ `carryPlayback`, the same
/// for a clip and a take moved into a comp, and `carryTakeOntoClip` out of one): into a following
/// comp it follows and the comp measures it with the rest; into a comp that does not, a clip that
/// followed stops; out of a following comp onto a track, the clip follows and measures its own span.
#[test]
fn a_move_follows_the_tempo_where_it_lands() {
    let follow = |p: &Project, b: Uuid| {
        let bx = p.graph().get_box(b).unwrap();
        (
            bx.get(key::FOLLOW_TEMPO).to_bool(),
            bx.has(key::FOLLOW_START_BEAT),
            bx.has(key::FOLLOW_BEATS),
        )
    };
    let add = |p: &mut Project, t: Uuid, start: i64| {
        p.add_clip(
            t,
            &ClipInput {
                name: "c".into(),
                start,
                length: SR,
                media: "c.wav".into(),
                ..ClipInput::default()
            },
            "c.wav",
        )
    };

    // A plain clip into a following comp: it follows, and the comp measured it.
    let (mut p, _, dest, cg, _, _) = fx();
    p.note_media_length("c.wav", Some(10 * SR));
    p.set_comp_follow_tempo(cg, true).expect("follows");
    let clip = add(&mut p, dest, 6 * SR);
    let t = p.move_clip_to_comp_as_take(clip, cg, -1, 2 * SR);
    assert!(follow(&p, t).0, "it follows its comp");
    assert!(
        follow(&p, t).1,
        "and the comp measured it: {:?}",
        follow(&p, t)
    );

    // A clip that followed, into a comp that does not: it stops.
    let (mut p, _, dest, cg, _, _) = fx();
    p.note_media_length("c.wav", Some(10 * SR));
    let clip = add(&mut p, dest, 6 * SR);
    p.graph_mut().set(clip, key::FOLLOW_TEMPO, true);
    let t = p.move_clip_to_comp_as_take(clip, cg, -1, 2 * SR);
    assert!(!follow(&p, t).0, "the comp it lands in decides");

    // A take out of a following comp onto a track: the clip follows, its own span measured.
    let (mut p, _, dest, cg, a, _) = fx();
    p.set_comp_follow_tempo(cg, true).expect("follows");
    let c = p.move_take_to_track(a, dest, 6 * SR);
    assert_eq!(
        (follow(&p, c).0, follow(&p, c).2),
        (true, true),
        "it follows, with its own followBeats"
    );
}

/// A new row (lane -1, the folder's new-row strip) is the one after the last row C++ builds: a take
/// whose media is missing has no runtime clip there and makes no row (`ProjectTakes.cpp`'s reconcile
/// `ensureLanes` only for the takes it builds; the strip's lane is `getNumLanes()`).
#[test]
fn a_new_row_comes_after_the_takes_that_play_not_after_a_missing_one() {
    let (mut p, vox, _, cg, a, _) = fx();
    let other = p.add_comp_group(vox, 20 * SR, 4 * SR);
    let o = p.add_take(other, "o.wav", 0, 10 * SR, "Take O", 0);
    let gone = p.add_take(other, "gone.wav", 0, 10 * SR, "Take Gone", 1);
    p.graph_mut().set(o, key::MEDIA, "o.wav");
    p.graph_mut().set(gone, key::MEDIA, "gone.wav");
    p.note_media_length("o.wav", Some(10 * SR));
    p.note_missing_media("gone.wav");
    let t = p.move_take_to_comp(a, other, -1, 21 * SR);
    let lane = p.take_lane(t);
    println!("lanes of the takes that play: [0], a missing one on 1; the new row: {lane}");
    assert_eq!(lane, 1, "the row after the last one that plays");
    assert_eq!(p.take_ids(cg).len(), 1);
}
