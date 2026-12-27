//! Audio clips in the document: the model halves of `tests/Tests_Clips.cpp` ("clip box-graph",
//! "clip fades", "clip crossfade", "clip cross-track", "clip split/delete", "clip properties",
//! "clip ripple", "clip phase invert").
//!
//! C++ made a runtime clip from a buffer and read the runtime clip back; P1 has no runtime, so a
//! clip is added by its window and read through `boxtime`; a source length comes from
//! `note_media_length`, as the runtime reports it. Rendering checks, normalize, glue (they need the
//! audio), duplicate and paste (with the MIDI clips, where C++ keeps them) are elsewhere.

use std::path::PathBuf;

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::project::{ClipInput, Project};
use zonus_model::schema::{self, key};
use zonus_model::timeline::FadeCurve;

fn clip(p: &mut Project, track: Uuid, start: i64, length: i64) -> Uuid {
    p.add_clip(
        track,
        &ClipInput {
            name: "c".into(),
            start,
            length,
            gain: 1.0,
            ..ClipInput::default()
        },
        "",
    )
}

/// (start, offset, length, fade in, fade out) of a clip, in samples.
fn window(p: &Project, id: Uuid) -> (i64, i64, i64, i64, i64) {
    let tc = p.time_conv();
    let b = p.graph().get_box(id).expect("clip box");
    (
        boxtime::start(b, &tc),
        boxtime::offset(b, &tc),
        boxtime::length(b, &tc),
        boxtime::fade_in(b, &tc),
        boxtime::fade_out(b, &tc),
    )
}

fn starts(p: &Project, track: Uuid) -> Vec<i64> {
    let mut v: Vec<i64> = p
        .clip_ids(track)
        .into_iter()
        .map(|c| window(p, c).0)
        .collect();
    v.sort_unstable();
    v
}

fn flag(p: &Project, id: Uuid, k: &str) -> bool {
    p.graph().get_box(id).unwrap().get(k).to_bool()
}

#[test]
fn add_move_trim_gain_and_multi_move_each_undo_in_one_step() {
    let mut p = Project::new();
    let t = p.add_track("Audio", Uuid::nil());
    let a = clip(&mut p, t, 5000, 1000);
    assert!(!a.is_nil());
    assert_eq!(p.clip_ids(t), [a], "linked under the track");
    assert_eq!(window(&p, a).0, 5000);

    p.move_clip(a, 8000);
    assert_eq!(window(&p, a).0, 8000);
    p.undo();
    assert_eq!(window(&p, a).0, 5000, "undo restores the position");

    p.trim_clip(a, 5200, 200, 600);
    assert_eq!(
        window(&p, a),
        (5200, 200, 600, 0, 0),
        "trim sets the window"
    );
    p.undo();
    assert_eq!(
        window(&p, a),
        (5000, 0, 1000, 0, 0),
        "one undo restores the whole trim"
    );

    p.set_clip_gain(a, 0.5);
    assert_eq!(
        p.graph().get_box(a).unwrap().get(key::GAIN).to_double(),
        0.5
    );
    p.undo();
    assert_eq!(
        p.graph().get_box(a).unwrap().get(key::GAIN).to_double(),
        1.0
    );

    let b = clip(&mut p, t, 20000, 500);
    p.move_clips(&[a, b], 1000, 0, &[]);
    assert_eq!(
        (window(&p, a).0, window(&p, b).0),
        (6000, 21000),
        "the whole selection moves"
    );
    p.undo();
    assert_eq!(
        (window(&p, a).0, window(&p, b).0),
        (5000, 20000),
        "in one step"
    );
}

#[test]
fn fades_are_one_step_and_marked_manual() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let c = clip(&mut p, t, 0, 2000);
    p.set_clip_fade_in(c, 500, FadeCurve::SCurve as i32);
    assert_eq!(window(&p, c).3, 500);
    assert_eq!(
        p.graph()
            .get_box(c)
            .unwrap()
            .get(key::FADE_IN_CURVE)
            .to_int(),
        2
    );
    p.undo();
    assert_eq!(window(&p, c).3, 0, "undo restores no fade-in");
    p.set_clip_fade_out(c, 300, 0);
    p.remove_fades(c);
    assert_eq!((window(&p, c).3, window(&p, c).4), (0, 0));
}

#[test]
fn an_overlap_becomes_a_crossfade_and_separating_clears_it() {
    let mut p = Project::new();
    let t = p.add_track("X", Uuid::nil());
    let a = clip(&mut p, t, 0, 1000);
    let b = clip(&mut p, t, 2000, 1000);
    p.move_clips(&[b], -1500, 0, &[]); // B -> [500, 1500)
    assert_eq!(
        (window(&p, a).4, window(&p, b).3),
        (500, 500),
        "the overlap sets both fades"
    );
    assert!(
        flag(&p, a, key::FADE_OUT_XFADE) && flag(&p, b, key::FADE_IN_XFADE),
        "marked as auto-crossfades"
    );
    p.move_clips(&[b], 1500, 0, &[]);
    assert_eq!(
        (window(&p, a).4, window(&p, b).3),
        (0, 0),
        "separating clears them"
    );
    p.undo();
    assert_eq!(window(&p, a).4, 500, "undo restores the crossfade");
    p.undo();
    assert_eq!(
        (window(&p, b).0, window(&p, a).4),
        (2000, 0),
        "and the first move, in one step"
    );
}

#[test]
fn a_cross_track_move_reparents_and_skips_tracks_that_refuse_clips() {
    let mut p = Project::new();
    let t0 = p.add_track("T0", Uuid::nil());
    let t1 = p.add_track("T1", Uuid::nil());
    let c = clip(&mut p, t0, 1000, 800);
    p.move_clips(&[c], 0, 1, &[]);
    assert!(
        p.clip_ids(t0).is_empty() && p.clip_ids(t1) == [c],
        "re-parented one lane down"
    );
    p.undo();
    assert_eq!(p.clip_ids(t0), [c], "undo restores the original track");

    let v = p.add_vca_track("V");
    p.move_track(v, 1); // the VCA sits between T0 and T1
    p.move_clips(&[c], 0, 1, &[]);
    assert_eq!(
        p.clip_ids(t0),
        [c],
        "a target that refuses clips keeps the clip where it was"
    );
    assert!(p.clip_ids(v).is_empty());
}

#[test]
fn split_and_delete() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let c = clip(&mut p, t, 5000, 1000);
    let r = p.split_clip(c, 5300);
    assert!(!r.is_nil());
    assert_eq!(p.clip_ids(t).len(), 2);
    assert_eq!(
        window(&p, c),
        (5000, 0, 300, 0, 0),
        "left half [5000, 5300)"
    );
    assert_eq!(
        window(&p, r),
        (5300, 300, 700, 0, 0),
        "right half windows in at the cut"
    );
    assert!(
        p.split_clip(c, 9000).is_nil(),
        "a cut outside the clip is refused"
    );
    p.undo();
    assert!(
        p.clip_ids(t).len() == 1 && window(&p, c).2 == 1000,
        "undo merges it back"
    );
    p.redo();
    p.remove_clips(&[r], 0);
    assert_eq!(p.clip_ids(t), [c]);
    p.undo();
    assert_eq!(window(&p, r).1, 300, "undo restores the deleted half");
}

#[test]
fn properties_and_what_a_split_carries() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let c = clip(&mut p, t, 0, 1000);
    p.set_clip_reversed(c, true);
    p.set_clip_phase_invert(c, true);
    p.set_clip_muted(c, true);
    p.set_clip_colour(c, 0xff44_5566);
    p.set_clip_looped(c, true);
    p.set_clip_channel_mode(c, 3, 2);
    p.set_clip_rating(c, 5);
    assert_eq!(p.clip_rating(c), 1, "the rating is a star: clamped to 0..1");
    let describe = |p: &Project, id: Uuid| -> String {
        let props = schema::capture_clip_playback(p.graph().get_box(id).unwrap());
        props
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let original = describe(&p, c);
    assert!(
        original.contains("reversed=true")
            && original.contains("channelMode=3")
            && original.contains("channelIndex=2"),
        "the original has every property set: {original}"
    );
    let r = p.split_clip(c, 500);
    let right = describe(&p, r);
    assert_eq!(
        right, original,
        "a split half plays exactly like the original"
    );
    p.set_clip_colour(c, 0);
    assert_eq!(
        p.graph().get_box(c).unwrap().get(key::COLOUR).to_int(),
        0,
        "0 means inherit the track's"
    );
}

#[test]
fn ripple_delete_per_track_and_across_all() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    clip(&mut p, t, 0, 100);
    let b = clip(&mut p, t, 200, 100);
    clip(&mut p, t, 400, 100);
    p.remove_clips(&[b], 1);
    assert_eq!(starts(&p, t), [0, 300], "per-track ripple closes the gap");
    p.undo();
    assert_eq!(starts(&p, t), [0, 200, 400]);

    let mut q = Project::new();
    let t1 = q.add_track("T1", Uuid::nil());
    let t2 = q.add_track("T2", Uuid::nil());
    let a = clip(&mut q, t1, 0, 100);
    clip(&mut q, t1, 200, 100);
    clip(&mut q, t2, 250, 100);
    q.remove_clips(&[a], 2);
    assert_eq!(
        (starts(&q, t1), starts(&q, t2)),
        (vec![100], vec![150]),
        "all-tracks ripple shifts every track"
    );
}

#[test]
fn phase_invert_undoes_and_survives_a_save() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let c = clip(&mut p, t, 0, 1000);
    assert!(!flag(&p, c, key::PHASE_INVERT));
    p.set_clip_phase_invert(c, true);
    p.undo();
    assert!(!flag(&p, c, key::PHASE_INVERT));
    p.redo();
    let dir: PathBuf =
        std::env::temp_dir().join(format!("zonus-rs-phase-{}", Uuid::new_v4().simple()));
    zonus_model::bundle::save_folder(&mut p, 48000.0, &dir).unwrap();
    let mut q = Project::new();
    zonus_model::bundle::load_folder(&mut q, &dir).unwrap();
    assert!(
        flag(&q, c, key::PHASE_INVERT),
        "round-trips through save and load"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn locked_clips_refuse_edits_and_the_master_takes_none() {
    let mut p = Project::new();
    p.ensure_master_track();
    let m = p.master_track().unwrap();
    assert!(
        clip(&mut p, m, 0, 100).is_nil(),
        "the master plays no clips"
    );
    let t = p.add_track("T", Uuid::nil());
    let c = clip(&mut p, t, 0, 100);
    p.set_track_frozen(t, true);
    p.move_clip(c, 400);
    assert_eq!(
        window(&p, c).0,
        400,
        "a frozen flag with no render is no lock, as in C++"
    );
    p.note_frozen_audio(t, true);
    p.move_clip(c, 500);
    p.set_clip_gain(c, 0.1);
    assert_eq!(window(&p, c).0, 400, "a frozen track's clips do not move");
    assert_eq!(
        p.graph().get_box(c).unwrap().get(key::GAIN).to_double(),
        1.0
    );
}

#[test]
fn the_media_registry_is_an_upsert_off_the_undo_stack() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let mark = p.graph().history_mark();
    p.register_media_source("/a.wav", 44100.0);
    p.register_media_source("/a.wav", 44100.0);
    p.register_media_source("/b.wav", 48000.0);
    p.register_media_source("/a.wav", 96000.0);
    assert_eq!(p.graph().history_mark(), mark, "view state, not an edit");
    assert_eq!(p.media_source_rate("/a.wav"), 96000.0);
    let reg = p.view_property(key::MEDIA_SOURCES).to_string();
    assert_eq!(
        reg,
        r#"[{"file":"/a.wav","sampleRate":96000.0},{"file":"/b.wav","sampleRate":48000.0}]"#
    );
    let c = p.add_clip(
        t,
        &ClipInput {
            length: 10,
            source_rate: 22050.0,
            gain: 1.0,
            ..ClipInput::default()
        },
        "/c.wav",
    );
    assert_eq!(p.clip_source_file(c), "/c.wav");
    assert_eq!(
        p.media_source_rate("/c.wav"),
        22050.0,
        "adding a clip records its source rate"
    );
}

#[test]
fn rolling_a_boundary_keeps_the_audio_in_place() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let l = clip(&mut p, t, 0, 1000);
    let r = p.add_clip(
        t,
        &ClipInput {
            start: 1000,
            offset: 50,
            length: 1000,
            gain: 1.0,
            ..ClipInput::default()
        },
        "",
    );
    p.roll_clip_boundary(l, r, 1200);
    assert_eq!(
        (window(&p, l).2, window(&p, r)),
        (1200, (1200, 250, 800, 0, 0))
    );
    p.roll_clip_boundary(l, r, 5000);
    assert_eq!(
        window(&p, l).2,
        1200,
        "a boundary outside the pair is refused"
    );
}

#[test]
fn a_follow_tempo_clip_moved_onto_a_ramp_is_restretched_in_the_same_step() {
    let mut p = Project::new();
    let root = p.root();
    let ramp = schema::tempo_points_to_value(&[
        zonus_model::timeline::TempoPoint {
            beat: 0.0,
            bpm: 120.0,
            ramp: true,
        },
        zonus_model::timeline::TempoPoint {
            beat: 16.0,
            bpm: 120.0,
            ramp: true,
        },
        zonus_model::timeline::TempoPoint {
            beat: 32.0,
            bpm: 60.0,
            ramp: true,
        },
    ]);
    p.graph_mut().set(root, key::TEMPO_POINTS, ramp);
    let t = p.add_track("T", Uuid::nil());
    let c = clip(&mut p, t, 0, 96000); // 2 s = 4 beats at 120
    p.graph_mut().set(c, key::FOLLOW_TEMPO, true);
    p.graph_mut().set(c, key::FOLLOW_BEATS, 4.0);
    let mark = p.graph().history_mark();
    let at = 48000 * 10; // 10 s: beat 20, inside the slowing ramp
    p.move_clip(c, at);
    let ratio = p
        .graph()
        .get_box(c)
        .unwrap()
        .get(key::STRETCH_RATIO)
        .to_double();
    let m = p.tempo_map();
    let want = (m.beat_to_time(m.time_to_beat(10.0) + 4.0) - 10.0) / 2.0;
    println!("ratio {ratio}, independent {want}");
    assert!(
        (ratio - want).abs() < 1e-12,
        "four beats there take longer: ratio {ratio}, want {want}"
    );
    assert_eq!(
        p.graph().history_mark().depth,
        mark.depth + 1,
        "the move and the re-stretch are one step"
    );
}

/// Loop off clamps the window to what the clip can play (C++ `setClipLooped` -> the runtime
/// clip's `loopUnit`, the window limit less the offset), and a stretched clip plays its source
/// at its ratio: twice as slow, twice as long a window before it runs out.
#[test]
fn loop_off_clamps_a_stretched_clip_to_its_stretched_source() {
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    let t = p.add_track("T", Uuid::nil());
    let c = p.add_clip(
        t,
        &ClipInput {
            name: "c".into(),
            start: 0,
            length: 1000,
            gain: 1.0,
            ..ClipInput::default()
        },
        "m.wav",
    );
    p.note_media_length(
        &p.graph().get_box(c).unwrap().get(key::MEDIA).to_text(),
        Some(1000),
    );
    p.set_clip_stretch_ratio(c, 2.0);
    p.set_clip_looped(c, true);
    let tc = p.time_conv();
    boxtime::set_length(p.graph_mut(), c, 3000, &tc);
    p.set_clip_looped(c, false);
    let len = window(&p, c).2;
    assert_eq!(len, 2000, "the source, at twice its length: {len}");
}

/// A clip following the tempo across a tempo change inside it ends at its generated END marker:
/// a marker AT the media's end is the end, not a point past it to drop. (Dropped, the tail after
/// the interior marker ran on at the box ratio: 120000 for a clip that plays 144000, and a loop
/// switched off then cut it short.) C++ `warpScheduleFor` drops markers at or past the end; a
/// marker a sample or two past it (rounding) is still dropped.
#[test]
fn a_follow_tempo_clip_with_a_tempo_change_inside_plays_to_its_end_marker() {
    use zonus_model::timeline::TempoPoint;
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    p.set_tempo(120.0);
    let t = p.add_track("T", Uuid::nil());
    let c = p.add_clip(
        t,
        &ClipInput {
            name: "c".into(),
            start: 0,
            length: 96000,
            gain: 1.0,
            ..ClipInput::default()
        },
        "m.wav",
    );
    let media = p.graph().get_box(c).unwrap().get(key::MEDIA).to_text();
    p.note_media_length(&media, Some(96000));
    p.set_clip_follow_tempo(c, true).expect("follows");
    // Half speed from beat 2, halfway through: the first half keeps 48000, the second doubles.
    p.set_tempo_points(vec![
        TempoPoint {
            beat: 0.0,
            bpm: 120.0,
            ramp: false,
        },
        TempoPoint {
            beat: 2.0,
            bpm: 60.0,
            ramp: false,
        },
    ]);
    let got = (window(&p, c).2, p.played_media_length_of(c));
    assert_eq!(got, (144000, 144000), "the box and what it plays");
}

/// The person's loop (2026-10-27, Rust only): switched on, a clip's loop repeats its window as it
/// is then (`loopStartSec`, `loopUnitSec`), not the source from its head to its end; a split half
/// and a trimmed front keep the same part and play it from the same point of it; switched off, the
/// part is forgotten. One undo step each.
#[test]
fn a_loop_repeats_the_window_it_was_switched_on_over() {
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    let t = p.add_track("T", Uuid::nil());
    let c = p.add_clip(
        t,
        &ClipInput {
            name: "c".into(),
            start: 0,
            length: 10_000,
            gain: 1.0,
            ..ClipInput::default()
        },
        "m.wav",
    );
    let media = p.graph().get_box(c).unwrap().get(key::MEDIA).to_text();
    p.note_media_length(&media, Some(10_000));
    // A part of the file shown: from 1000, 3000 long.
    p.trim_clip(c, 0, 1000, 3000);
    p.graph_mut().clear_history();
    let region = |p: &Project, id| {
        let tc = p.time_conv();
        boxtime::loop_region(p.graph().get_box(id).unwrap(), &tc)
    };
    let cycle = |p: &Project, id| p.clip_loop_cycle(id).map(|c| (c.head, c.unit, c.phase));

    p.set_clip_looped(c, true);
    println!("on: region {:?}, cycle {:?}", region(&p, c), cycle(&p, c));
    assert_eq!(region(&p, c), Some((1000, 3000)), "the window as it was");
    assert_eq!(cycle(&p, c), Some((1000, 3000, 0)));
    p.undo();
    assert_eq!(
        (flag(&p, c, key::LOOP_ENABLED), region(&p, c)),
        (false, None),
        "one step"
    );
    p.redo();

    // Three repeats, then split 4000 in: the right half plays on 1000 into the part.
    p.trim_clip(c, 0, 1000, 9000);
    let right = p.split_clip(c, 4000);
    println!(
        "split: left {:?}, right {:?} at {:?}",
        cycle(&p, c),
        cycle(&p, right),
        window(&p, right)
    );
    assert_eq!(
        region(&p, right),
        Some((1000, 3000)),
        "the half keeps the part"
    );
    assert_eq!(
        window(&p, right).1,
        2000,
        "its head inside the part, 1000 in"
    );
    assert_eq!(cycle(&p, right), Some((1000, 3000, 1000)));

    // The front trimmed 500 earlier: the head 500 before the part's end, the same sound there.
    p.trim_clip(c, 0, 500, 4500);
    println!("front trimmed: {:?}", cycle(&p, c));
    assert_eq!(window(&p, c).1, 3500);
    assert_eq!(cycle(&p, c), Some((1000, 3000, 2500)));

    p.set_clip_looped(c, false);
    assert_eq!(region(&p, c), None, "off: the part forgotten");
    assert_eq!(cycle(&p, c), None);
    // On again: the window now.
    p.set_clip_looped(c, true);
    let (_, off, len, ..) = window(&p, c);
    assert_eq!(region(&p, c), Some((off, len)));
}
