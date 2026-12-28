//! The status bar as the app keeps it (C++ `StatusBar`): its read-outs, a report that goes after a
//! few seconds, and Record Macro's count while the commands are recorded into a new macro.

use super::*;
use std::time::{Duration, Instant};
use zonus_app_core::status_bar::{MESSAGE_TIME, StatusScene};

/// What the main window's status bar widget was last given.
fn shown(f: &mut Fixture) -> StatusScene {
    let bar = f.app.views[0]
        .1
        .status_bar()
        .expect("the main window's bar");
    (f.h.ui)
        .with_widget::<zonus_app_ui::status_bar_view::StatusBarView, _>(bar, |b, _| {
            b.scene().clone()
        })
        .expect("a status bar widget")
}

#[test]
fn the_bar_reads_the_selected_track_and_a_report_goes_when_it_expires() {
    let mut f = Fixture::new();
    f.command(commands::ADD_TRACK);
    let track = f.app.view.selected_track().expect("the new track selected");
    let name = f.app.session.project.track_name(track);
    let s = shown(&mut f);
    assert!(
        s.readouts.starts_with(&format!("Track: {name}       SR: ")),
        "{}",
        s.readouts
    );
    // The engine's callback load, in the bar and in the toolbar's read-out (the fake device runs it).
    assert!(f.app.audio.is_running(), "a device runs the engine");
    let cpu = s
        .readouts
        .rsplit("CPU: ")
        .next()
        .unwrap_or_default()
        .to_string();
    assert!(cpu.ends_with('%'), "{}", s.readouts);
    let toolbar = f.readout("CPU");
    assert_eq!(toolbar, format!("CPU {cpu}"), "the toolbar says the same");

    // Fill with Click with no MIDI clip selected cannot run (greyed, as in C++): it says nothing.
    let before = shown(&mut f).message;
    f.command(commands::FILL_CLIP_WITH_CLICK);
    assert_eq!(shown(&mut f).message, before, "no report");
    f.command(commands::ADD_TRACK); // a command run is reported
    let said = "Add Track";
    assert_eq!(shown(&mut f).message.as_deref(), Some(said));
    let now = Instant::now();
    let wake = f.with(|a, h| a.idle(h.ui(), now));
    assert!(
        wake.is_some_and(|w| w <= now + MESSAGE_TIME),
        "woken to take it off: {wake:?}"
    );
    let later = now + MESSAGE_TIME + Duration::from_millis(1);
    assert_eq!(
        f.app.status_scene(later).message,
        None,
        "gone after six seconds"
    );
}

#[test]
fn record_macro_counts_the_commands_and_keeps_them_as_a_new_macro() {
    let mut f = Fixture::new();
    let before = f.app.model.macros.all().len();
    f.command(commands::RECORD_MACRO);
    assert_eq!(
        shown(&mut f).recording.as_deref(),
        Some("Recording macro: 0 steps")
    );
    f.command(commands::ADD_TRACK);
    f.command(commands::ADD_TRACK);
    assert_eq!(
        shown(&mut f).recording.as_deref(),
        Some("Recording macro: 2 steps")
    );

    f.command(commands::RECORD_MACRO);
    assert_eq!(shown(&mut f).recording, None, "stopped");
    let macros = f.app.model.macros.all();
    assert_eq!(macros.len(), before + 1, "a new macro");
    let made = macros.last().unwrap();
    assert_eq!(made.steps, [commands::ADD_TRACK, commands::ADD_TRACK]);
    assert!(made.name.starts_with("Macro"), "{}", made.name);
    assert!(
        f.app.settings_ui.window().is_some(),
        "Settings opened on it, to be named"
    );
    assert_eq!(
        f.app
            .settings_ui
            .macros
            .page
            .as_ref()
            .and_then(|p| p.selected),
        Some(made.id),
        "the new macro selected"
    );

    // Its run is one step of a recording, not its steps one by one.
    let id = made.id;
    f.command(commands::RECORD_MACRO);
    f.command(id);
    f.command(commands::RECORD_MACRO);
    let again = f.app.model.macros.all().last().unwrap().clone();
    assert_eq!(again.steps, [id], "the macro, not its steps");
}

#[test]
fn record_macro_with_nothing_recorded_says_so() {
    let mut f = Fixture::new();
    let before = f.app.model.macros.all().len();
    f.command(commands::RECORD_MACRO);
    f.command(commands::RECORD_MACRO);
    assert_eq!(f.app.model.macros.all().len(), before, "no empty macro");
    let said = shown(&mut f).message.unwrap_or_default();
    assert!(said.starts_with("Nothing was recorded"), "{said}");
}

/// What the bar draws of the report now.
fn drawn(f: &mut Fixture) -> String {
    f.h.frame();
    let bar = f.app.views[0]
        .1
        .status_bar()
        .expect("the main window's bar");
    (f.h.ui)
        .with_widget::<zonus_app_ui::status_bar_view::StatusBarView, _>(bar, |b, _| {
            b.shown_message().to_string()
        })
        .expect("a status bar widget")
}

/// A report longer than the room between the read-outs
/// and the right side ends in an ellipsis, its start kept, rather than being cut mid-letter; a short
/// one is drawn whole; the bar's own text (for a screen reader) stays the whole report.
#[test]
fn a_long_report_ends_in_an_ellipsis_and_a_short_one_is_whole() {
    let mut f = Fixture::new();
    let long = format!(
        "Imported {} files: {}",
        40,
        "kick.wav, snare.wav, ".repeat(30)
    );
    f.with(|a, h| a.status(h.ui(), &long));
    let shown = drawn(&mut f);
    assert!(shown.ends_with('\u{2026}'), "shortened: {shown:?}");
    let kept = shown.trim_end_matches('\u{2026}');
    assert!(
        !kept.is_empty() && long.starts_with(kept) && kept.len() < long.len(),
        "its start kept: {shown:?}"
    );
    assert_eq!(
        shown_message_scene(&mut f),
        Some(long),
        "the whole report for a screen reader"
    );

    f.with(|a, h| a.status(h.ui(), "Saved"));
    assert_eq!(drawn(&mut f), "Saved", "a short one whole");
}

fn shown_message_scene(f: &mut Fixture) -> Option<String> {
    shown(f).message
}

/// The figure spaces before a short CPU load are as wide as the digits they stand for.
#[test]
fn the_bar_is_as_wide_at_any_cpu_load() {
    let mut f = Fixture::new();
    let bar = f.app.views[0].1.status_bar().expect("the bar");
    let mut width = |cpu: f32| {
        let readouts = zonus_app_core::status_bar::Readouts {
            cpu: Some(cpu),
            ..Default::default()
        };
        let scene = StatusScene {
            readouts: readouts.text(),
            ..Default::default()
        };
        (f.h.ui)
            .with_widget::<zonus_app_ui::status_bar_view::StatusBarView, _>(bar, |b, ctx| {
                b.set_scene(ctx, scene);
                b.readouts_width()
            })
            .expect("a status bar widget")
    };
    let widths = [0.01, 0.09, 0.10, 0.99, 1.0].map(&mut width);
    println!("{widths:?}");
    assert!(
        widths.iter().all(|w| (w - widths[4]).abs() < 0.05),
        "{widths:?}"
    );
}
