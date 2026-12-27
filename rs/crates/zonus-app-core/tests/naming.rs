//! Names, the parameter menu, the beat indicator and the smaller app pieces (the C++
//! `Tests_InPlaceEdit` name rule, `Tests_ParamMenuTree`, `Tests_BeatIndicator`'s cells).

use std::cmp::Ordering;
use std::path::Path;

use zonus_app_core::arrangement_naming::{Kind, Target};
use zonus_app_core::beat_indicator::beat_indicator_cells;
use zonus_app_core::import_flow::*;
use zonus_app_core::name_edit::*;
use zonus_app_core::natural;
use zonus_app_core::param_menu_tree::{self as pt, Group};
use zonus_app_core::ui_timing::UiTimings;
use zonus_engine::metronome::BeatState;
use zonus_model::click_notes::{Accent, Pattern, PatternTable};
use zonus_model::timeline::TimeSignature;

#[test]
fn the_name_rule() {
    assert_eq!(accepted("  Lead vocal  ").as_deref(), Some("Lead vocal"));
    assert_eq!((accepted(""), accepted(" \t ")), (None, None));
    assert_eq!(
        accepted("Bass  DI").as_deref(),
        Some("Bass  DI"),
        "inner spacing is the user's"
    );
    assert_eq!(trimmed_allowing_empty("  "), "");
    let taken = ["Mix".to_string(), "Mix 2".into(), "Tracking".into()];
    assert_eq!(first_free("Edit", &taken), "Edit");
    assert_eq!(first_free("Mix", &taken), "Mix 3");
}

fn named(names: &[String]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|n| (n.to_lowercase().replace(' ', "_"), n.clone()))
        .collect()
}
fn widest(g: &Group) -> usize {
    g.groups
        .iter()
        .map(widest)
        .fold(g.items.len() + g.groups.len(), usize::max)
}
fn leaves(g: &Group) -> usize {
    g.items.len() + g.groups.iter().map(leaves).sum::<usize>()
}
fn finds(g: &Group, id: &str) -> bool {
    g.items.iter().any(|i| i.id == id) || g.groups.iter().any(|c| finds(c, id))
}
fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn the_parameter_menu_folds_along_the_names_own_words() {
    let amp = pt::build(
        &named(&strings(&[
            "Input", "Gain", "Bass", "Middle", "Treble", "Presence", "Master",
        ])),
        pt::DEFAULT_MAX_FLAT,
    );
    assert!(amp.groups.is_empty());
    let labels: Vec<&str> = amp.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Input", "Gain", "Bass", "Middle", "Treble", "Presence", "Master"
        ],
        "the device's order"
    );

    let mut names = Vec::new();
    for section in ["Chorus", "Delay", "Distortion", "Reverb", "Compressor"] {
        for p in [
            "Mix",
            "Switch",
            "Frequency",
            "Feedback",
            "Depth",
            "Tempo",
            "Sync",
        ] {
            names.push(format!("{section} {p}"));
        }
    }
    let g = pt::build(&named(&names), pt::DEFAULT_MAX_FLAT);
    assert_eq!((leaves(&g), g.groups.len()), (names.len(), 5));
    assert_eq!(g.groups[0].label, "Chorus");
    assert_eq!(
        g.groups[0].items[0].label, "Mix",
        "a child says only what its parent did not"
    );
    assert_eq!(g.groups[0].total, 7);

    let bank: Vec<String> = (1..=64)
        .flat_map(|i| {
            [
                format!("Modulation {i} Ramp Up"),
                format!("Modulation {i} Ramp Down"),
            ]
        })
        .collect();
    let g = pt::build(&named(&bank), pt::DEFAULT_MAX_FLAT);
    assert_eq!(leaves(&g), 128);
    assert!(widest(&g) <= pt::DEFAULT_MAX_FLAT);
    // Natural order: the first run starts at slot 1 and runs to 24, not 1, 10, 11...
    assert_eq!(g.groups[0].label, "1  \u{2026}  24");
    assert_eq!(g.groups[0].groups[1].label, "2");

    let grid: Vec<String> = (1..=16)
        .flat_map(|ch| (0..128).map(move |cc| format!("MIDI CC {ch}|{cc}")))
        .collect();
    let g = pt::build(&named(&grid), pt::DEFAULT_MAX_FLAT);
    assert_eq!(leaves(&g), 16 * 128);
    assert!(widest(&g) <= pt::DEFAULT_MAX_FLAT);
    assert!(finds(&g, "midi_cc_9|60"));

    let unique: Vec<String> = (0..200)
        .map(|i| format!("{}{i}unique", char::from(b'a' + (i % 26) as u8)))
        .collect();
    let g = pt::build(&named(&unique), pt::DEFAULT_MAX_FLAT);
    assert_eq!(leaves(&g), 200);
    assert!(widest(&g) <= pt::DEFAULT_MAX_FLAT);
    assert!(g.groups[0].label.contains('\u{2026}'));

    assert_eq!(leaves(&pt::build(&[], pt::DEFAULT_MAX_FLAT)), 0);
    assert_eq!(
        leaves(&pt::build(
            &named(&strings(&["Gain"])),
            pt::DEFAULT_MAX_FLAT
        )),
        1
    );
    let dup: Vec<(String, String)> = (0..100)
        .map(|i| (format!("id{i}"), "Same".into()))
        .collect();
    let g = pt::build(&dup, pt::DEFAULT_MAX_FLAT);
    assert_eq!(leaves(&g), 100);
    assert!(widest(&g) <= pt::DEFAULT_MAX_FLAT);
}

#[test]
fn names_sort_as_a_person_expects() {
    let mut v = strings(&[
        "slot 10", "Slot 9", "slot 1", "slot 010", "slot 2b", "slot 2a", "slot",
    ]);
    v.sort_by(|a, b| natural::compare(a, b));
    assert_eq!(
        v,
        [
            "slot", "slot 1", "slot 2a", "slot 2b", "Slot 9", "slot 010", "slot 10"
        ]
    );
    let mut v = strings(&["b", "B", "a", "C", "A"]);
    v.sort_by(|a, b| natural::compare(a, b));
    assert_eq!(v, ["A", "a", "B", "b", "C"], "case only breaks a tie");
    assert_eq!(
        natural::compare("a-b", "ab"),
        Ordering::Less,
        "punctuation before letters"
    );
    assert_eq!(
        natural::compare("x 1", "x1"),
        Ordering::Less,
        "a space where the other has none sorts first"
    );
}

#[test]
fn the_beat_indicator_shows_the_bars_shape_and_lights_the_engines_beat() {
    let mut t = PatternTable::default();
    t.set(
        TimeSignature {
            numerator: 4,
            denominator: 4,
        },
        &Pattern::parse("DBA."),
    );
    let s = BeatState {
        sequence: 5,
        beat_in_bar: 2,
        beats_in_bar: 4,
        accent: Accent::Accent,
        sig: TimeSignature {
            numerator: 4,
            denominator: 4,
        },
    };
    let playing = beat_indicator_cells(&s, true, &t);
    assert_eq!(playing.len(), 4);
    assert!(playing[2].lit && !playing[0].lit && playing[3].accent == Accent::Off);
    assert!(
        beat_indicator_cells(&s, false, &t).iter().all(|c| !c.lit),
        "stopped: nothing lit"
    );

    let never = BeatState {
        sequence: 0,
        beat_in_bar: -1,
        beats_in_bar: 0,
        accent: Accent::Beat,
        sig: TimeSignature::default(),
    };
    let fresh = beat_indicator_cells(&never, true, &t);
    assert_eq!(
        (fresh.len(), fresh[0].accent),
        (4, Accent::Downbeat),
        "a plain 4/4 before anything"
    );

    let wide = BeatState {
        beats_in_bar: 64,
        beat_in_bar: 63,
        ..s
    };
    assert_eq!(
        beat_indicator_cells(&wide, true, &t).len(),
        Pattern::CAPACITY,
        "capped at the pattern's capacity"
    );
}

#[test]
fn naming_targets_imports_and_ui_timing() {
    assert!(Target::default().is_null());
    assert!(Kind::ClipStretchLength.is_clip_value() && !Kind::CompChip.is_clip_value());

    assert!(is_audio_file(Path::new("/a/Take 1.WAV")) && is_audio_file(Path::new("b.m4a")));
    assert!(!is_audio_file(Path::new("song.mid")) && is_importable_file(Path::new("song.mid")));
    assert!(!is_importable_file(Path::new("notes.txt")));
    assert_eq!(wildcard_for(&["wav", "aif"]), "*.wav;*.aif");
    assert_eq!(
        importable_wildcard(),
        "*.wav;*.wave;*.aif;*.aiff;*.flac;*.ogg;*.mp3;*.m4a;*.mid;*.midi"
    );
    assert_eq!(
        (
            stream_window_samples(500, 48000.0),
            stream_window_samples(500, 0.0)
        ),
        (24000, 24000)
    );
    assert_eq!(stream_window_samples(1, 44100.0), 1024, "never below 1024");

    let mut u = UiTimings::default();
    assert_eq!(u.time("paint", 20.0, 16.0, 100.0), None);
    assert_eq!(u.time("paint", 10.0, 16.0, 600.0), None);
    assert_eq!(
        u.time("paint", 30.0, 16.0, 1100.0).as_deref(),
        Some("[ui] paint: 3 calls, avg 20.0 ms, worst 30.0 (2 over 16 ms)")
    );
    assert_eq!(
        u.note("rows", "12", 1200.0).as_deref(),
        Some("[ui] rows: 12")
    );
    assert_eq!(u.note("rows", "13", 1500.0), None, "once a second");
    assert_eq!(u.worst_note("frame", 5.0, "cheap", "ms", 0.5), None);
    assert_eq!(u.worst_note("frame", 90.0, "lanes 80", "ms", 10.0), None);
    assert_eq!(
        u.worst_note("frame", 7.0, "cheap again", "ms", 1001.0)
            .as_deref(),
        Some("[ui] frame: worst of 3 was 90.0 ms -- lanes 80"),
        "the breakdown of the slow frame, not of the last"
    );
}

fn dump(g: &Group, depth: usize, out: &mut String) {
    let pad = " ".repeat(depth * 2);
    for i in &g.items {
        out.push_str(&format!("{pad}- {} {{{}}}\n", i.label, i.id));
    }
    for c in &g.groups {
        out.push_str(&format!("{pad}+ {} ({})\n", c.label, c.total));
        dump(c, depth + 1, out);
    }
}

/// The whole fold, against what the C++ `paramtree::build` printed for the same three lists
/// (`tests/data/param_menu_tree.txt`).
#[test]
fn the_fold_is_the_cpp_fold_line_for_line() {
    let bank: Vec<String> = (1..=64)
        .flat_map(|i| {
            [
                format!("Modulation {i} Ramp Up"),
                format!("Modulation {i} Ramp Down"),
            ]
        })
        .collect();
    let unique: Vec<String> = (0..200)
        .map(|i| format!("{}{i}unique", char::from(b'a' + (i % 26) as u8)))
        .collect();
    let mut sections = Vec::new();
    for s in ["Chorus", "Delay", "Distortion", "Reverb", "Compressor"] {
        for p in [
            "Mix",
            "Switch",
            "Frequency",
            "Feedback",
            "Depth",
            "Tempo",
            "Sync",
        ] {
            sections.push(format!("{s} {p}"));
        }
    }
    let mut out = String::new();
    for (title, names) in [("bank", &bank), ("uniq", &unique), ("sec", &sections)] {
        out.push_str(&format!("== {title}\n"));
        dump(&pt::build(&named(names), pt::DEFAULT_MAX_FLAT), 0, &mut out);
    }
    let expected = include_str!("data/param_menu_tree.txt");
    for (n, (a, b)) in out.lines().zip(expected.lines()).enumerate() {
        assert_eq!(a, b, "line {}", n + 1);
    }
    assert_eq!(out.lines().count(), expected.lines().count());
}
