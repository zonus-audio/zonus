//! Settings > Appearance's UI scale, Settings > Playback and Settings > Editing (the C++
//! `AppearanceTab`, `PlaybackTab`, `EditingTab`): the choices as C++ offers them, each edit held to
//! its range and written to `ui.json`'s keys, and what the playhead does after a stop.

use zonus_app_core::general_settings::*;
use zonus_app_core::ui_settings::UiSettings;
use zonus_engine::transport::PostStop;

#[test]
fn the_ui_scale_offers_cpp_presets_and_finds_the_nearest() {
    assert_eq!(
        ui_scale_labels(),
        ["75%", "100%", "125%", "150%", "175%", "200%"]
    );
    assert_eq!(nearest_ui_scale(1.0), 1);
    assert_eq!(
        nearest_ui_scale(1.4),
        3,
        "a hand-edited value lands on its nearest"
    );
    assert_eq!(sanitize_ui_scale(3.0), 2.0, "held to C++'s range");
    assert_eq!(sanitize_ui_scale(0.5), 0.75);
    assert_eq!(sanitize_ui_scale(0.0), 1.0, "not above zero: 100 %");
    assert_eq!(sanitize_ui_scale(f64::NAN), 1.0);
    let mut s = UiSettings::default();
    assert!(apply(&mut s, &SettingEdit::UiScale(5)));
    assert_eq!(s.ui_scale, 2.0);
    assert!(!apply(&mut s, &SettingEdit::UiScale(5)), "unchanged");
    assert!(!apply(&mut s, &SettingEdit::UiScale(9)), "no such preset");
}

#[test]
fn playback_and_editing_rows_show_the_settings_and_edits_write_them() {
    let mut s = UiSettings::default();
    let rows = playback_rows(&s);
    println!("{rows:?}");
    assert_eq!(rows.len(), 3);
    assert!(
        matches!(&rows[0], Row::Choice { label, items, selected: 0 } if label == "Playhead auto-scroll" && items.len() == 2)
    );
    assert!(matches!(&rows[1], Row::Choice { label, selected: 0, .. } if label == "After stop"));
    let Row::Number { value, note, .. } = &rows[2] else {
        panic!("read-ahead is a number");
    };
    println!("read-ahead {value}: {note}");
    assert_eq!(*value, s.stream_read_ahead_ms);
    assert!(note.contains("MB per media file at 48 kHz stereo"));

    assert!(apply(&mut s, &SettingEdit::PostStop(2)));
    assert_eq!(post_stop(s.post_stop_mode), PostStop::ReturnToOrigin);
    assert_eq!(
        post_stop(0),
        PostStop::ReturnToStart,
        "C++'s default returns to where play began"
    );
    assert_eq!(post_stop(1), PostStop::Stay);
    assert!(apply(&mut s, &SettingEdit::ReadAhead(20_000)));
    assert_eq!(s.stream_read_ahead_ms, 8000, "held to its range");
    assert!(apply(&mut s, &SettingEdit::ReadAhead(1234)));
    assert_eq!(s.stream_read_ahead_ms, 1250, "in 50 ms steps");
    assert_eq!(
        read_ahead_cost(1000),
        "1.46 MB per media file at 48 kHz stereo  (four windows each)  \u{2014}  takes effect on the next open"
    );

    let rows = editing_rows(&s);
    assert!(
        matches!(&rows[0], Row::Choice { label, items, selected } if label == "Selection after split" && items.len() == 4 && *selected == s.split_selection as usize)
    );
    assert!(apply(&mut s, &SettingEdit::SplitSelection(3)));
    let other = if s.record_comp_mode == 0 { 1 } else { 0 };
    assert!(apply(&mut s, &SettingEdit::RecordComp(other)));
    assert_eq!((s.split_selection, s.record_comp_mode), (3, other as i32));
    assert!(!apply(&mut s, &SettingEdit::RecordComp(7)));
}

#[test]
fn letting_fx_tails_ring_after_stop_is_ui_jsons_and_on_by_default() {
    // C++ `UiSettings::fxTailsAfterStop = true`, toggled by Let FX Tails Ring After Stop.
    let mut s = UiSettings::default();
    assert!(s.fx_tails_after_stop, "on, as C++");
    assert!(apply(&mut s, &SettingEdit::FxTails(false)));
    assert!(!s.fx_tails_after_stop);
    assert!(!apply(&mut s, &SettingEdit::FxTails(false)), "unchanged");
}
