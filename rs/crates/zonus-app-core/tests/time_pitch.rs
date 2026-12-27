//! Time & Pitch on the selected clip (C++ `ArrangementView`'s `*OnSelection` verbs, the clip
//! menu's Time & Pitch submenu, the clip-value fields): which clip, what each does, what a refusal
//! says, and what the numbers open on.

use zonus_app_core::arrangement_naming::Kind;
use zonus_app_core::commands as cmd;
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::time_pitch::{self as tp, Outcome};
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::project::{ClipInput, Project};
use zonus_model::schema::key;

const SR: i64 = 48000;

fn fx() -> (Project, ViewState, Uuid) {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    let track = p.add_track("One", Uuid::nil());
    let clip = p.add_clip(
        track,
        &ClipInput {
            name: "take".into(),
            start: SR,
            length: 2 * SR,
            media: "take.wav".into(),
            ..Default::default()
        },
        "take.wav",
    );
    p.note_media_length("take.wav", Some(10 * SR));
    p.graph_mut().clear_history();
    let mut v = ViewState::default();
    v.select_clip(clip);
    (p, v, clip)
}

fn labels(row: &MenuRow) -> Vec<String> {
    let MenuRow::Submenu { rows, .. } = row else {
        panic!("a submenu: {row:?}");
    };
    rows.iter()
        .filter_map(|r| match r {
            MenuRow::Item { label, enabled, .. } => {
                Some(format!("{label}{}", if *enabled { "" } else { " (off)" }))
            }
            MenuRow::Header(h) => Some(format!("[{h}]")),
            _ => None,
        })
        .collect()
}

#[test]
fn nothing_selected_does_nothing_and_another_command_is_not_ours() {
    let (mut p, mut v, _) = fx();
    v.set_selection(Vec::new(), Vec::new());
    assert_eq!(
        tp::perform(cmd::ADD_WARP_MARKER, &mut p, &v, SR, 10),
        Some(Outcome::Nothing)
    );
    assert_eq!(tp::perform(cmd::ADD_TRACK, &mut p, &v, SR, 10), None);
}

#[test]
fn a_warp_marker_goes_under_the_playhead_and_comes_out_again() {
    let (mut p, v, clip) = fx();
    // Half a second into the clip, which starts at 1 s.
    let at = SR + SR / 2;
    assert_eq!(
        tp::perform(cmd::ADD_WARP_MARKER, &mut p, &v, at, 10),
        Some(Outcome::Edited)
    );
    assert_eq!(p.hand_placed_warp_marker_count(clip), 1);
    // Again at the same place: refused, and said.
    assert!(matches!(
        tp::perform(cmd::ADD_WARP_MARKER, &mut p, &v, at, 10),
        Some(Outcome::Refused("Add Warp Marker", _))
    ));
    // Not under the playhead: refused; under it, within the tolerance: deleted.
    assert!(matches!(
        tp::perform(cmd::DELETE_WARP_MARKER, &mut p, &v, at + SR, 10),
        Some(Outcome::Refused("Delete Warp Marker", _))
    ));
    assert_eq!(
        tp::perform(cmd::DELETE_WARP_MARKER, &mut p, &v, at + 5, 10),
        Some(Outcome::Edited)
    );
    assert_eq!(p.hand_placed_warp_marker_count(clip), 0);
    tp::perform(cmd::ADD_WARP_MARKER, &mut p, &v, at, 10);
    tp::perform(cmd::CLEAR_WARP_MARKERS, &mut p, &v, 0, 10);
    assert_eq!(p.hand_placed_warp_marker_count(clip), 0, "cleared");
}

#[test]
fn formants_and_follow_tempo_toggle_and_reset_puts_it_back() {
    let (mut p, v, clip) = fx();
    tp::perform(cmd::TOGGLE_CLIP_FORMANTS, &mut p, &v, 0, 10);
    assert!(p.is_clip_preserving_formants(clip));
    assert_eq!(
        tp::perform(cmd::TOGGLE_FOLLOW_TEMPO, &mut p, &v, 0, 10),
        Some(Outcome::Edited)
    );
    assert!(p.is_clip_following_tempo(clip));
    tp::perform(cmd::RESET_CLIP_TIME_AND_PITCH, &mut p, &v, 0, 10);
    assert!(!p.is_clip_following_tempo(clip), "reset");
}

#[test]
fn the_numbers_open_on_what_they_are_and_a_typed_one_is_applied() {
    let (mut p, v, clip) = fx();
    let rate = SR as f64;
    assert_eq!(
        tp::perform(cmd::TRANSPOSE_CLIP, &mut p, &v, 0, 10),
        Some(Outcome::Field(Kind::ClipTranspose, clip))
    );
    assert_eq!(tp::field_text(&p, Kind::ClipTranspose, clip, rate), "0");
    assert_eq!(
        tp::field_text(&p, Kind::ClipTempo, clip, rate),
        "120",
        "the project's when unknown"
    );
    assert_eq!(tp::field_text(&p, Kind::ClipStretchLength, clip, rate), "2");
    assert_eq!(
        tp::commit(&mut p, Kind::ClipTranspose, clip, "3", rate),
        Outcome::Edited
    );
    assert_eq!(p.clip_transpose(clip), 3.0);
    assert_eq!(
        tp::commit(&mut p, Kind::ClipTranspose, clip, "x", rate),
        Outcome::Nothing,
        "not a number"
    );
    tp::commit(&mut p, Kind::ClipStretchLength, clip, "4", rate);
    assert!(
        (p.clip_stretch_ratio(clip) - 2.0).abs() < 1.0e-6,
        "{}",
        p.clip_stretch_ratio(clip)
    );
    tp::commit(&mut p, Kind::ClipTempo, clip, "100", rate);
    assert_eq!(p.clip_native_tempo(clip), 100.0);
    assert_eq!(tp::field_caption(Kind::ClipStretchTempo), "Stretch to BPM");
}

#[test]
fn the_submenu_says_what_it_cannot_do_and_what_the_clip_is_doing() {
    let (mut p, _, clip) = fx();
    let menu = |p: &Project, at| labels(&tp::menu(p, clip, true, at, 10));
    let before = menu(&p, 0);
    assert!(
        before.contains(&"Stretch to Tempo - set Clip Tempo first (off)".to_string()),
        "{before:?}"
    );
    assert!(
        before
            .contains(&"Add Warp Marker - put the playhead over this clip first (off)".to_string()),
        "{before:?}"
    );
    assert!(
        before.contains(&"Reset Time & Pitch (off)".to_string()),
        "untouched: {before:?}"
    );
    p.set_clip_transpose(clip, 2.0);
    let after = menu(&p, SR + 100);
    assert!(
        after.contains(&"Add Warp Marker at Playhead".to_string()),
        "{after:?}"
    );
    assert!(
        after.contains(&"[+2.00 st]".to_string()),
        "the state at the end: {after:?}"
    );
    // A looped clip cannot be stretched: the reason is in the label.
    p.set_clip_looped(clip, true);
    let looped = menu(&p, SR + 100);
    assert!(
        looped[0].starts_with("Follow Project Tempo - a looped clip"),
        "{looped:?}"
    );
}

/// The submenu's enabled states against C++ `ArrangementViewClipMenu.cpp` 164-216: every row but
/// the warp-marker rows (which use `can_warp`, deliberately wider in Rust) needs `canStretch`;
/// Follow Project Tempo and Preserve Formants need nothing else (not `one`).
#[test]
fn the_submenu_greys_every_row_a_clip_that_cannot_stretch_cannot_use() {
    let rows = |p: &Project, clip, one| {
        let MenuRow::Submenu { rows, .. } = tp::menu(p, clip, one, SR + 100, 10) else {
            panic!("a submenu");
        };
        rows.iter()
            .filter_map(|r| match r {
                MenuRow::Item { label, enabled, .. } => Some((label.clone(), *enabled)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (mut p, _, clip) = fx();
    p.set_clip_transpose(clip, 2.0);
    let on = |rows: &[(String, bool)], start: &str| {
        rows.iter().find(|(l, _)| l.starts_with(start)).unwrap().1
    };
    let can = rows(&p, clip, true);
    println!("clip that can stretch: {can:?}");
    for start in [
        "Follow Project Tempo",
        "Clip Tempo",
        "Stretch to Length",
        "Transpose",
        "Preserve Formants",
        "Add Warp Marker",
        "Reset Time & Pitch",
    ] {
        assert!(on(&can, start), "{start} is on: {can:?}");
    }
    // Several selected clips: the single-clip rows go, Follow and Formants stay (C++ `canStretch` only).
    let many = rows(&p, clip, false);
    println!("several selected: {many:?}");
    assert!(
        on(&many, "Follow Project Tempo") && on(&many, "Preserve Formants"),
        "{many:?}"
    );
    assert!(
        !on(&many, "Transpose") && !on(&many, "Stretch to Length"),
        "{many:?}"
    );

    p.set_clip_looped(clip, true);
    let cannot = rows(&p, clip, true);
    println!("clip that cannot stretch (looped): {cannot:?}");
    for start in [
        "Follow Project Tempo",
        "Clip Tempo",
        "Stretch to Length",
        "Transpose",
        "Preserve Formants",
        "Reset Time & Pitch",
    ] {
        assert!(
            !on(&cannot, start),
            "{start} is off for a looped clip: {cannot:?}"
        );
    }
}

/// Three audio clips on one track (`take0`..`take2`, each 2 s of a 10 s file), all selected, the
/// middle one the one the menu was opened over; the undo depth is cleared.
fn group() -> (Project, ViewState, [Uuid; 3]) {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    let track = p.add_track("One", Uuid::nil());
    let mut ids = Vec::new();
    for i in 0..3i64 {
        let file = format!("take{i}.wav");
        let id = p.add_clip(
            track,
            &ClipInput {
                name: format!("take{i}"),
                start: i * 3 * SR,
                length: 2 * SR,
                media: file.clone(),
                ..Default::default()
            },
            &file,
        );
        p.note_media_length(&file, Some(10 * SR));
        ids.push(id);
    }
    p.graph_mut().clear_history();
    let mut v = ViewState::default();
    v.select_clip(ids[0]);
    v.add_clip_to_selection(ids[1]);
    v.add_clip_to_selection(ids[2]);
    (p, v, [ids[0], ids[1], ids[2]])
}

fn depth(p: &Project) -> usize {
    p.graph().history_mark().depth
}

#[test]
fn a_key_on_a_group_still_does_nothing_but_the_menu_item_reaches_all() {
    let (mut p, v, c) = group();
    for id in [
        cmd::TOGGLE_FOLLOW_TEMPO,
        cmd::TOGGLE_CLIP_FORMANTS,
        cmd::RESET_CLIP_TIME_AND_PITCH,
        cmd::CLEAR_WARP_MARKERS,
    ] {
        assert_eq!(tp::perform(id, &mut p, &v, 0, 10), Some(Outcome::Nothing));
        assert!(tp::is_group_item(id));
    }
    assert_eq!(depth(&p), 0, "the keys changed nothing");
    assert!(!tp::is_group_item(cmd::TRANSPOSE_CLIP));
    assert!(tp::perform_menu(cmd::TRANSPOSE_CLIP, &mut p, &v, c[1]).is_none());
}

#[test]
fn follow_tempo_toggles_each_clip_of_the_selection_in_one_undo_step() {
    let (mut p, v, c) = group();
    // Each is toggled from its own state: the middle one already follows.
    p.set_clip_follow_tempo(c[1], true).unwrap();
    p.graph_mut().clear_history();
    let out = tp::perform_menu(cmd::TOGGLE_FOLLOW_TEMPO, &mut p, &v, c[1]);
    assert_eq!(out, Some(Outcome::Edited));
    let now: Vec<bool> = c.iter().map(|x| p.is_clip_following_tempo(*x)).collect();
    assert_eq!(now, [true, false, true], "each flipped from its own state");
    assert_eq!(depth(&p), 1, "one undo step for the group");
    p.undo();
    let back: Vec<bool> = c.iter().map(|x| p.is_clip_following_tempo(*x)).collect();
    assert_eq!(back, [false, true, false], "one undo takes all back");
}

#[test]
fn follow_tempo_with_one_refusing_clip_does_the_rest_and_says_why() {
    let (mut p, v, c) = group();
    p.graph_mut().set(c[2], key::LOOP_ENABLED, true); // a looped clip cannot follow
    p.graph_mut().clear_history();
    let out = tp::perform_menu(cmd::TOGGLE_FOLLOW_TEMPO, &mut p, &v, c[0]);
    let Some(Outcome::EditedRefused(title, why)) = out else {
        panic!("some done, one refused: {out:?}");
    };
    assert_eq!(title, "Follow Project Tempo");
    assert!(why.contains("loop"), "says why: {why}");
    let now: Vec<bool> = c.iter().map(|x| p.is_clip_following_tempo(*x)).collect();
    assert_eq!(now, [true, true, false], "the others went ahead");
    assert_eq!(depth(&p), 1, "still one undo step");
}

#[test]
fn preserve_formants_takes_the_clicked_clips_new_state_for_all() {
    let (mut p, v, c) = group();
    p.set_clip_preserve_formants(c[0], true);
    p.set_clip_preserve_formants(c[1], true);
    p.graph_mut().clear_history();
    // Clicked on c[2], which is off: everything goes ON, c[0] and c[1] stay on.
    tp::perform_menu(cmd::TOGGLE_CLIP_FORMANTS, &mut p, &v, c[2]);
    let now: Vec<bool> = c
        .iter()
        .map(|x| p.is_clip_preserving_formants(*x))
        .collect();
    assert_eq!(now, [true, true, true], "the clicked clip decided: on");
    assert_eq!(depth(&p), 1, "one undo step");
    // Clicked on c[0], which is on: everything goes OFF.
    tp::perform_menu(cmd::TOGGLE_CLIP_FORMANTS, &mut p, &v, c[0]);
    let now: Vec<bool> = c
        .iter()
        .map(|x| p.is_clip_preserving_formants(*x))
        .collect();
    assert_eq!(now, [false, false, false], "the clicked clip decided: off");
    assert_eq!(depth(&p), 2, "one more");
}

#[test]
fn reset_and_clear_warp_markers_reach_every_clip_in_one_step() {
    let (mut p, v, c) = group();
    for x in c {
        p.set_clip_transpose(x, 5.0);
        p.set_clip_preserve_formants(x, true);
        assert!(p.add_warp_marker_at_output(x, SR / 2) >= 0);
    }
    p.graph_mut().clear_history();
    let out = tp::perform_menu(cmd::CLEAR_WARP_MARKERS, &mut p, &v, c[1]);
    assert_eq!(out, Some(Outcome::Edited));
    let marks: Vec<usize> = c
        .iter()
        .map(|x| p.hand_placed_warp_marker_count(*x))
        .collect();
    assert_eq!(marks, [0, 0, 0], "no hand-placed markers left");
    assert_eq!(depth(&p), 1, "one undo step");
    let out = tp::perform_menu(cmd::RESET_CLIP_TIME_AND_PITCH, &mut p, &v, c[1]);
    assert_eq!(out, Some(Outcome::Edited));
    let semis: Vec<f64> = c.iter().map(|x| p.clip_transpose(*x)).collect();
    assert_eq!(semis, [0.0, 0.0, 0.0], "transposition reset on all");
    assert!(c.iter().all(|x| !p.is_clip_preserving_formants(*x)));
    assert_eq!(depth(&p), 2, "reset is one step too");
    p.undo();
    let semis: Vec<f64> = c.iter().map(|x| p.clip_transpose(*x)).collect();
    assert_eq!(semis, [5.0, 5.0, 5.0], "one undo brings all three back");
}

#[test]
fn a_clicked_clip_outside_the_selection_is_the_only_one_reached() {
    let (mut p, mut v, c) = group();
    v.set_selection(vec![c[0], c[1]], Vec::new());
    p.graph_mut().clear_history();
    tp::perform_menu(cmd::TOGGLE_CLIP_FORMANTS, &mut p, &v, c[2]);
    let now: Vec<bool> = c
        .iter()
        .map(|x| p.is_clip_preserving_formants(*x))
        .collect();
    assert_eq!(now, [false, false, true], "only the clicked one");
    assert_eq!(depth(&p), 1);
}

#[test]
fn a_group_whose_clips_all_refuse_is_a_refusal_and_not_an_undo_step() {
    let (mut p, v, c) = group();
    for x in c {
        p.graph_mut().set(x, key::LOOP_ENABLED, true);
    }
    p.graph_mut().clear_history();
    let out = tp::perform_menu(cmd::TOGGLE_FOLLOW_TEMPO, &mut p, &v, c[0]);
    let Some(Outcome::Refused(_, why)) = out else {
        panic!("all refused: {out:?}");
    };
    assert_eq!(why.lines().count(), 1, "one line, no repeats: {why}");
    assert_eq!(depth(&p), 0, "nothing to undo");
}
