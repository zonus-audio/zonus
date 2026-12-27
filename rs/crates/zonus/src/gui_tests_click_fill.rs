//! Edit > Clip > Fill with Click driven as the app is: the dialog over the lanes for the selected
//! MIDI clip, offering the Metronome to its track that has no instrument; Fill writes a note per
//! beat of the clip from the user's metronome voice as one undo step, and says so when the
//! Metronome cannot be made; with nothing selected it opens nothing.

use super::*;

#[test]
fn fill_with_click_writes_a_note_per_beat_and_says_when_no_metronome_plays_it() {
    let mut f = Fixture::new();
    f.command(commands::FILL_CLIP_WITH_CLICK);
    assert!(f.app.click_fill.is_none(), "nothing selected: no dialog");

    let track = f
        .app
        .session
        .project
        .add_track("Click", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.command(commands::ADD_MIDI_CLIP);
    let clip = *f
        .app
        .view
        .selected_clips()
        .first()
        .expect("the new clip, selected");
    let p = &f.app.session.project;
    assert!(p.midi_clip(clip).unwrap().notes().is_empty());
    assert_eq!(p.tracks_without_instrument(&[clip]), [track]);

    f.command(commands::FILL_CLIP_WITH_CLICK);
    assert_eq!(
        f.app.click_fill.as_deref(),
        Some(&[clip][..]),
        "the dialog is for it"
    );
    assert!(
        f.h.access()
            .find(Role::Dialog, Some("Fill with Click"))
            .is_some()
    );
    assert!(
        f.h.access()
            .find(
                Role::Switch,
                Some("Add the Metronome so the track plays the click")
            )
            .is_some(),
        "the offer, for the one track without an instrument"
    );
    f.h.click_on(Role::Button, Some("Fill"));
    f.deliver();
    assert!(f.app.click_fill.is_none());
    assert!(
        f.h.access()
            .find(Role::Dialog, Some("Fill with Click"))
            .is_none(),
        "closed"
    );

    let p = &f.app.session.project;
    let c = p.midi_clip(clip).unwrap();
    // Four bars of 4/4 at a click per beat: sixteen notes, the downbeats on their own note.
    assert_eq!(c.notes().len(), 16, "{:?}", c.notes());
    let voice = zonus_app_core::click_fill::initial(&f.app.model.settings).voice;
    let downbeats = c
        .notes()
        .iter()
        .filter(|n| n.note_number == voice.notes[0])
        .count();
    assert_eq!(downbeats, 4, "one per bar");
    // The Metronome is made by the device library, which a test does not load: the status says
    // so rather than leaving a click nobody hears unexplained.
    assert_eq!(zonus_app_core::click_fill::metronomes(p), 0);
    let status = f.status();
    assert_eq!(
        status,
        zonus_app_core::click_fill::filled_text(1, true),
        "the missing Metronome is said"
    );

    // One undo step.
    f.command(commands::UNDO);
    let p = &f.app.session.project;
    assert!(
        p.midi_clip(clip).unwrap().notes().is_empty(),
        "one undo step"
    );

    // From the clip's own menu: a right-click on it, then its item.
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let c = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view)
        .clips
        .into_iter()
        .find(|c| c.id == clip)
        .expect("the clip on screen");
    f.h.right_click(zonus_ui::Point::new(
        o.x + c.x + 20.0,
        o.y + c.y + c.h * 0.6,
    ));
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Fill with Click"));
    f.deliver();
    assert_eq!(
        f.app.click_fill.as_deref(),
        Some(&[clip][..]),
        "the dialog, for the clip clicked"
    );
    f.h.click_on(Role::Button, Some("Fill"));
    f.deliver();
    let notes = f.app.session.project.midi_clip(clip).unwrap().notes().len();
    assert_eq!(notes, 16, "filled from its menu");
}

#[test]
fn add_click_track_makes_a_click_track_over_the_song_or_says_why_not() {
    let mut f = Fixture::new();
    // Without the device library nothing can play the click: it says so, and adds nothing.
    let before = f.app.session.project.tracks().len();
    if super::fx::device_bundle().is_none() {
        f.command(commands::ADD_CLICK_TRACK);
        assert_eq!(
            f.app.session.project.tracks().len(),
            before,
            "nothing added"
        );
        let said = f.s.alerts.last().map(|a| a.title.clone());
        assert_eq!(said.as_deref(), Some("No click track"));
        println!("SKIPPED the click track itself: no device bundle");
        return;
    }
    let bundle = super::fx::device_bundle().unwrap();
    f.app
        .audio
        .use_device_bundle(&bundle)
        .expect("the bundle opens");
    // The project is given the library's catalog when the engine takes it, as at start.
    f.app.adopt_engine().unwrap();
    f.command(commands::ADD_CLICK_TRACK);
    assert!(
        f.s.alerts.is_empty(),
        "{:?}",
        f.s.alerts.last().map(|a| a.text.clone())
    );
    let p = &f.app.session.project;
    let track = f
        .app
        .view
        .selected_track()
        .expect("the click track selected");
    assert_eq!(p.track_name(track), "Click");
    assert!(!p.master_send(track), "kept out of the master");
    assert_eq!(p.effect_ids(track).len(), 1, "the Metronome on it");
    assert_eq!(
        p.midi_clip_ids(track).len(),
        1,
        "a click clip over the song"
    );
}
