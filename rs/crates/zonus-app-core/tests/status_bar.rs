//! The status bar's words (C++ `StatusBar`): the read-outs, the background work, a report that
//! expires, a macro being recorded, the local agent endpoint.

use std::time::{Duration, Instant};

use zonus_app_core::status_bar::{
    AGENT_ACTIVE_TIME, AgentStatus, CPU_INTERVAL, CpuReadout, MESSAGE_TIME, Readouts, StatusBar,
    Work, cpu_percent, macro_text, work,
};

#[test]
fn the_read_outs_say_dash_for_what_is_not_known() {
    let known = Readouts {
        track: Some("Vox".into()),
        unheard: false,
        rate: Some(48000.0),
        buffer: Some(512),
        cpu: Some(0.034),
    };
    assert_eq!(
        known.text(),
        "Track: Vox       SR: 48000 Hz       Buffer: 512       CPU: \u{2007}\u{2007}3%"
    );
    assert_eq!(
        Readouts::default().text(),
        "Track: -       SR: -       Buffer: -       CPU: -"
    );
    let unheard = Readouts {
        unheard: true,
        ..known
    };
    assert_eq!(
        unheard.text(),
        "Track: Vox       No audio device       CPU: \u{2007}\u{2007}3%"
    );
}

#[test]
fn the_cpu_load_is_read_twice_a_second_and_at_once_when_the_engine_starts_or_stops() {
    assert_eq!(cpu_percent(0.09), "\u{2007}\u{2007}9%");
    assert_eq!(cpu_percent(0.10), "\u{2007}10%");
    assert_eq!(cpu_percent(1.0), "100%");

    let t0 = Instant::now();
    let ms = |n| t0 + Duration::from_millis(n);
    let mut cpu = CpuReadout::default();
    assert_eq!((cpu.load(), cpu.next()), (None, None));
    cpu.follow(Some(0.1), t0);
    assert_eq!(cpu.next(), Some(t0 + CPU_INTERVAL));
    cpu.follow(Some(0.2), ms(499));
    assert_eq!(cpu.load(), Some(0.1), "too soon");
    cpu.follow(Some(0.3), ms(500));
    assert_eq!(cpu.load(), Some(0.3));
    cpu.follow(None, ms(510));
    assert_eq!((cpu.load(), cpu.next()), (None, None), "stopped");
    cpu.follow(Some(0.4), ms(520));
    assert_eq!(cpu.load(), Some(0.4), "started");
}

#[test]
fn stretches_come_before_the_analysis_and_a_paused_analysis_says_so() {
    assert_eq!(work(0, None, 0, false, 0.0), None, "no work, no read-out");
    assert_eq!(
        work(1, Some(0.5), 3, false, 0.2),
        Some(Work {
            label: "1 clip".into(),
            fraction: Some(0.5)
        })
    );
    assert_eq!(
        work(0, None, 2, false, 0.25).unwrap().label,
        "Analysing 2 clips"
    );
    assert_eq!(
        work(0, None, 2, true, 0.25).unwrap().label,
        "Analysis paused"
    );
}

#[test]
fn a_report_stays_six_seconds_and_a_newer_one_replaces_it() {
    let t0 = Instant::now();
    let mut bar = StatusBar::default();
    assert_eq!(bar.message(t0), None);
    assert_eq!(bar.expires(t0), None, "nothing to wake for");
    bar.show_message("Saved", t0);
    assert_eq!(bar.message(t0 + Duration::from_secs(5)), Some("Saved"));
    assert_eq!(bar.expires(t0), Some(t0 + MESSAGE_TIME));
    assert_eq!(bar.message(t0 + MESSAGE_TIME), None, "gone when it expires");
    assert_eq!(bar.expires(t0 + MESSAGE_TIME), None);
    bar.show_message("Opened", t0 + Duration::from_secs(1));
    assert_eq!(bar.message(t0 + Duration::from_secs(6)), Some("Opened"));
}

#[test]
fn a_macro_being_recorded_counts_its_steps() {
    assert_eq!(macro_text(1), "Recording macro: 1 step");
    assert_eq!(macro_text(0), "Recording macro: 0 steps");
    let scene =
        StatusBar::default().scene(Instant::now(), &Readouts::default(), Some(2), None, None);
    assert_eq!(scene.recording.as_deref(), Some("Recording macro: 2 steps"));
}

#[test]
fn the_agent_indicator_names_activity_and_autonomous_mode() {
    let text = |active, autonomous| AgentStatus { active, autonomous }.text();
    assert_eq!(text(false, false), "Agent endpoint on");
    assert_eq!(text(true, false), "Agent active");
    assert_eq!(
        text(false, true),
        "Agent endpoint on \u{b7} deletions allowed"
    );
    assert_eq!(text(true, true), "Agent active \u{b7} deletions allowed");
}

#[test]
fn an_agent_stays_active_for_a_while_after_its_last_call() {
    let at = Instant::now();
    assert!(!AgentStatus::is_active(None, at));
    assert!(AgentStatus::is_active(Some(at), at));
    let end = at + AGENT_ACTIVE_TIME;
    assert!(!AgentStatus::is_active(Some(at), end));
    assert_eq!(AgentStatus::expires(Some(at), at), Some(end));
    assert_eq!(AgentStatus::expires(Some(at), end), None);
}
