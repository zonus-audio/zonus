//! File > Export Audio (C++ `MainComponent::exportAudioFile`, `ExportAudioDialog`, `runExport`)
//! and the progress window's showing rule (C++ `runWithDeferredProgress`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use zonus_app_core::export_audio::{
    BIT_DEPTHS, ExportChoice, ExportRange, ExportScene, MAX_TAIL_SECONDS, finished_text,
    nothing_to_export, plan, wav_path,
};
use zonus_app_core::progress::ProgressJob;
use zonus_app_core::ui_settings::UiSettings;

const SR: f64 = 48_000.0;

#[test]
fn the_choice_comes_from_the_settings_and_goes_back_to_them() {
    let mut s = UiSettings::default();
    let c = ExportChoice::from_settings(&s);
    assert_eq!(
        c,
        ExportChoice {
            range: ExportRange::Whole,
            tail_seconds: 2.0,
            bit_depth: 24
        },
        "C++'s defaults: the whole project, a 2 s tail, 24-bit"
    );
    let picked = ExportChoice {
        range: ExportRange::Loop,
        tail_seconds: 5.5,
        bit_depth: 32,
    };
    picked.store(&mut s);
    assert_eq!(
        (s.export_range, s.export_tail_seconds, s.export_bit_depth),
        (1, 5.5, 32)
    );
    assert_eq!(ExportChoice::from_settings(&s), picked);
}

#[test]
fn odd_settings_are_brought_back_to_what_the_dialog_offers() {
    let s = UiSettings {
        export_range: 7,
        export_tail_seconds: 90.0,
        export_bit_depth: 20,
        ..UiSettings::default()
    };
    let c = ExportChoice::from_settings(&s);
    assert_eq!(
        c.range,
        ExportRange::Whole,
        "an unknown range is the whole project"
    );
    assert_eq!(c.tail_seconds, MAX_TAIL_SECONDS, "the tail is 0 to 30 s");
    assert_eq!(
        c.bit_depth, 24,
        "a depth the dialog does not offer is 24-bit"
    );
    assert_eq!(BIT_DEPTHS, [16, 24, 32]);
}

#[test]
fn the_dialog_describes_both_ranges_and_disables_a_missing_loop() {
    let s = ExportScene::new(12.34, Some((2.0, 6.0)), ExportChoice::default());
    assert_eq!(s.whole_hint, "12.3 s");
    assert_eq!(s.loop_hint, "4.0 s from 2.0 s");
    assert!(s.loop_available);

    let from_zero = ExportScene::new(12.34, Some((0.0, 3.0)), ExportChoice::default());
    assert_eq!(from_zero.loop_hint, "3.0 s", "no \"from\" at the start");

    let none = ExportScene::new(
        12.34,
        None,
        ExportChoice {
            range: ExportRange::Loop,
            ..ExportChoice::default()
        },
    );
    assert!(!none.loop_available);
    assert_eq!(none.loop_hint, "No loop region is set");
    assert_eq!(
        none.choice.range,
        ExportRange::Whole,
        "the loop asked for with none set opens on the whole project"
    );
}

#[test]
fn nothing_to_export_says_why() {
    assert_eq!(
        nothing_to_export(0.0, 10.0).map(|(t, _)| t),
        Some("Nothing to export")
    );
    assert!(
        nothing_to_export(0.0, 10.0)
            .unwrap()
            .1
            .contains("audio engine")
    );
    assert!(nothing_to_export(SR, 0.0).unwrap().1.contains("no audio"));
    assert_eq!(nothing_to_export(SR, 1.0), None);
}

#[test]
fn the_plan_is_the_range_in_samples_and_the_tail() {
    let whole = ExportChoice {
        range: ExportRange::Whole,
        tail_seconds: 1.5,
        bit_depth: 24,
    };
    let content_end = 480_000;
    let lp = Some((96_000, 192_000));
    assert_eq!(plan(&whole, content_end, lp, SR), (0, 480_000, 72_000));
    let looped = ExportChoice {
        range: ExportRange::Loop,
        ..whole
    };
    assert_eq!(
        plan(&looped, content_end, lp, SR),
        (96_000, 192_000, 72_000)
    );
    assert_eq!(
        plan(&looped, content_end, None, SR),
        (0, 480_000, 72_000),
        "a loop gone since the dialog opened is the whole project"
    );
}

#[test]
fn the_file_is_a_wav_and_the_report_says_where() {
    assert_eq!(wav_path(Path::new("/a/mix")), PathBuf::from("/a/mix.wav"));
    assert_eq!(
        wav_path(Path::new("/a/mix.WAV")),
        PathBuf::from("/a/mix.WAV")
    );
    assert_eq!(
        wav_path(Path::new("/a/mix.mp3")),
        PathBuf::from("/a/mix.wav")
    );
    assert_eq!(
        finished_text(Path::new("/a/b/mix.wav")),
        "mix.wav is in /a/b"
    );
}

#[test]
fn the_progress_window_shows_only_for_a_slow_job_with_a_lot_left() {
    let mut job = ProgressJob::new("Exporting audio\u{2026}", true);
    assert!(!job.should_show(Duration::from_millis(100)), "not at once");
    job.set_progress(0.2);
    assert!(
        job.should_show(Duration::from_millis(600)),
        "slow and most of it left"
    );
    let mut nearly = ProgressJob::new("x", true);
    nearly.set_progress(0.7);
    assert!(
        !nearly.should_show(Duration::from_millis(600)),
        "past half way by then: never flashed"
    );
    // Once shown it stays until the job ends.
    job.set_progress(0.9);
    assert!(job.should_show(Duration::from_millis(700)));
}

#[test]
fn a_cancel_is_asked_once_and_only_when_it_can_cancel() {
    let mut job = ProgressJob::new("x", true);
    assert!(!job.cancelled());
    job.cancel();
    assert!(job.cancelled());
    let mut fixed = ProgressJob::new("x", false);
    fixed.cancel();
    assert!(
        !fixed.cancelled(),
        "a job with no Cancel cannot be cancelled"
    );
    job.set_status("mix.wav");
    assert_eq!(job.status(), "mix.wav");
    job.set_progress(1.7);
    assert_eq!(job.progress(), 1.0, "0 to 1");
}
