//! The clip commands and the clip menu (C++ `ArrangementViewCommands`, `ArrangementViewClipMenu`):
//! what each does to the selection and the project, each as one undo step.

use zonus_app_core::arrangement::ClipKind;
use zonus_app_core::clip_commands as cc;
use zonus_app_core::clip_hit::{ClipHit, ClipZone};
use zonus_app_core::clip_menu::{self, MenuRow};
use zonus_app_core::commands;
use zonus_app_core::menu_rows::RowDecor;
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::midi_clip::MidiClip;
use zonus_model::project::{ClipInput, Project};
use zonus_model::tempo_map::PPQN;

const SR: i64 = 48000;

/// Two tracks at 120 BPM: an audio clip on the first from 1 s to 3 s, a MIDI clip of one bar on
/// the second at 4 s.
struct Fx {
    p: Project,
    v: ViewState,
    first: Uuid,
    second: Uuid,
    clip: Uuid,
    midi: Uuid,
}

fn fx() -> Fx {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    let first = p.add_track("One", Uuid::nil());
    let second = p.add_track("Two", Uuid::nil());
    let clip = p.add_clip(
        first,
        &ClipInput {
            name: "take".into(),
            start: SR,
            length: 2 * SR,
            media: "take.wav".into(),
            ..Default::default()
        },
        "take.wav",
    );
    // What the engine reports when it opens the file: only audio it knows is copied.
    p.note_media_length("take.wav", Some(10 * SR));
    let mut m = MidiClip::default();
    m.timeline_start_tick = 8 * i64::from(PPQN);
    m.window_length_ticks = 4 * i64::from(PPQN);
    let midi = p.add_midi_clip_box(second, &m);
    p.graph_mut().clear_history();
    let mut v = ViewState::default();
    v.set_meter_map(p.meter_map());
    Fx {
        p,
        v,
        first,
        second,
        clip,
        midi,
    }
}

fn count(p: &Project) -> (usize, usize) {
    let audio = p.tracks().iter().map(|t| p.clip_ids(*t).len()).sum();
    let midi = p.tracks().iter().map(|t| p.midi_clip_ids(*t).len()).sum();
    (audio, midi)
}

#[test]
fn delete_and_duplicate_take_both_kinds_in_one_undo_step() {
    let mut f = fx();
    f.v.set_selection(vec![f.clip, f.midi], Vec::new());
    assert!(cc::duplicate_selection(&mut f.p, &mut f.v));
    assert_eq!(count(&f.p), (2, 2));
    assert_eq!(f.v.selected_clips().len(), 2, "the copies are selected");
    assert!(
        !f.v.is_clip_selected(f.clip) && !f.v.is_clip_selected(f.midi),
        "not the originals"
    );
    let copy = f.p.clip_ids(f.first)[1];
    let tc = f.p.time_conv();
    assert_eq!(
        boxtime::start(f.p.graph().get_box(copy).unwrap(), &tc),
        3 * SR,
        "back to back after the original"
    );
    f.p.undo();
    assert_eq!(count(&f.p), (1, 1), "one undo takes both kinds back");

    f.v.set_selection(vec![f.clip, f.midi], Vec::new());
    assert!(cc::delete_selection(&mut f.p, &mut f.v, 0));
    assert_eq!(count(&f.p), (0, 0));
    assert!(f.v.selected_clips().is_empty());
    f.p.undo();
    assert_eq!(count(&f.p), (1, 1), "one undo brings both back");
}

#[test]
fn split_cuts_the_selection_at_the_playhead_or_the_clip_under_it_on_the_selected_track() {
    let mut f = fx();
    // Nothing selected: the clip under the playhead on the selected track.
    f.v.select_track(Some(f.first));
    assert!(cc::split_at(&mut f.p, &mut f.v, 2 * SR, 1));
    let ids = f.p.clip_ids(f.first);
    assert_eq!(ids.len(), 2);
    let right = *ids.iter().find(|id| **id != f.clip).unwrap();
    assert_eq!(f.v.selected_clips(), [right], "mode 1 keeps the right half");
    let tc = f.p.time_conv();
    let win = |p: &Project, id| {
        let b = p.graph().get_box(id).unwrap();
        (
            boxtime::start(b, &tc),
            boxtime::offset(b, &tc),
            boxtime::length(b, &tc),
        )
    };
    assert_eq!(win(&f.p, f.clip), (SR, 0, SR));
    assert_eq!(
        win(&f.p, right),
        (2 * SR, SR, SR),
        "the right half plays on where it was"
    );

    // A selected MIDI clip the playhead is inside: its right half joins the selection.
    f.v.select_clip(f.midi);
    assert!(cc::split_at(&mut f.p, &mut f.v, 5 * SR, 1));
    assert_eq!(f.p.midi_clip_ids(f.second).len(), 2);
    assert_eq!(f.v.selected_clips().len(), 2);
    // Nowhere to cut: nothing happens.
    f.v.clear_clip_selection();
    assert!(!cc::split_at(&mut f.p, &mut f.v, 30 * SR, 1));
}

#[test]
fn cut_copies_and_paste_lays_it_out_at_the_playhead_on_the_selected_track() {
    let mut f = fx();
    let order = [0, 1];
    f.v.select_clip(f.clip);
    let board = cc::cut(&mut f.p, &mut f.v, &order, 0).expect("something to cut");
    assert_eq!(count(&f.p).0, 0, "cut removes it");
    f.v.select_track(Some(f.second));
    assert!(cc::paste(&mut f.p, &mut f.v, &board, 6 * SR, &order, 0));
    let pasted = f.p.clip_ids(f.second);
    assert_eq!(pasted.len(), 1, "on the selected track");
    let tc = f.p.time_conv();
    assert_eq!(
        boxtime::start(f.p.graph().get_box(pasted[0]).unwrap(), &tc),
        6 * SR,
        "at the playhead"
    );
    assert_eq!(f.v.selected_clips(), pasted.as_slice());
    assert!(
        cc::copy(&f.p, &ViewState::default(), &order).is_none(),
        "nothing selected, nothing copied"
    );
}

#[test]
fn select_all_takes_every_clip_of_either_kind() {
    let mut f = fx();
    assert!(cc::select_all(&f.p, &mut f.v));
    let mut got = f.v.selected_clips().to_vec();
    got.sort();
    let mut want = vec![f.clip, f.midi];
    want.sort();
    assert_eq!(got, want);
    cc::deselect_all(&mut f.v);
    assert!(f.v.selected_clips().is_empty());
}

fn labels(rows: &[MenuRow]) -> Vec<String> {
    rows.iter()
        .filter_map(|r| match r {
            MenuRow::Item { label, .. } => Some(label.clone()),
            MenuRow::Submenu { title, .. } => Some(format!("{title} >")),
            MenuRow::Header(h) => Some(format!("[{h}]")),
            MenuRow::Separator => None,
        })
        .collect()
}

fn hit(id: Uuid, kind: ClipKind, zone: ClipZone, track: usize) -> ClipHit {
    ClipHit {
        id,
        kind,
        zone,
        track,
        neighbor: None,
    }
}

#[test]
fn the_clip_menu_offers_the_commands_and_the_clips_own_items() {
    let f = fx();
    let h = hit(f.clip, ClipKind::Audio, ClipZone::Body, 0);
    let rows = clip_menu::clip_menu(&f.p, &f.v, &h, false, None);
    assert_eq!(
        labels(&rows),
        [
            "[take]",
            "Fade In Shape >",
            "Fade Out Shape >",
            "Split at Playhead",
            "Quantize Start to Grid",
            "Duplicate",
            "Glue Clips",
            "Explode to Tracks",
            "Cut",
            "Copy",
            "Delete",
            "Rename",
            "Reverse",
            "Loop",
            "Mute",
            "Convert to Comp",
            "Clip Colour >",
            "Remove Fades",
            "Normalize",
            "Detect Tempo from Clip",
            "Detect Bars (auto downbeats)",
            "Align Bars to Playhead",
            "Detect Beat Grid (follow tempo)",
            "Waveform >",
            "Reset Gain",
        ]
    );
    assert!(
        rows.contains(&MenuRow::Item {
            id: commands::DELETE_CLIPS.0,
            label: "Delete".into(),
            enabled: true,
            checked: None,
            decor: None,
        }),
        "a structural item IS the command"
    );
    // On the fade-in corner: that fade's shapes, the current one ticked.
    let rows = clip_menu::clip_menu(
        &f.p,
        &f.v,
        &hit(f.clip, ClipKind::Audio, ClipZone::FadeIn, 0),
        false,
        None,
    );
    assert_eq!(labels(&rows)[..3], ["[Fade In]", "Linear", "Equal Power"]);
    assert!(
        rows.contains(&MenuRow::Item {
            id: clip_menu::FADE_IN_SHAPE + 1,
            label: "Equal Power".into(),
            enabled: true,
            checked: Some(true),
            decor: Some(RowDecor::Curve {
                shape: 1,
                rising: true
            }),
        }),
        "equal power is a clip's default, its curve beside it rising"
    );
    // On the fade-out corner, the same five falling (C++ `addFadeCurveItems (.., false)`).
    let rows = clip_menu::clip_menu(
        &f.p,
        &f.v,
        &hit(f.clip, ClipKind::Audio, ClipZone::FadeOut, 0),
        false,
        None,
    );
    let decor: Vec<_> = (rows.iter())
        .filter_map(|r| match r {
            MenuRow::Item {
                decor: Some(RowDecor::Curve { shape, rising }),
                ..
            } => Some((*shape, *rising)),
            _ => None,
        })
        .collect();
    assert_eq!(decor, (0..5).map(|s| (s, false)).collect::<Vec<_>>());
    // The icon's points are the shape's gain: S-Curve rising, halfway at the middle.
    let s = clip_menu::curve_points(2, true, 16);
    println!("S-curve rising: {s:?}");
    assert_eq!((s[0], s[16]), ((0.0, 0.0), (1.0, 1.0)));
    assert!((s[8].1 - 0.5).abs() < 1.0e-6 && s[4].1 < 0.25, "{:?}", s[4]);
    let falling = clip_menu::curve_points(3, false, 16);
    assert_eq!(
        (falling[0].1, falling[16].1),
        (1.0, 0.0),
        "a fade out falls"
    );
}

#[test]
fn a_clip_item_acts_on_the_selection_it_was_chosen_in_as_one_undo_step() {
    let mut f = fx();
    f.v.set_selection(vec![f.clip, f.midi], Vec::new());
    let h = hit(f.clip, ClipKind::Audio, ClipZone::Body, 0);
    assert!(clip_menu::perform(&mut f.p, &f.v, &h, clip_menu::MUTE));
    let muted = |p: &Project| {
        (
            p.graph()
                .get_box(f.clip)
                .unwrap()
                .get(zonus_model::schema::key::MUTED)
                .to_bool(),
            p.midi_clip(f.midi).unwrap().muted,
        )
    };
    assert_eq!(muted(&f.p), (true, true), "both kinds");
    f.p.undo();
    assert_eq!(muted(&f.p), (false, false), "one undo step");

    // A fade shape reaches only the clicked one's kind, and keeps each clip's own length.
    f.p.set_clip_fade_in(f.clip, SR / 4, 1);
    assert!(clip_menu::perform(
        &mut f.p,
        &f.v,
        &h,
        clip_menu::FADE_IN_SHAPE + 2
    ));
    let b = f.p.graph().get_box(f.clip).unwrap();
    assert_eq!(b.get(zonus_model::schema::key::FADE_IN_CURVE).to_int(), 2);
    assert_eq!(boxtime::fade_in(b, &f.p.time_conv()), SR / 4);

    // A colour from the palette, then back to the track's.
    assert!(clip_menu::perform(
        &mut f.p,
        &f.v,
        &h,
        clip_menu::COLOUR + 1
    ));
    assert_eq!(
        f.p.graph()
            .get_box(f.clip)
            .unwrap()
            .get(zonus_model::schema::key::COLOUR)
            .to_int() as u32,
        clip_menu::CLIP_PALETTE[1].0
    );
    assert_eq!(
        f.p.midi_clip(f.midi).unwrap().colour,
        clip_menu::CLIP_PALETTE[1].0
    );
    assert!(clip_menu::perform(
        &mut f.p,
        &f.v,
        &h,
        clip_menu::COLOUR_DEFAULT
    ));
    assert_eq!(f.p.midi_clip(f.midi).unwrap().colour, 0);
}

#[test]
fn loop_off_shortens_a_clip_to_its_source_in_one_undo_step() {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    let track = p.add_track("One", Uuid::nil());
    let input = ClipInput {
        name: "take".into(),
        start: 0,
        length: 2 * SR,
        offset: SR / 2,
        media: "take.wav".into(),
        ..Default::default()
    };
    let clip = p.add_clip(track, &input, "take.wav");
    p.note_media_length("take.wav", Some(3 * SR));
    assert!(cc::toggle_clip_loop(&mut p, clip), "looped");
    let tc = p.time_conv();
    let len = |p: &Project| boxtime::length(p.graph().get_box(clip).unwrap(), &tc);
    p.trim_clip(clip, 0, SR / 2, 6 * SR); // a looped clip may run on
    p.graph_mut().clear_history();
    assert!(cc::toggle_clip_loop(&mut p, clip), "unlooped");
    assert_eq!(len(&p), 3 * SR - SR / 2, "the source from the offset on");
    p.undo();
    assert_eq!(len(&p), 6 * SR, "one undo step puts back the length");
    assert!(
        p.graph()
            .get_box(clip)
            .unwrap()
            .get(zonus_model::schema::key::LOOP_ENABLED)
            .to_bool(),
        "and the loop"
    );
}

#[test]
fn a_mixed_selection_puts_each_kinds_items_under_its_name_and_either_click_builds_it() {
    let mut f = fx();
    f.v.select_clips(vec![f.clip, f.midi]);
    // Clicking the MIDI clip builds the audio side's menu, on a selected audio clip's body.
    let midi_hit = hit(f.midi, ClipKind::Midi, ClipZone::Body, 1);
    let h = clip_menu::menu_hit(&f.p, &f.v, midi_hit);
    assert_eq!(
        (h.id, h.kind, h.zone),
        (f.clip, ClipKind::Audio, ClipZone::Body)
    );
    let rows = clip_menu::clip_menu(&f.p, &f.v, &h, false, None);
    let l = labels(&rows);
    assert!(
        l.contains(&"Audio Clip >".into()) && l.contains(&"MIDI Clip >".into()),
        "{l:?}"
    );
    assert!(
        !l.contains(&"Normalize".into()),
        "audio's own items moved under its name: {l:?}"
    );
    // A MIDI item from that menu reaches the MIDI clip, though the menu was built on audio.
    assert!(clip_menu::perform(
        &mut f.p,
        &f.v,
        &h,
        clip_menu::MIDI_LEVEL
    ));
    let g = f.p.midi_clip(f.midi).unwrap().gain;
    assert!(
        (g - 1.0).abs() > 1.0e-3,
        "the MIDI clip's level changed: {g}"
    );
    // One kind selected: no submenus, and a MIDI hit is its own.
    f.v.select_clips(vec![f.clip]);
    let l = labels(&clip_menu::clip_menu(
        &f.p,
        &f.v,
        &hit(f.clip, ClipKind::Audio, ClipZone::Body, 0),
        false,
        None,
    ));
    assert!(!l.contains(&"Audio Clip >".into()) && l.contains(&"Normalize".into()));
    f.v.select_clips(vec![f.midi]);
    assert_eq!(clip_menu::menu_hit(&f.p, &f.v, midi_hit), midi_hit);
}

#[test]
fn a_midi_clip_menu_offers_only_the_structural_items_a_midi_clip_takes() {
    let mut f = fx();
    let mut m = MidiClip::default();
    m.timeline_start_tick = 16 * i64::from(PPQN);
    m.window_length_ticks = 4 * i64::from(PPQN);
    let other = f.p.add_midi_clip_box(f.second, &m);
    // Two MIDI clips selected, so Glue is enabled.
    f.v.select_clips(vec![f.midi, other]);
    let l = labels(&clip_menu::clip_menu(
        &f.p,
        &f.v,
        &hit(f.midi, ClipKind::Midi, ClipZone::Body, 1),
        false,
        None,
    ));
    println!("MIDI clip menu: {l:?}");
    for kept in [
        "Split at Playhead",
        "Duplicate Clips",
        "Cut Clips",
        "Copy Clips",
        "Delete Clips",
        "Glue Clips",
    ] {
        assert!(l.contains(&kept.into()), "{kept} missing: {l:?}");
    }
    for dropped in ["Explode to Tracks", "Quantize Starts to Grid"] {
        assert!(!l.contains(&dropped.into()), "{dropped} offered: {l:?}");
    }
}

#[test]
fn glue_takes_the_selected_midi_clips_on_the_first_ones_track() {
    let mut f = fx();
    let mut m = MidiClip::default();
    m.timeline_start_tick = 16 * i64::from(PPQN);
    m.window_length_ticks = 4 * i64::from(PPQN);
    let other = f.p.add_midi_clip_box(f.second, &m);
    f.p.graph_mut().clear_history();
    // The audio clip is Glue's audio half (the app renders it); this half leaves it alone.
    f.v.select_clips(vec![f.clip, f.midi, other]);
    let glued = cc::glue_midi_selection(&mut f.p, &f.v);
    let g = f.p.midi_clip(glued).expect("a glued clip");
    println!(
        "glued at {} for {}; counts {:?}",
        g.timeline_start_tick,
        g.window_length_ticks,
        count(&f.p)
    );
    assert_eq!(
        (g.timeline_start_tick, g.window_length_ticks),
        (8 * i64::from(PPQN), 12 * i64::from(PPQN)),
        "the first's start to the second's end"
    );
    assert_eq!(
        count(&f.p),
        (1, 1),
        "two MIDI clips became one, the audio kept"
    );
    f.p.undo();
    assert_eq!(count(&f.p), (1, 2), "one undo step");
    f.v.select_clips(vec![f.midi]);
    assert!(
        cc::glue_midi_selection(&mut f.p, &f.v).is_nil(),
        "one MIDI clip is nothing to glue"
    );
}
