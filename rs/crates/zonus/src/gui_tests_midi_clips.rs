//! A MIDI clip's own menu items and MIDI saved as files, driven as the app is: fades as a share
//! of the clip, its level in steps, Save as MIDI File / Save Track / Export through the save
//! dialog, and Glue Clips on MIDI clips.

use super::*;
use zonus_app_core::clip_menu as cm;

#[test]
fn a_midi_clips_menu_fades_and_levels_it_and_its_notes_save_as_a_file() {
    let Some((dir, copy)) = corpus_copy("midi-instrument.zproj", "midiclip") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let c = scene
        .clips
        .iter()
        .find(|c| c.kind == zonus_app_core::arrangement::ClipKind::Midi && c.w > 60.0)
        .expect("a MIDI clip on screen")
        .clone();
    // Its body, low and left of its loop switch.
    f.h.right_click(zonus_ui::Point::new(
        o.x + c.x + 20.0,
        o.y + c.y + c.h * 0.6,
    ));
    f.deliver();
    assert_eq!(f.app.menu_hit.map(|h| h.id), Some(c.id), "its menu is open");
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();

    let clip = |f: &Fixture| f.app.session.project.midi_clip(c.id).unwrap();
    let before = clip(&f);
    // The menu as the right-click left it, for each choice.
    let choose = |f: &mut Fixture, id: u32| {
        f.app.menu_hit = Some(zonus_app_core::clip_hit::ClipHit {
            id: c.id,
            kind: zonus_app_core::arrangement::ClipKind::Midi,
            zone: zonus_app_core::clip_hit::ClipZone::Body,
            track: 0,
            neighbor: None,
        });
        f.with(|a, h| a.lane_menu(h.ui(), id));
    };
    choose(&mut f, cm::MIDI_FADE_IN + 3); // 1/4
    let after = clip(&f);
    assert_eq!(
        (after.fade_in_ticks, after.fade_out_ticks),
        (before.window_length_ticks / 4, 0),
        "a quarter of its own length in, none out"
    );
    choose(&mut f, cm::MIDI_LEVEL); // +6 dB
    let gain = clip(&f).gain;
    let want = before.gain * 10f32.powf(6.0 / 20.0);
    assert!((gain - want).abs() < 1e-4, "+6 dB: {gain} vs {want}");

    // The selected clip saved: the dialog answers a path without the extension, which is added.
    f.app.view.select_clip(c.id);
    f.s.saves.push_back(dir.join("riff"));
    f.command(commands::SAVE_MIDI_CLIPS);
    let bytes = std::fs::read(dir.join("riff.mid")).expect("written, as .mid");
    assert_eq!(&bytes[..4], b"MThd", "a Standard MIDI File");
    assert!(
        f.s.alerts.is_empty(),
        "{:?}",
        f.s.alerts.last().map(|a| a.text.clone())
    );

    // Every track's: one file.
    f.s.saves.push_back(dir.join("all.mid"));
    f.command(commands::EXPORT_MIDI_FILE);
    assert!(dir.join("all.mid").is_file(), "the project's MIDI exported");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exporting_midi_where_nothing_plays_is_greyed_and_asks_for_no_file() {
    // C++ `exportMidiFile`'s `setActive (anyMidi)`: no MIDI clip anywhere, nothing to run.
    let mut f = Fixture::new();
    assert!(!f.app.command_enabled(commands::EXPORT_MIDI_FILE));
    f.command(commands::EXPORT_MIDI_FILE);
    assert!(f.s.alerts.is_empty(), "nothing asked, nothing said");
}

#[test]
fn glue_makes_one_midi_clip_of_the_selected_ones_in_one_undo_step() {
    use zonus_model::midi_clip::{MidiClip, Note};
    use zonus_model::tempo_map::PPQN;
    let beat = i64::from(PPQN);
    let mut f = Fixture::new();
    f.command(commands::ADD_TRACK);
    let p = &mut f.app.session.project;
    let track = (p.tracks().into_iter())
        .find(|t| p.caps(*t).is_some_and(|c| c.allows_clips()))
        .unwrap();
    let clip = |at: i64, key: i32| {
        let mut c = MidiClip::default();
        c.timeline_start_tick = at;
        c.window_length_ticks = 4 * beat;
        c.add_note(Note {
            start_tick: 0,
            length_ticks: beat,
            note_number: key,
            velocity: 100,
            channel: 1,
        });
        c
    };
    let a = p.add_midi_clip_box(track, &clip(0, 60));
    let b = p.add_midi_clip_box(track, &clip(8 * beat, 64));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let depth = |f: &Fixture| f.app.session.project.graph().history_mark().depth;

    f.app.view.select_clips(vec![a, b]);
    let d = depth(&f);
    f.command(commands::GLUE_CLIPS);
    let p = &f.app.session.project;
    let ids = p.midi_clip_ids(track);
    let glued = p.midi_clip(ids[0]).unwrap();
    let keys: Vec<(i64, i32)> = (glued.notes().iter())
        .map(|n| (n.start_tick, n.note_number))
        .collect();
    println!(
        "{} clip(s), length {}, notes {keys:?}",
        ids.len(),
        glued.window_length_ticks
    );
    assert_eq!(ids.len(), 1, "one clip of two");
    assert_eq!(
        glued.window_length_ticks,
        12 * beat,
        "both spans and the gap"
    );
    assert_eq!(keys, [(0, 60), (8 * beat, 64)], "each note where it played");
    assert_eq!(
        f.app.view.selected_clips(),
        [ids[0]],
        "the glued clip selected"
    );
    assert_eq!(depth(&f), d + 1, "one undo step");
    f.command(commands::UNDO);
    assert_eq!(f.app.session.project.midi_clip_ids(track), [a, b], "undone");
}
