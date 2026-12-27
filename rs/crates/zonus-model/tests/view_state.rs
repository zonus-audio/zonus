//! View state the project keeps (`Project.cpp`'s view properties, `ProjectWaveformView`), the
//! metronome's per-project patterns (`ProjectMetronome`, `MetronomePatterns`) and the import target.

use zonus_box::{Change, ChangeKind, Uuid};
use zonus_model::click_notes::{Pattern, PatternTable};
use zonus_model::metronome_patterns::{
    overrides_to_value, parse_signature_key, pattern_signatures, patterns_from_value,
    patterns_to_value, resolve_patterns,
};
use zonus_model::project::{
    ColourHues, ColourRange, HueBrightness, Project, WaveformDisplay, describe_colour_hues,
    describe_colour_range,
};
use zonus_model::timeline::TimeSignature;

fn sig(n: i32, d: i32) -> TimeSignature {
    TimeSignature {
        numerator: n,
        denominator: d,
    }
}

#[test]
fn view_state_reads_back_and_is_never_undone() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    assert_eq!(p.view_zoom(), (1.0, 1.0));
    p.set_view_zoom(2.5, 0.5);
    p.set_view_selected_track(t);
    p.set_view_loop_region(48000, 96000, true);
    p.set_view_punch_region(1000, 2000, false);
    p.set_view_waveform_mono(true);
    p.set_show_master_lane(true);
    assert_eq!(p.view_zoom(), (2.5, 0.5));
    assert_eq!(p.view_selected_track(), t);
    assert_eq!(p.view_loop_region(), (48000, 96000, true));
    assert_eq!(p.view_punch_region(), (1000, 2000, false));
    assert!(p.view_waveform_mono() && p.is_master_lane_shown());
    p.set_view_selected_track(Uuid::nil());
    assert!(p.view_selected_track().is_nil());
    p.undo();
    assert!(
        p.track_box(t).is_none(),
        "the undo went past all of it to the track"
    );
}

#[test]
fn waveforms_resolve_clip_then_track_then_project() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let c = p.add_clip(t, &Default::default(), "");
    assert_eq!(p.resolved_waveform_display(c), WaveformDisplay::Plain);
    p.set_view_waveform_display(WaveformDisplay::Coloured);
    p.set_clip_waveform_display(&[c, t], Some(WaveformDisplay::Spectrogram));
    assert_eq!(p.resolved_waveform_display(c), WaveformDisplay::Spectrogram);
    p.set_clip_waveform_display(&[c], None);
    assert_eq!(p.resolved_waveform_display(c), WaveformDisplay::Coloured);

    p.set_track_colour_range(
        &[t],
        ColourRange {
            lo_hz: 5.0,
            hi_hz: 6.0,
        },
    );
    let r = p.resolved_colour_range(c, t);
    assert_eq!(r.lo_hz, 20.0, "clamped to the audible range");
    assert!(
        (r.hi_hz - 20.0 * 2f64.sqrt()).abs() < 0.06,
        "half an octave apart, one decimal stored: {r:?}"
    );
    assert_eq!(
        describe_colour_range(ColourRange {
            lo_hz: 180.0,
            hi_hz: 3200.0
        }),
        "180 Hz - 3.2 kHz"
    );
    assert_eq!(describe_colour_range(ColourRange::default()), "Full");

    let warm = ColourHues {
        low_hue: 15.0,
        high_hue: 195.0,
        brightness: HueBrightness::Rising,
    };
    p.set_track_colour_hues(&[t], Some(warm));
    assert_eq!(p.resolved_colour_hues(c, t), warm);
    assert_eq!(describe_colour_hues(warm), "Warm to cool, rising");
    assert_eq!(
        p.resolved_colour_hues(c, Uuid::nil()),
        ColourHues::default()
    );
}

#[test]
fn patterns_store_by_signature_and_a_project_overrides_in_score_order() {
    assert_eq!(parse_signature_key(" 7 / 8 "), Some(sig(7, 8)));
    assert_eq!(parse_signature_key("65/4"), None);
    let mut table = PatternTable::default();
    table.set(sig(7, 8), &Pattern::parse("DBABABB"));
    let back = patterns_from_value(&patterns_to_value(&table));
    assert_eq!(back, table);

    let mut p = Project::new();
    p.set_metronome_pattern_override(sig(7, 8), Some(&Pattern::parse("DBBABAB")));
    p.set_metronome_pattern_override(sig(4, 4), Some(&Pattern::parse("DBBB")));
    let o = p.metronome_pattern_overrides();
    assert_eq!(o.signatures(), [sig(4, 4), sig(7, 8)], "score order");
    assert_eq!(
        overrides_to_value(&o).to_string(),
        r#"{"4/4":"DBBB","7/8":"DBBABAB"}"#
    );
    let resolved = resolve_patterns(&table, &o);
    assert_eq!(resolved.pattern_for(sig(7, 8)).to_text(), "DBBABAB");
    assert!(
        resolved.find(sig(4, 4)).is_none(),
        "a plain override removes the user's pattern"
    );
    let root = p.graph().boxes_of_type("Root").next().unwrap().id();
    assert!(p.change_touches_metronome(&[Change::new(ChangeKind::Set, root, "metronomePatterns")]));
    assert!(!p.change_touches_metronome(&[Change::new(ChangeKind::Set, root, "tempo")]));
    p.undo();
    assert_eq!(
        p.metronome_pattern_overrides().signatures(),
        [sig(7, 8)],
        "one undo step each"
    );
    assert_eq!(
        pattern_signatures(&[sig(6, 8), sig(4, 4)], &table, &[sig(3, 4)]),
        [sig(3, 4), sig(4, 4), sig(6, 8), sig(7, 8)]
    );
}

#[test]
fn an_unsaved_project_imports_into_scratch() {
    let p = Project::new();
    let t = p.media_target_for_import();
    assert!(t.scratch && t.media.ends_with("media"));
    assert!(t.media.to_string_lossy().contains("UnsavedMedia"));
    assert!(
        t.media.starts_with(zonus_model::bundle::app_temp_dir()),
        "this app's own folder, not C++'s: {}",
        t.media.display()
    );
}
