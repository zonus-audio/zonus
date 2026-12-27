//! The "[meter map]" and "[meter map model]" blocks of `tests/Tests_Tempo.cpp`. (`barStepBeat` is
//! transport navigation and moves with the app core.)

use zonus_model::meter_map::MeterMap;
use zonus_model::project::Project;
use zonus_model::schema::key;
use zonus_model::timeline::{MeterPoint, TimeSignature};

fn sig(n: i32, d: i32) -> TimeSignature {
    TimeSignature {
        numerator: n,
        denominator: d,
    }
}

fn mp(bar: i32, n: i32, d: i32) -> MeterPoint {
    MeterPoint {
        bar,
        sig: sig(n, d),
    }
}

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-9
}

#[test]
fn simple_and_compound_felt_beats() {
    let (s44, s34, s68, s22, s38, s98) = (
        sig(4, 4),
        sig(3, 4),
        sig(6, 8),
        sig(2, 2),
        sig(3, 8),
        sig(9, 8),
    );
    assert!(
        !s44.is_compound()
            && s44.beats_per_bar() == 4
            && approx(s44.bar_length_in_beats(), 4.0)
            && approx(s44.beat_length_in_beats(), 1.0)
    );
    assert!(
        !s34.is_compound() && s34.beats_per_bar() == 3 && approx(s34.bar_length_in_beats(), 3.0)
    );
    assert!(
        s68.is_compound()
            && s68.beats_per_bar() == 2
            && approx(s68.bar_length_in_beats(), 3.0)
            && approx(s68.beat_length_in_beats(), 1.5)
    );
    assert!(
        !s22.is_compound() && s22.beats_per_bar() == 2 && approx(s22.beat_length_in_beats(), 2.0)
    );
    assert!(
        !s38.is_compound() && s38.beats_per_bar() == 3,
        "3/8 is simple"
    );
    assert!(s98.is_compound() && s98.beats_per_bar() == 3);
}

#[test]
fn the_default_map_is_four_four() {
    let m = MeterMap::default();
    assert!(
        approx(m.bar_start_beat(0), 0.0)
            && approx(m.bar_start_beat(1), 4.0)
            && approx(m.bar_start_beat(2), 8.0)
    );
    assert!(m.bar_for_beat(4.0) == 1 && m.bar_for_beat(7.9) == 1 && m.bar_for_beat(8.0) == 2);
    let pos = m.position_at(5.5);
    assert!(
        pos.bar == 1 && pos.beat == 1 && approx(pos.phase, 0.5),
        "{pos:?}"
    );
    assert!(m.pulse_at_or_after(0.0).downbeat && approx(m.pulse_at_or_after(0.0).beat, 0.0));
    let p1 = m.pulse_at_or_after(0.5);
    assert!(!p1.downbeat && approx(p1.beat, 1.0));
    let p2 = m.pulse_at_or_after(3.5);
    assert!(
        p2.downbeat && approx(p2.beat, 4.0),
        "rolls over to the next bar's downbeat"
    );
}

#[test]
fn six_eight_pulses_in_dotted_quarters() {
    let m = MeterMap::new(vec![mp(0, 6, 8)]);
    let (d, f, r) = (
        m.pulse_at_or_after(0.0),
        m.pulse_at_or_after(0.1),
        m.pulse_at_or_after(1.6),
    );
    assert!(d.downbeat && approx(d.beat, 0.0));
    assert!(!f.downbeat && approx(f.beat, 1.5));
    assert!(r.downbeat && approx(r.beat, 3.0));
}

#[test]
fn nearest_grid_beat_is_the_one_grid() {
    let m = MeterMap::default();
    assert!(
        approx(m.nearest_grid_beat(4.0), 4.0)
            && approx(m.nearest_grid_beat(4.3), 4.0)
            && approx(m.nearest_grid_beat(4.8), 5.0)
    );
    let m68 = MeterMap::new(vec![mp(0, 6, 8)]);
    assert!(approx(m68.nearest_grid_beat(2.0), 1.5) && approx(m68.nearest_grid_beat(2.8), 3.0));
    assert!(approx(
        m.nearest_grid_beat(4.3),
        m.nearest_grid_beat_step(4.3, m.meter_at(4.3).beat_length_in_beats())
    ));
    assert!(
        approx(m.nearest_grid_beat_step(4.2, 0.5), 4.0)
            && approx(m.nearest_grid_beat_step(4.3, 0.5), 4.5)
    );
    assert!(
        approx(m.nearest_grid_beat_step(4.1, 0.25), 4.0)
            && approx(m.nearest_grid_beat_step(4.2, 0.25), 4.25)
    );
    assert!(approx(m.nearest_grid_beat_step(4.1, 1.0 / 3.0), 4.0));
    assert!(approx(
        m.nearest_grid_beat_step(4.2, 1.0 / 3.0),
        4.0 + 1.0 / 3.0
    ));
    assert!(
        approx(m.nearest_grid_beat_step(5.0, 0.0), 4.0)
            && approx(m.nearest_grid_beat_step(7.0, 0.0), 8.0),
        "bar lines"
    );
    assert!(
        approx(m.nearest_grid_beat_step(7.9, 0.5), 8.0),
        "clamps to the next bar line"
    );
    assert!(approx(m68.nearest_grid_beat_step(2.3, 0.5), 2.5));
}

#[test]
fn a_meter_change_lands_on_its_bar() {
    let m = MeterMap::new(vec![mp(0, 4, 4), mp(2, 3, 4)]);
    assert!(
        approx(m.bar_start_beat(2), 8.0)
            && approx(m.bar_start_beat(3), 11.0)
            && approx(m.bar_start_beat(4), 14.0)
    );
    assert!(m.meter_at(7.999).numerator == 4 && m.meter_at(8.0).numerator == 3);
    assert!(m.bar_for_beat(9.0) == 2 && m.bar_for_beat(11.0) == 3);
}

#[test]
fn points_are_normalised_with_the_first_of_a_repeated_bar_kept() {
    let m = MeterMap::new(vec![mp(3, 5, 4), mp(-2, 0, 0), mp(3, 7, 8)]);
    // Bar -2 clamps to 0 (and 0/0 to 1/1); the first of the two bar-3 points stays, as C++'s
    // std::unique keeps it (its comment says "last wins"; the code keeps the first).
    assert_eq!(m.points(), [mp(0, 1, 1), mp(3, 5, 4)]);
    assert_eq!(
        MeterMap::new(vec![mp(2, 3, 4)]).points(),
        [mp(0, 4, 4), mp(2, 3, 4)],
        "bar 0 is always covered"
    );
}

#[test]
fn the_meter_map_in_the_project() {
    let mut p = Project::new();
    assert!(p.meter_map().points().len() == 1 && p.time_signature() == sig(4, 4));
    p.set_time_signature(sig(3, 4));
    assert_eq!(p.time_signature(), sig(3, 4));
    p.undo();
    assert_eq!(p.time_signature(), sig(4, 4), "undo restores the meter");
    p.add_meter_point(4, sig(6, 8));
    let m = p.meter_map();
    assert!(m.points().len() == 2 && m.meter_at(m.bar_start_beat(4)) == sig(6, 8));
    p.undo();
    assert_eq!(p.meter_map().points().len(), 1, "one step");
    p.redo();
    p.remove_meter_point(1);
    p.remove_meter_point(0);
    assert_eq!(p.meter_map().points().len(), 1, "the bar-0 point stays");

    p.set_time_signature(sig(5, 4));
    p.add_meter_point(8, sig(7, 8));
    let mut p2 = Project::new();
    assert!(p2.load_graph_from_value(&p.graph().to_value()));
    assert!(
        p2.meter_map().points().len() == 2 && p2.time_signature() == sig(5, 4),
        "round trip"
    );

    let mut p3 = Project::new();
    let root = p3.root();
    p3.graph_mut()
        .set(root, key::METER_POINTS, zonus_box::Value::Void);
    assert!(
        p3.meter_map().points().len() == 1 && p3.time_signature() == sig(4, 4),
        "no points migrate to one 4/4"
    );
}

#[test]
fn where_the_tempo_analysers_start() {
    let mut p = Project::new();
    // 120 bpm: 2.6 s is beat 5.2, in the second 4/4 bar (beats 4..8).
    assert!(
        approx(p.clip_analysis_start_beat(2.6), 5.0) && approx(p.bar_analysis_start_beat(2.6), 4.0)
    );
    assert!(approx(p.clip_analysis_hint_bpm(2.6), 120.0));
    p.set_time_signature(sig(3, 4));
    assert!(
        approx(p.bar_analysis_start_beat(2.6), 3.0),
        "the bar comes from the meter map"
    );
}
