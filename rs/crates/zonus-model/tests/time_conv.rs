//! The port of `tests/Tests_TimeConv.cpp`.
//!
//! The seam a project's positions are stored across: seconds in the document, samples at the
//! engine. What is worth testing is not that a multiplication works, it is the SPAN rule, which is
//! the whole reason this is one type instead of two lines at each of ~230 call sites.

use zonus_model::time::TimeConv;

#[test]
fn a_rate_of_zero_answers_zero() {
    assert!(TimeConv::new(44100.0).valid() && !TimeConv::new(0.0).valid());
    assert_eq!(TimeConv::new(0.0).to_samples(1.0), 0);
    assert_eq!(
        TimeConv::new(0.0).to_seconds(44100),
        0.0,
        "no division by zero, no infinity"
    );
}

#[test]
fn one_second_is_the_rate_and_round_trips() {
    let (c44, c48) = (TimeConv::new(44100.0), TimeConv::new(48000.0));
    assert_eq!((c44.to_samples(1.0), c48.to_samples(1.0)), (44100, 48000));
    // THE POINT: the same seconds, read at another rate, is the same MOMENT.
    assert_eq!(c44.to_seconds(c44.to_samples(1.0)), 1.0);
    assert_eq!(c48.to_seconds(c48.to_samples(1.0)), 1.0);
}

#[test]
fn a_non_finite_position_is_zero() {
    let c44 = TimeConv::new(44100.0);
    assert_eq!(c44.to_samples(f64::NAN), 0);
    assert_eq!(c44.to_samples(f64::INFINITY), 0);
}

#[test]
fn abutting_spans_stay_abutting() {
    // A length exactly HALFWAY between two samples: 22 050.5 at 44.1 kHz. Half a second would be
    // useless (22 050 exactly, both rules agree); this one makes consecutive edges round in
    // opposite directions, which is when a fixed rounded duration cannot track them.
    let c44 = TimeConv::new(44100.0);
    let len = 22050.5 / 44100.0;
    let starts: Vec<f64> = (0..200).map(|i| f64::from(i) * len).collect();
    let (mut gaps, mut overlaps, mut worst) = (0, 0, 0i64);
    for w in starts.windows(2) {
        let end = c44.to_samples(w[0]) + c44.span_length(w[0], len);
        let next = c44.to_samples(w[0] + len);
        if end < next {
            gaps += 1;
        }
        if end > next {
            overlaps += 1;
        }
        worst = worst.max((next - end).abs());
    }
    println!("200 abutting spans: {gaps} gaps, {overlaps} overlaps, worst {worst} sample(s)");
    assert!(
        gaps == 0 && overlaps == 0,
        "{gaps} gaps, {overlaps} overlaps, worst {worst}"
    );
}

#[test]
fn the_naive_rule_really_is_different() {
    // Measured, so the comment on `span_length` is a fact rather than a claim.
    let c44 = TimeConv::new(44100.0);
    let len: f64 = 22050.5 / 44100.0;
    let rounded = (len * 44100.0).round() as i64;
    let disagreements = (0..200)
        .filter(|&i| rounded != c44.span_length(f64::from(i) * len, len))
        .count();
    println!(
        "rounding the duration instead disagrees with the edges on {disagreements} of 200 spans"
    );
    assert!(
        disagreements > 0,
        "if this reads 0 the fixture has stopped exercising the rule: {disagreements}"
    );
}

#[test]
fn spans_are_never_negative_and_convert_back() {
    let (c44, c48) = (TimeConv::new(44100.0), TimeConv::new(48000.0));
    assert_eq!(c44.span_length(10.0, 0.0), 0);
    assert_eq!(c44.span_length(10.0, -1.0), 0);
    let n = c48.span_length(3.25, 2.0);
    let back = c48.span_seconds(3.25, n);
    assert!(
        (back - 2.0).abs() < 1.0e-9,
        "a span converts back: {back:.12}, was 2.0"
    );
}

#[test]
fn the_same_project_at_two_rates() {
    let (c44, c48) = (TimeConv::new(44100.0), TimeConv::new(48000.0));
    let (start, len) = (1.0, 2.0);
    let (s44, l44) = (c44.to_samples(start), c44.span_length(start, len));
    let (s48, l48) = (c48.to_samples(start), c48.span_length(start, len));
    assert_eq!(
        c44.to_seconds(s44),
        c48.to_seconds(s48),
        "same moment at both rates"
    );
    let (d44, d48) = (c44.to_seconds(l44), c48.to_seconds(l48));
    assert!(
        (d44 - d48).abs() < 1.0e-9,
        "and the same duration: {d44:.6} s vs {d48:.6} s"
    );
}
