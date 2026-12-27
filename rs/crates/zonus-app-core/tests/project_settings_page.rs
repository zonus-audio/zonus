//! Project Settings (the C++ `ProjectSettingsComponent`): each row shows what the project holds,
//! a choice stores it in the project (one undo step), the stretch trade as one choice of three, the
//! grid's phase, and the metronome's patterns over the user's.

use zonus_app_core::pattern_editor::{PatternEditor, PatternSource};
use zonus_app_core::project_settings_page::*;
use zonus_model::click_notes::{Pattern, PatternTable};
use zonus_model::project::Project;
use zonus_model::timeline::TimeSignature;

fn sig(n: i32, d: i32) -> TimeSignature {
    TimeSignature {
        numerator: n,
        denominator: d,
    }
}

#[test]
fn every_row_shows_what_the_project_holds() {
    let p = Project::new();
    for s in Setting::AUDIO.iter().chain(&Setting::COMPING) {
        let r = row(&p, *s);
        println!("{:<24} {:?} -> {}", r.label, r.choices, r.chosen);
        assert!(r.chosen < r.choices.len(), "{}", r.label);
        assert!(!r.note.is_empty());
    }
    assert_eq!(row(&p, Setting::PanLaw).choices[0], "0 dB (balance)");
    assert_eq!(row(&p, Setting::CompLength).choices[0], "Off (hard cut)");
    assert_eq!(grid_phase(&p), "aligned to bar 1");
}

#[test]
fn a_choice_is_stored_in_the_project_and_undone_in_one_step() {
    let mut p = Project::new();
    assert_eq!(choose(&mut p, Setting::SampleRate, 3), Some(96000.0));
    assert_eq!(p.sample_rate(), 96000.0);
    choose(&mut p, Setting::PanLaw, 1);
    assert_eq!(p.pan_law(), 1);
    assert_eq!(row(&p, Setting::PanLaw).chosen, 1);
    choose(&mut p, Setting::CompLength, 4);
    assert_eq!(p.comp_xfade_ms(), 50.0);
    p.undo();
    println!("after undo: {} ms", p.comp_xfade_ms());
    assert_ne!(
        p.comp_xfade_ms(),
        50.0,
        "one undo takes the last choice back"
    );
    assert_eq!(p.pan_law(), 1, "and only it");
    assert_eq!(choose(&mut p, Setting::BitDepth, 9), None);
}

#[test]
fn follow_tempo_clips_are_one_trade_in_three_steps() {
    let mut p = Project::new();
    for (i, realtime, finer) in [(2, true, true), (0, false, true), (1, true, false)] {
        choose(&mut p, Setting::Stretch, i);
        println!(
            "{} -> realtime {} finer {}",
            STRETCH[i],
            p.is_follow_tempo_realtime(),
            p.is_realtime_stretch_finer()
        );
        assert_eq!(p.is_follow_tempo_realtime(), realtime);
        assert_eq!(
            p.is_realtime_stretch_finer(),
            finer,
            "re-render keeps the engine chosen"
        );
        assert_eq!(row(&p, Setting::Stretch).chosen, i);
    }
    choose(&mut p, Setting::Cache, 1);
    assert!(!p.is_caching_stretch_renders());
    choose(&mut p, Setting::Draft, 1);
    assert!(p.is_draft_stretch_while_editing());
}

#[test]
fn the_projects_patterns_show_over_the_users_and_reset_gives_them_back() {
    let mut p = Project::new();
    let mut user = PatternTable::default();
    user.set(sig(7, 8), &Pattern::parse("DBBABBB"));
    let editor = PatternEditor::new(project_signatures(&p));
    let src = ProjectPatterns {
        project: &p,
        user: &user,
    };
    assert_eq!(src.pattern_for(sig(7, 8)).to_text(), "DBBABBB");
    assert_eq!(src.note(sig(7, 8)), "yours");
    let mine = editor.cycled(&src, sig(4, 4), 1);
    p.set_metronome_pattern_override(sig(4, 4), Some(&mine));
    let src = ProjectPatterns {
        project: &p,
        user: &user,
    };
    let rows = editor.rows(&src);
    for r in &rows {
        println!(
            "{} {:?} reset={} {:?}",
            r.name, r.cells, r.reset_enabled, r.note
        );
    }
    let four = rows.iter().find(|r| r.name == "4/4").unwrap();
    assert!(four.reset_enabled);
    assert_eq!(four.note, "this project");
    p.set_metronome_pattern_override(sig(4, 4), None);
    assert!(p.metronome_pattern_overrides().find(sig(4, 4)).is_none());
}
