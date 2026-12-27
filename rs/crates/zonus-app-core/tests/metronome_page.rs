//! Settings > Metronome (the C++ `MetronomeSettingsTab`, `MetronomePatternEditor` and
//! `applyMetronomeSettings`): what the click is handed with a project's overrides on top, the
//! page's rows and edits, the click samples copied into their folder, and the pattern editor.

use zonus_app_core::metronome_page::*;
use zonus_app_core::metronome_settings::*;
use zonus_app_core::pattern_editor::*;
use zonus_app_core::ui_settings::UiSettings;
use zonus_model::click_notes::{Accent, Pattern, slot_of};
use zonus_model::metronome_patterns::PatternOverrides;
use zonus_model::project::MetronomeOverrides;
use zonus_model::timeline::TimeSignature;

fn sig(n: i32, d: i32) -> TimeSignature {
    TimeSignature {
        numerator: n,
        denominator: d,
    }
}

fn temp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("zonus-metro-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_projects_overrides_reach_the_downbeat_the_beat_its_subdivision_and_every_length() {
    let ui = UiSettings::default();
    let mine = resolve_metronome_sounds(&ui.metronome_accents, None);
    let o = MetronomeOverrides {
        downbeat_level: Some(0.9),
        beat_hz: Some(1234.0),
        tone_ms: Some(42),
        ..MetronomeOverrides::default()
    };
    let s = resolve_metronome_sounds(&ui.metronome_accents, Some(&o));
    println!("mine {mine:?}\nproject {s:?}");
    let (down, beat, sub, acc) = (
        slot_of(Accent::Downbeat),
        slot_of(Accent::Beat),
        slot_of(Accent::Subdivision),
        slot_of(Accent::Accent),
    );
    assert_eq!(s[down].level, 0.9);
    assert_eq!(s[down].hz, mine[down].hz, "no downbeat pitch override");
    assert_eq!(
        (s[beat].hz, s[sub].hz),
        (1234.0, 1234.0),
        "the subdivision follows the beat's pitch"
    );
    assert_eq!(s[sub].level, mine[sub].level, "and keeps the user's level");
    assert_eq!(s[acc].hz, mine[acc].hz, "the accent stays the user's");
    assert!(s.iter().all(|x| x.length_ms == 42));
}

#[test]
fn the_click_config_takes_the_projects_patterns_over_the_users() {
    let mut ui = UiSettings {
        metronome_enabled: true,
        metronome_subdivision: 3,
        ..UiSettings::default()
    };
    ui.metronome_patterns
        .set(sig(7, 8), &Pattern::parse("DBBABBB"));
    ui.metronome_patterns
        .set(sig(5, 4), &Pattern::parse("DBBAB"));
    let mut project = PatternOverrides::default();
    project.set(sig(7, 8), &Pattern::parse("DBABBAB"));
    let c = click_config(&ui, Some((&project, &MetronomeOverrides::default())), None);
    println!("{:?}", c.patterns.entries());
    assert!(c.enabled);
    assert_eq!(c.subdivision, 3);
    assert_eq!(c.patterns.pattern_for(sig(7, 8)).to_text(), "DBABBAB");
    assert_eq!(c.patterns.pattern_for(sig(5, 4)).to_text(), "DBBAB");
    assert!(
        c.sample_files.iter().all(Option::is_none),
        "no folder, no samples"
    );
}

#[test]
fn a_click_sample_is_copied_once_and_a_namesake_gets_a_number() {
    let dir = temp("import");
    let folder = dir.join("Metronome");
    let (a, b) = (dir.join("a"), dir.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(a.join("tick.wav"), b"one").unwrap();
    std::fs::write(b.join("tick.wav"), b"two").unwrap();
    let first = import_click_sample(&a.join("tick.wav"), &folder).unwrap();
    let again = import_click_sample(&a.join("tick.wav"), &folder).unwrap();
    let other = import_click_sample(&b.join("tick.wav"), &folder).unwrap();
    let inside = import_click_sample(&folder.join("tick.wav"), &folder).unwrap();
    println!("{first} {again} {other} {inside}");
    assert_eq!((first.as_str(), again.as_str()), ("tick.wav", "tick.wav"));
    assert_eq!(other, "tick (2).wav");
    assert_eq!(inside, "tick.wav");
    assert!(import_click_sample(&dir.join("none.wav"), &folder).is_err());
    let not_audio = adopt_click_sample(&a.join("tick.wav"), &folder);
    println!("{not_audio:?}");
    assert!(not_audio.is_err(), "refused before anything is copied");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_page_shows_what_plays_and_greys_pitch_for_a_file() {
    let dir = temp("view");
    let mut ui = UiSettings::default();
    apply(
        &mut ui,
        MetronomeEdit::Sample(Accent::Downbeat, Some("gone.wav".into())),
    );
    std::fs::write(dir.join("here.wav"), b"x").unwrap();
    apply(
        &mut ui,
        MetronomeEdit::Sample(Accent::Beat, Some("here.wav".into())),
    );
    let v = view(&ui, Some(&dir));
    for r in &v.rows {
        println!(
            "{} {:?} tone={} missing={}",
            r.title, r.sample, r.tone, r.missing
        );
    }
    let row = |a| v.rows.iter().find(|r| r.accent == a).unwrap();
    assert_eq!(row(Accent::Downbeat).sample, "gone (missing)");
    assert!(row(Accent::Downbeat).missing && !row(Accent::Downbeat).tone);
    assert_eq!(row(Accent::Beat).sample, "here");
    assert_eq!(row(Accent::Accent).sample, "Tone");
    assert!(row(Accent::Accent).tone);
    assert_eq!(
        v.rows.iter().map(|r| r.title).collect::<Vec<_>>(),
        ["Downbeat", "Accent", "Beat", "Subdivision"]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn edits_are_clamped_and_stored_and_only_the_metronome_keys_are_taken() {
    let mut ui = UiSettings::default();
    for e in [
        MetronomeEdit::DuringPlayback(false),
        MetronomeEdit::Subdivision(2),
        MetronomeEdit::Stride(1),
        MetronomeEdit::Hz(Accent::Beat, 9000.0),
        MetronomeEdit::Velocity(Accent::Beat, 0.0),
        MetronomeEdit::MidiChannel(10.4),
    ] {
        assert!(apply(&mut ui, e));
    }
    assert!(!apply(&mut ui, MetronomeEdit::Stride(9)));
    let v = view(&ui, None);
    println!(
        "sub {} stride {} ch {}",
        v.subdivision, v.stride, v.midi_channel
    );
    assert_eq!((ui.metronome_subdivision, ui.metronome_stride), (3, 2));
    assert_eq!((v.subdivision, v.stride), (2, 1));
    let beat = v.rows.iter().find(|r| r.accent == Accent::Beat).unwrap();
    assert_eq!((beat.hz, beat.velocity), (4000.0, 1.0));
    assert_eq!(ui.metronome_midi_channel, 10);
    assert!(!ui.metronome_during_playback);

    let mut on_disk = UiSettings {
        ui_scale: 1.5,
        ..UiSettings::default()
    };
    take_metronome_keys(&mut on_disk, &ui);
    assert_eq!(on_disk.metronome_stride, 2);
    assert_eq!(
        on_disk.ui_scale, 1.5,
        "another key stays as the file has it"
    );
}

#[test]
fn the_pattern_editor_lists_4_4_the_projects_and_added_signatures_and_cycles_a_beat() {
    let mut ui = UiSettings::default();
    let mut editor = PatternEditor::new(vec![sig(6, 8), sig(4, 4)]);
    editor.add();
    let source = UserPatterns {
        table: &ui.metronome_patterns,
        overridden: vec![sig(6, 8)],
    };
    let rows = editor.rows(&source);
    for r in &rows {
        println!(
            "{} {:?} reset={} {:?}",
            r.name, r.cells, r.reset_enabled, r.note
        );
    }
    assert_eq!(
        rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["4/4", "6/8", "7/8"]
    );
    assert_eq!(rows[1].note, "this project overrides");
    assert_eq!(rows[1].cells.len(), 2, "6/8 has two felt beats");
    assert!(rows.iter().all(|r| !r.reset_enabled));

    let p = editor.cycled(&source, sig(7, 8), 0);
    println!("7/8 beat 1 cycled: {}", p.to_text());
    assert_eq!(p.to_text().chars().next(), Some('A'));
    apply(&mut ui, MetronomeEdit::Pattern(sig(7, 8), Some(p)));
    let source = UserPatterns {
        table: &ui.metronome_patterns,
        overridden: vec![],
    };
    let r = editor.rows(&source);
    assert!(r[2].reset_enabled);
    assert_eq!(r[2].cells[0], Accent::Accent);
    apply(&mut ui, MetronomeEdit::Pattern(sig(7, 8), None));
    assert!(ui.metronome_patterns.find(sig(7, 8)).is_none());
}
