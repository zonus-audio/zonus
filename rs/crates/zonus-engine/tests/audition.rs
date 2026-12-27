//! Auditions: a file straight from disk (C++ `startPreviewFile`), and a take lane's solo (C++
//! `CompGroup::toggleLaneSolo`) -- transient, heard at once, kept across a rebuild.

use zonus_box::Uuid;
use zonus_model::schema::key;
use zonus_model::timeline::CompSegment;

use crate::devices_fixture;
use devices_fixture::*;

/// The last sample played over the next `blocks`.
fn last(rig: &mut LiveRig, blocks: usize) -> f32 {
    let out = rig.play(blocks);
    out[out.len() - 1]
}

#[test]
fn a_file_previewed_streams_at_once_and_a_missing_one_says_so() {
    let mut rig = live_rig(FakeFactory::default());
    let wav = dc_wav("preview", 0.5);
    rig.handle.preview_file(&wav).expect("plays");
    // The first windows arrive from the read-ahead's thread: a miss is silence, never a block.
    let mut heard = 0.0;
    for _ in 0..200 {
        heard = last(&mut rig, 1);
        if heard > 0.4 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!((heard - 0.5).abs() < 1e-3, "the file's level: {heard}");
    assert!(rig.handle.preview_state().is_playing());
    let e = rig
        .handle
        .preview_file(std::path::Path::new("/no/such/file.wav"))
        .unwrap_err();
    assert!(e.contains("cannot be played"), "{e}");
}

/// The audio thread takes a source a block later: a seek or a stop before that is about it.
#[test]
fn a_seek_and_a_stop_hold_before_the_audio_thread_has_the_source() {
    let mut rig = live_rig(FakeFactory::default());
    let wav = dc_wav("preview-early", 0.5);
    let state = rig.handle.preview_state().clone();
    let block = BLOCK as i64;

    rig.handle.preview_file(&wav).expect("plays");
    assert!(state.is_playing() && state.length() > 4 * block);
    state.seek(2 * block);
    rig.play(1);
    assert_eq!(state.position(), 3 * block, "a block on from the seek");

    rig.handle.preview_file(&wav).expect("plays");
    assert_eq!(state.position(), 0, "the new one's, from its start");
    state.stop();
    rig.play(1);
    assert!(!state.is_playing() && state.position() == 0, "stopped");
}

#[test]
fn a_take_lanes_solo_is_heard_at_once_and_survives_a_rebuild() {
    let mut p = zonus_model::project::Project::new();
    p.set_sample_rate(SR);
    let t = p.add_track("T", Uuid::nil());
    let len = (LEN / 2) as i64;
    let cg = p.add_comp_group(t, 0, len);
    for (lane, level) in [(0, 0.5), (1, 0.25)] {
        let wav = dc_wav(&format!("solo-{lane}"), level);
        let path = wav.to_string_lossy().into_owned();
        let take = p.add_take(cg, &path, 0, len, "take", lane);
        p.graph_mut().set(take, key::MEDIA, path.as_str());
    }
    p.set_comp_segments(
        cg,
        &[CompSegment {
            from: 0,
            to: len,
            lane: 0,
        }],
    );
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    assert!(
        (last(&mut rig, 2) - 0.5).abs() < 1e-3,
        "the comp plays lane 0"
    );

    assert_eq!(rig.handle.toggle_lane_solo(cg, 1), Ok(true));
    assert!(rig.handle.is_lane_soloed(cg, 1) && rig.handle.any_lane_soloed(cg));
    assert!(
        (last(&mut rig, 2) - 0.25).abs() < 1e-3,
        "lane 1 soloed: its level"
    );

    rig.handle.rebuild(&mut p).unwrap();
    assert!(
        (last(&mut rig, 2) - 0.25).abs() < 1e-3,
        "and still after a rebuild"
    );

    assert_eq!(rig.handle.toggle_lane_solo(cg, 1), Ok(false));
    assert!(!rig.handle.any_lane_soloed(cg));
    assert!(
        (last(&mut rig, 2) - 0.5).abs() < 1e-3,
        "unsoloed: the comp again"
    );
    assert_eq!(rig.handle.toggle_lane_solo(cg, 64), Ok(false), "no lane 64");
}

/// A two-take comp (lane 0 at 0.5, lane 1 at 0.25), the map on lane 0, playing; and its takes.
fn comp_rig(name: &str) -> (LiveRig, zonus_model::project::Project, Uuid, Vec<Uuid>) {
    let mut p = zonus_model::project::Project::new();
    p.set_sample_rate(SR);
    let t = p.add_track("T", Uuid::nil());
    let len = (LEN / 2) as i64;
    let cg = p.add_comp_group(t, 0, len);
    for (lane, level) in [(0, 0.5), (1, 0.25)] {
        let wav = dc_wav(&format!("{name}-{lane}"), level);
        let path = wav.to_string_lossy().into_owned();
        let take = p.add_take(cg, &path, 0, len, "take", lane);
        p.graph_mut().set(take, key::MEDIA, path.as_str());
    }
    p.set_comp_segments(
        cg,
        &[CompSegment {
            from: 0,
            to: len,
            lane: 0,
        }],
    );
    let takes = p.take_ids(cg);
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    (rig, p, cg, takes)
}

/// A gain heard while it is dragged (C++ `ArrangementView` writing the runtime clip's or the comp
/// result's gain): at once, without the box, and the next rebuild plays the box again -- a clip, a
/// take, a comp's result; nothing allocated on the audio thread for it.
#[test]
fn a_clips_a_takes_and_a_comps_gain_are_heard_while_dragged() {
    use zonus_engine::rt_guard::thread_violations;
    let (mut p, t) = project("gain-live");
    let clip = p.clip_ids(t)[0];
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    assert!(
        (last(&mut rig, 2) - 0.5).abs() < 1e-3,
        "the clip at its own gain"
    );
    assert!(rig.handle.set_clip_gain_live(clip, Some(0.5)));
    let before = thread_violations();
    let heard = last(&mut rig, 2);
    assert_eq!(
        thread_violations() - before,
        0,
        "the audio thread allocated"
    );
    assert!((heard - 0.25).abs() < 1e-3, "dragged to half: {heard}");
    let gain = p.graph().get_box(clip).unwrap().get(key::GAIN).to_double();
    assert_eq!(gain, 1.0, "the box keeps its own");
    rig.handle.rebuild(&mut p).unwrap();
    assert!(
        (last(&mut rig, 2) - 0.5).abs() < 1e-3,
        "the next build plays the box again"
    );
    assert!(
        !rig.handle.set_clip_gain_live(Uuid::nil(), Some(0.5)),
        "nothing plays there"
    );

    let (mut rig, mut p, cg, takes) = comp_rig("gain-live-comp");
    assert!((last(&mut rig, 2) - 0.5).abs() < 1e-3, "lane 0");
    assert!(rig.handle.set_clip_gain_live(cg, Some(0.5)));
    assert!(
        (last(&mut rig, 2) - 0.25).abs() < 1e-3,
        "the comp's result at half"
    );
    rig.handle.rebuild(&mut p).unwrap();
    assert!(rig.handle.set_clip_gain_live(takes[0], Some(0.25)));
    assert!(
        (last(&mut rig, 2) - 0.125).abs() < 1e-3,
        "the playing take at a quarter"
    );
}

/// Collapsing a comp's folder clears its auditions (C++ `toggleCompExpanded`).
#[test]
fn clearing_a_comps_lane_solos_plays_the_comp_again() {
    let (mut rig, _p, cg, _) = comp_rig("solo-clear");
    rig.handle.toggle_lane_solo(cg, 1).unwrap();
    rig.handle.toggle_lane_solo(cg, 0).unwrap();
    assert_eq!(rig.handle.soloed_lanes(cg), [0, 1], "for the rows' S");
    rig.handle.toggle_lane_solo(cg, 0).unwrap();
    assert!((last(&mut rig, 2) - 0.25).abs() < 1e-3, "lane 1 soloed");
    rig.handle.clear_lane_solos(cg).unwrap();
    assert!(!rig.handle.any_lane_soloed(cg));
    assert!((last(&mut rig, 2) - 0.5).abs() < 1e-3, "the comp again");
    rig.handle.clear_lane_solos(cg).unwrap();
}
