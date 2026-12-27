//! What a following comp and take SOUND like and how long the engine's own build makes them (TS-3,
//! the engine half of `tests/Tests_FollowTempoTakes.cpp`): the model's windows are checked in
//! `zonus-model/tests/follow_tempo_takes.rs`; here the project is built into engine tracks at final
//! quality, as an export builds it, and the comp is played. The render against the C++ app is the
//! oracle's (`rs/tools/oracle`, `follow_render`).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use zonus_box::Uuid;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::stretch_cache::StretchCache;
use zonus_engine::track::Track;
use zonus_model::project::{ClipInput, Project};
use zonus_wav::{SampleFormat, WavSpec};

use crate::stretch_fixture::{SR, build};

/// Gated bursts, not a steady tone: time-stretching preserves pitch, so a steady sine comes back as
/// the same sine and a difference measurement reads zero however well the stretch worked. What has
/// to move is a FEATURE in time, so the audio is on and off every 12000 samples (C++ `bursts`).
fn bursts(name: &str, samples: usize) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zonus-follow-bursts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}-{samples}.wav"));
    let ch: Vec<f32> = (0..samples)
        .map(|i| {
            if (i / 12000) % 2 == 1 {
                0.0
            } else {
                (0.5 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / SR).sin()) as f32
            }
        })
        .collect();
    let spec = WavSpec {
        channels: 1,
        sample_rate: SR as u32,
        format: SampleFormat::Float32,
    };
    zonus_wav::write_file(&path, spec, None, &[&ch]).unwrap();
    path
}

fn clip(p: &mut Project, t: Uuid, name: &str, start: i64, len: usize) -> Uuid {
    p.add_clip(
        t,
        &ClipInput {
            name: name.into(),
            start,
            length: len as i64,
            source_rate: SR,
            media: bursts(name, len).to_string_lossy().into_owned(),
            ..ClipInput::default()
        },
        "",
    )
}

fn fresh() -> (Project, Uuid, Rc<RefCell<StretchCache>>) {
    let mut p = Project::new();
    p.set_sample_rate(SR);
    p.set_tempo(120.0);
    let t = p.add_track("A", Uuid::nil());
    (p, t, Rc::new(RefCell::new(StretchCache::default())))
}

fn track_of(tracks: &mut [Track], t: Uuid) -> &mut Track {
    tracks.iter_mut().find(|x| x.box_id() == t).unwrap()
}

/// C++ "the reported comp sequence" (`Tests_FollowTempoTakes.cpp:470`): warp markers on the takes
/// between three tempo points, then the middle point sped up -- and the comp has to SOUND different,
/// which is what the report said it did not.
#[test]
fn a_following_comp_sounds_different_when_a_tempo_point_moves() {
    let (mut p, t, cache) = fresh();
    let c1 = clip(&mut p, t, "a", 0, 192000);
    let c2 = clip(&mut p, t, "b", 192000, 192000);
    build(&mut p, &cache, true); // the runtime reports the media lengths
    let cg = p.clips_to_comp(&[c1, c2]);
    let takes = p.take_ids(cg);
    assert_eq!(takes.len(), 2, "a comp of two takes");
    p.set_comp_follow_tempo(cg, true).expect("follow tempo on");
    p.add_tempo_point(4.0, 120.0, true);
    p.add_tempo_point(8.0, 120.0, true);
    p.add_tempo_point(12.0, 120.0, true);
    build(&mut p, &cache, true);
    for id in &takes {
        let w = p.take_window(*id, 0).unwrap();
        assert!(
            p.add_warp_marker(*id, w.offset + w.length / 2) >= 0,
            "a warp marker on a take"
        );
    }

    let play = |p: &mut Project| {
        let mut tracks = build(p, &cache, true);
        let comp = &mut track_of(&mut tracks, t).comp_groups_mut()[0];
        let mut out = AudioBuffer::new(2, 8192);
        out.clear();
        comp.render_into(&mut out, 120000, 8192, None);
        out.channel(0).to_vec()
    };
    let before = play(&mut p);
    p.set_tempo_point_bpm(2, 180.0);
    let after = play(&mut p);

    let energy: f64 = before.iter().map(|v| v.abs() as f64).sum();
    let peak = before
        .iter()
        .zip(&after)
        .map(|(a, b)| (a - b).abs() as f64)
        .fold(0.0, f64::max);
    println!("energy before {energy:.1}, peak difference {peak:.4}");
    assert!(
        energy > 1.0,
        "there was audio there to begin with ({energy:.1})"
    );
    assert!(
        peak > 0.01,
        "AND THE COMP ACTUALLY SOUNDS DIFFERENT (peak diff {peak:.4})"
    );
}

/// C++ "a TRIMMED take keeps its length across a tempo change", the render path
/// (`Tests_FollowTempoTakes.cpp:377`): at final quality the take's window limit is whatever Rubber
/// Band produced, near but not equal to media x ratio, and a build that assumed they were equal would
/// lose the difference into the take's length and add to it at every pass.
#[test]
fn a_trimmed_take_keeps_its_length_across_fourteen_tempo_changes_on_the_render_path() {
    let (mut p, t, cache) = fresh();
    // Explicitly the RENDER path (real time is the default): said out loud, as C++ does, so a
    // default that moves again cannot change what this tests.
    p.set_follow_tempo_realtime(false);
    let c1 = clip(&mut p, t, "a", 0, 96000);
    build(&mut p, &cache, true);
    let cg = p.clips_to_comp(&[c1]);
    let take = p.take_ids(cg)[0];
    p.set_take_edit(take, 0, 8000, 12000);
    p.set_comp_follow_tempo(cg, true).expect("follow tempo on");
    let vis0 = p.take_window(take, 0).unwrap().length;
    assert!(
        (vis0 - (96000 - 8000 - 12000)).abs() < 200,
        "it plays what is left ({vis0})"
    );

    // BENT first: the two measures part company only on a take somebody has warped.
    let wm = p.add_warp_marker_at_output(take, 8000 + vis0 / 3);
    assert!(wm >= 0, "a warp marker on it");
    let dst = p.warp_markers(take)[wm as usize].dst;
    p.move_warp_marker(take, wm, dst + 9000);
    assert!(p.is_clip_warped(take), "dragged, so the take is genuinely bent");
    let bent = p.take_window(take, 0).unwrap().length;
    assert!(
        (bent - vis0).abs() < 400,
        "bending it does not change how long it is ({bent} vs {vis0})"
    );

    // Fourteen changes, not one: each pass re-derives the window from the trims it wrote last time,
    // so what the arithmetic loses is kept and added to.
    let (mut worst, mut worst_limit) = (0i64, i64::MAX);
    for bpm in [90.0, 144.0, 75.0, 200.0, 60.0, 110.0, 120.0].repeat(2) {
        p.set_tempo(bpm);
        let mut tracks = build(&mut p, &cache, true);
        let comp = &track_of(&mut tracks, t).comp_groups()[0];
        let c = &comp.lane(0)[0];
        assert!(!c.is_realtime_stretched(), "rendering now, not streaming");
        let want = (vis0 as f64 * 120.0 / bpm).round() as i64;
        let got = c.length_samples();
        // Without running off the end of what the stretch actually produced.
        let room = c.window_limit() - (c.source_offset() + got);
        println!("{bpm:>5} BPM: built {got}, wanted {want}, room left in the render {room}");
        worst = worst.max((got - want).abs());
        worst_limit = worst_limit.min(room);
    }
    println!("worst {worst} samples off, least room {worst_limit}");
    assert!(
        worst < 2000,
        "fourteen changes on the render path (worst {worst} samples off)"
    );
    assert!(
        worst_limit >= 0,
        "the take never runs past what the stretch produced (least room {worst_limit})"
    );
}
