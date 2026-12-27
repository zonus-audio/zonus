//! The "[tempo map]" block of `tests/Tests_Tempo.cpp`: the ramped beat↔time math.

use zonus_model::tempo_map::TempoMap;
use zonus_model::timeline::TempoPoint;

fn tp(beat: f64, bpm: f64) -> TempoPoint {
    TempoPoint {
        beat,
        bpm,
        ramp: true,
    }
}

fn close(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() < eps
}

#[test]
fn constant_tempo() {
    let m = TempoMap::new(vec![tp(0.0, 120.0)]);
    assert!(
        close(m.beat_to_time(4.0), 2.0, 1e-6),
        "4 beats = 2 s at 120"
    );
    assert!(close(m.time_to_beat(2.0), 4.0, 1e-6));
    assert!(close(m.tempo_at(100.0), 120.0, 1e-6));
    assert!(
        close(TempoMap::new(vec![]).beat_to_time(2.0), 1.0, 1e-6),
        "empty falls back to 120"
    );
    assert!(close(
        TempoMap::new(vec![tp(0.0, 120.0), tp(8.0, 120.0)]).beat_to_time(4.0),
        2.0,
        1e-6
    ));
}

#[test]
fn linear_ramp_is_the_log_form_and_round_trips() {
    let m = TempoMap::new(vec![tp(0.0, 120.0), tp(8.0, 240.0)]);
    assert!(
        close(m.tempo_at(4.0), 180.0, 1e-6),
        "tempo is linear in beats"
    );
    assert!(
        close(m.beat_to_time(8.0), 4.0 * 2f64.ln(), 1e-4),
        "{}",
        m.beat_to_time(8.0)
    );
    assert!(close(m.beat_to_time(4.0), 4.0 * 1.5f64.ln(), 1e-4));
    for b in [0.5, 2.0, 4.0, 6.5, 8.0, 12.0] {
        let back = m.time_to_beat(m.beat_to_time(b));
        assert!(close(back, b, 1e-6), "round trip at {b}: {back}");
    }
}

#[test]
fn first_point_after_zero_and_monotonic() {
    let m = TempoMap::new(vec![tp(4.0, 120.0), tp(8.0, 60.0)]);
    assert!(close(m.beat_to_time(0.0), 0.0, 1e-9));
    assert!(close(m.beat_to_time(4.0), 2.0, 1e-6));
    assert!(m.beat_to_time(8.0) > m.beat_to_time(4.0));
    let m = TempoMap::new(vec![tp(0.0, 90.0), tp(16.0, 140.0), tp(32.0, 100.0)]);
    let times: Vec<f64> = (0..=160)
        .map(|i| m.beat_to_time(f64::from(i) * 0.25))
        .collect();
    assert!(
        times.windows(2).all(|w| w[1] > w[0]),
        "strictly increasing across segments"
    );
}

#[test]
fn a_jump_holds_then_jumps_at_the_point() {
    let m = TempoMap::new(vec![
        tp(0.0, 120.0),
        TempoPoint {
            beat: 8.0,
            bpm: 240.0,
            ramp: false,
        },
    ]);
    assert!(close(m.tempo_at(4.0), 120.0, 1e-6) && close(m.tempo_at(8.0), 240.0, 1e-6));
    assert!(close(m.beat_to_time(8.0), 4.0, 1e-6), "held at 120");
    assert!(close(m.beat_to_time(10.0), 4.5, 1e-6), "then 240");
    for b in [1.0, 4.0, 7.5, 8.0, 10.0] {
        assert!(
            close(m.time_to_beat(m.beat_to_time(b)), b, 1e-6),
            "round trip at {b}"
        );
    }
}

#[test]
fn a_ramp_can_end_with_a_jump_at_the_same_shifted_beat() {
    let m = TempoMap::new(vec![
        tp(0.0, 120.0),
        tp(0.2, 180.0),
        TempoPoint {
            beat: 0.2,
            bpm: 90.0,
            ramp: false,
        },
        tp(1.0, 120.0),
    ])
    .with_beat_offset(1.0);
    assert!(close(m.tempo_at(1.1), 150.0, 1e-6));
    assert!(close(
        m.tempo_at(m.grid_beat_for_point_beat(0.2)),
        90.0,
        1e-6
    ));
    for beat in [1.1, 1.2, 1.3] {
        assert!(close(m.time_to_beat(m.beat_to_time(beat)), beat, 1e-6));
    }
}

#[test]
fn the_grid_offset_slides_the_correspondence_and_nothing_else() {
    let m = TempoMap::new(vec![tp(0.0, 120.0)]).with_beat_offset(1.0);
    assert!(
        close(m.time_to_beat(0.0), 1.0, 1e-12),
        "time 0 is grid beat 1"
    );
    assert!(
        close(m.beat_to_time(m.time_to_beat(3.3)), 3.3, 1e-12),
        "exact inverses"
    );
    assert_eq!(m.points()[0].beat, 0.0, "the points are unchanged");
    assert_eq!(m.grid_beat_for_point_beat(2.0), 3.0);
}
