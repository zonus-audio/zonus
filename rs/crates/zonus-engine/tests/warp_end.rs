//! A bent clip's end, streamed (C++ `warpScheduleFor`'s end slopes): the real-time stretch plays
//! the whole media in media x ratio, as the offline render and the model's
//! `played_media_length_of` do -- the tail after the last marker is sped up or slowed down to
//! land there. The runtime used to build the schedule with no media length (as C++'s reconcile
//! did, `clipMediaLength` finding no clip off its track), and then the tail ran on at the ratio and
//! a bent clip played longer or shorter streamed than rendered.

use zonus_engine::clip_audio::runtime_clip;
use zonus_engine::runtime_clips::MediaCache;
use zonus_model::schema::key;

use crate::stretch_fixture::*;

#[test]
fn a_bent_clip_streamed_ends_where_its_render_ends() {
    let (mut p, _, clip) = project("warp-end");
    let media = p.graph().get_box(clip).unwrap().get(key::MEDIA).to_text();
    p.note_media_length(&media, Some(LEN as i64));
    // A marker at a quarter of the media, dragged later: the head slows, the tail must catch up.
    let i = p.add_warp_marker(clip, LEN as i64 / 4);
    assert!(i >= 0, "a marker");
    let at = p.warp_source_to_output(clip, LEN as i64 / 4);
    p.move_warp_marker(clip, i, at + (SR as i64) / 4);
    let c = runtime_clip(&mut p, clip, &opts(false), &mut MediaCache::default())
        .expect("a runtime clip");
    assert!(c.is_realtime_stretched(), "a warp streams");
    let got = (c.window_limit(), p.played_media_length_of(clip));
    assert_eq!(
        got,
        (OUT as i64, OUT as i64),
        "streamed and measured, both media x ratio ({OUT})"
    );
}

/// A clip following the tempo across a tempo change inside it, streamed with its media length
/// known: it plays to its generated END marker (the first half kept, the second doubled), not to
/// media x ratio -- the C++ follow-tempo test lane E saw fail once the end anchored.
#[test]
fn a_follow_tempo_clip_streamed_plays_to_its_end_marker() {
    use zonus_model::timeline::TempoPoint;
    let (mut p, _, clip) = project("warp-end-follow");
    p.set_clip_stretch_ratio(clip, 1.0);
    p.set_tempo(120.0);
    let media = p.graph().get_box(clip).unwrap().get(key::MEDIA).to_text();
    p.note_media_length(&media, Some(LEN as i64));
    p.set_clip_follow_tempo(clip, true).expect("follows");
    let at = |beat, bpm| TempoPoint {
        beat,
        bpm,
        ramp: false,
    };
    p.set_tempo_points(vec![at(0.0, 120.0), at(2.0, 60.0)]);
    let c = runtime_clip(&mut p, clip, &opts(false), &mut MediaCache::default()).expect("a clip");
    let want = (LEN / 2 + LEN) as i64;
    let got = (
        c.is_realtime_stretched(),
        c.window_limit(),
        p.played_media_length_of(clip),
    );
    assert_eq!(
        got,
        (true, want, want),
        "streamed, measured: the first half kept, the second doubled"
    );
}
