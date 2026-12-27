//! The transport (`Tests_Recording`'s transport sections, `Tests_Routing`'s timing, the playhead
//! steps of `Tests_Tempo`).

use zonus_engine::transport::{PostStop, State, Transport};
use zonus_model::meter_map::MeterMap;
use zonus_model::tempo_map::TempoMap;
use zonus_model::timeline::{MeterPoint, TempoPoint, TimeSignature};

fn stop_from(mode: PostStop, start: i64, stop_at: i64) -> i64 {
    let t = Transport::new();
    t.set_post_stop(mode);
    t.set_position(start);
    t.play();
    t.set_position(stop_at);
    t.stop();
    t.position()
}

#[test]
fn post_stop_moves_the_playhead_as_asked() {
    assert_eq!(stop_from(PostStop::ReturnToStart, 1000, 5000), 1000);
    assert_eq!(stop_from(PostStop::Stay, 1000, 5000), 5000);
    assert_eq!(stop_from(PostStop::ReturnToOrigin, 1000, 5000), 0);
    let t = Transport::new();
    t.set_post_stop(PostStop::ReturnToStart);
    t.set_position(7000);
    t.stop();
    assert_eq!(
        t.position(),
        7000,
        "a redundant stop leaves the playhead put"
    );
}

#[test]
fn pause_keeps_the_first_anchor_and_freezes_the_playhead() {
    let t = Transport::new();
    t.set_post_stop(PostStop::ReturnToStart);
    t.set_position(2000);
    t.play();
    assert!(t.is_playing() && !t.is_paused());
    t.set_position(6000);
    t.pause();
    assert!(t.is_paused() && !t.is_playing());
    t.advance(512);
    assert_eq!(t.position(), 6000, "frozen while paused");
    t.play();
    assert!(t.is_playing() && t.position() == 6000);
    t.set_position(9000);
    t.stop();
    assert_eq!(t.position(), 2000);

    let t2 = Transport::new();
    t2.set_position(100);
    t2.toggle_play_pause();
    assert_eq!(t2.state(), State::Playing);
    t2.toggle_play_pause();
    assert_eq!(t2.state(), State::Paused);
    t2.toggle_play_pause();
    assert_eq!(t2.state(), State::Playing);
    t2.record();
    t2.toggle_play_pause();
    assert_eq!(t2.state(), State::Stopped, "recording toggles to stopped");
}

#[test]
fn a_click_while_paused_re_anchors_and_one_while_stopped_does_not() {
    let t = Transport::new();
    t.set_post_stop(PostStop::ReturnToStart);
    t.set_position(2000);
    t.play();
    t.set_position(6000);
    assert_eq!(t.play_start(), 2000);
    t.pause();
    t.set_position(8000);
    assert_eq!(t.play_start(), 8000);
    t.play();
    t.set_position(12000);
    t.stop();
    assert_eq!(t.position(), 8000);
    let t2 = Transport::new();
    t2.set_position(5000);
    assert_eq!(t2.play_start(), 0);
}

#[test]
fn the_loop_wraps_the_playhead() {
    let t = Transport::new();
    t.set_loop(1000, 2000);
    t.set_loop_enabled(true);
    assert!(t.is_looping());
    t.set_position(1900);
    t.play();
    t.advance(250);
    assert_eq!(t.position(), 1150);
    t.set_loop(2000, 1000);
    assert!(!t.is_looping(), "an inverted region is no loop");
}

#[test]
fn timing_follows_the_tempo_and_meter_maps() {
    let sr = 48000.0;
    let t = Transport::new();
    t.prepare(sr);
    let tp = |beat, bpm| TempoPoint {
        beat,
        bpm,
        ramp: false,
    };
    let generation = t.tempo_map_generation();
    t.set_tempo_map(TempoMap::new(vec![tp(0.0, 120.0), tp(8.0, 60.0)]));
    assert_eq!(t.tempo_map_generation(), generation + 1);
    t.set_tempo_map(TempoMap::new(vec![tp(0.0, 120.0), tp(8.0, 60.0)]));
    assert_eq!(
        t.tempo_map_generation(),
        generation + 1,
        "an unmoved map keeps every cache"
    );
    assert!(
        (t.tempo() - 120.0).abs() < 0.01,
        "the nominal tempo is beat 0's"
    );
    let past = (sr * 5.0) as i64;
    assert!((t.tempo_at_samples(past) - 60.0).abs() < 0.01);
    let timing = t.timing_at(past, 0, 0);
    assert!((timing.bpm - 60.0).abs() < 0.01 && (timing.ppq - 9.0).abs() < 0.01);

    let sig = |numerator, denominator| TimeSignature {
        numerator,
        denominator,
    };
    t.set_meter_map(MeterMap::new(vec![
        MeterPoint {
            bar: 0,
            sig: sig(4, 4),
        },
        MeterPoint {
            bar: 2,
            sig: sig(6, 8),
        },
    ]));
    assert_eq!(t.timing_at(0, 0, 0).sig, sig(4, 4));
    assert_eq!(t.timing_at(past, 0, 0).sig, sig(6, 8));
    assert!((t.beats_to_seconds(8.0) - 4.0).abs() < 1e-9);
}
