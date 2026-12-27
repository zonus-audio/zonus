//! The mixer fader's numbers (C++ `faderlook::drawVerticalFader`): the law's proportions, the dB marks and a VCA's second mark. Its pixels are zonus-ui's
//! `paint_fader` (tested there with the same geometry, `tests/fader_paint.rs`); the app's strip
//! drawn through it is `gui_tests_mixer*`.

use zonus_app_core::fader_look::{fader_draw, gain_at_proportion, gain_proportion};
use zonus_app_core::strip_math::{db_to_gain, fader_mid_gain, fader_top_gain};

#[test]
fn a_gain_sits_on_the_law_and_reads_back() {
    let (top, mid, bottom) = (
        gain_proportion(fader_top_gain()),
        gain_proportion(fader_mid_gain()),
        gain_proportion(0.0),
    );
    println!("top {top} mid {mid} bottom {bottom}");
    assert_eq!((top, bottom), (1.0, 0.0));
    assert!((mid - 0.5).abs() < 1e-5, "-8 dB at mid-travel: {mid}");
    for g in [0.0, 0.1, 0.5, 1.0, fader_top_gain()] {
        let back = gain_at_proportion(gain_proportion(g));
        println!("{g} -> {back}");
        assert!((back - g).abs() < 1e-4);
    }
    assert_eq!(gain_at_proportion(2.0), fader_top_gain(), "clamped above");
    assert_eq!(gain_at_proportion(-1.0), 0.0, "clamped below");
}

#[test]
fn the_marks_are_the_faders_db_with_unity_the_default() {
    let d = fader_draw(1.0, None);
    println!("{d:?}");
    let marks: Vec<(i32, &str, bool)> = d
        .marks
        .iter()
        .map(|m| (m.db, m.label.as_str(), m.unity))
        .collect();
    assert_eq!(
        marks,
        [
            (6, "+6", false),
            (0, "0", true),
            (-6, "-6", false),
            (-12, "-12", false),
            (-24, "-24", false),
            (-48, "-48", false)
        ]
    );
    for m in &d.marks {
        assert_eq!(
            m.proportion,
            gain_proportion(db_to_gain(m.db as f32)),
            "{m:?}"
        );
    }
    assert_eq!(
        d.unity(),
        Some(d.proportion),
        "at 0 dB the cap is on the default"
    );
    assert!(d.heard.is_none());
}

#[test]
fn a_vca_members_heard_level_is_a_second_mark_clamped_to_the_top() {
    let d = fader_draw(1.0, Some(0.5));
    assert_eq!(d.heard, Some(gain_proportion(0.5)), "{d:?}");
    let over = fader_draw(1.0, Some(8.0));
    assert_eq!(
        over.heard,
        Some(1.0),
        "a level above the top sits at the top"
    );
}
