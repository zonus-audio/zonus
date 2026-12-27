//! The audio half of `ProjectMidiClips.cpp`: duplicate, and the clipboard audio and MIDI share.

use zonus_box::Uuid;
use zonus_model::midi_clip::MidiClip;
use zonus_model::project::{ClipInput, Project};
use zonus_model::schema::key;

fn audio(p: &mut Project, track: Uuid, start: i64, length: i64, media: &str) -> Uuid {
    let c = p.add_clip(
        track,
        &ClipInput {
            name: media.into(),
            start,
            length,
            media: media.into(),
            ..ClipInput::default()
        },
        "",
    );
    p.note_media_length(media, Some(10 * length));
    c
}

#[test]
fn a_duplicate_plays_the_same_audio_back_to_back() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let a = audio(&mut p, t, 1000, 500, "a.wav");
    p.set_clip_reversed(a, true);
    let made = p.duplicate_clips(&[a]);
    assert_eq!(made.len(), 1);
    let b = p.graph().get_box(made[0]).unwrap();
    assert!(b.get(key::MEDIA).to_text() == "a.wav" && b.get(key::REVERSED).to_bool());
    assert_eq!(p.clip_ids(t).len(), 2);
    p.undo();
    assert_eq!(p.clip_ids(t).len(), 1, "one step");
    p.note_media_length("a.wav", None);
    assert!(p.duplicate_clips(&[a]).is_empty(), "no audio, no copy");
}

#[test]
fn copy_and_paste_keep_the_shape_of_the_set() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let u = p.add_track("U", Uuid::nil());
    let w = p.add_track("W", Uuid::nil());
    let a = audio(&mut p, t, 48_000, 1000, "a.wav");
    let mut m = MidiClip::default();
    m.timeline_start_tick = 1920; // two beats at 120 bpm: one second
    let mc = p.add_midi_clip_box(u, &m);
    let set = p.snapshot_clips(&[a, mc], &[]);
    assert_eq!(set.len(), 2);
    assert!(
        set.iter().all(|c| c.rel_start == 0),
        "both start at one second"
    );
    assert_eq!(set.iter().map(|c| c.rel_track).collect::<Vec<_>>(), [0, 1]);

    let made = p.paste_clips(1, 96_000, &set, 0, &[]);
    assert_eq!(made.len(), 2);
    assert_eq!(
        p.clip_ids(u).len(),
        1,
        "the audio row lands on the anchor's track"
    );
    assert_eq!(
        p.midi_clip(made[1]).unwrap().timeline_start_tick,
        3840,
        "and the MIDI one a row below, two seconds in"
    );
    assert_eq!(p.track_of_midi_clip(made[1]), w);
    p.undo();
    assert!(p.clip_ids(u).is_empty(), "one step");

    p.paste_clips(0, 0, &set, 1, &[]);
    assert_eq!(
        p.graph()
            .get_box(a)
            .unwrap()
            .get(key::START_SEC)
            .to_double(),
        1.0 + 1000.0 / 48_000.0,
        "ripple moved the audio after the anchor by the span"
    );
}

/// A copy-drag's drop (`copy_clips_by`): an audio and a MIDI clip copied a second later and a row
/// down, keeping the set's shape, the originals where they were; one undo step.
#[test]
fn a_copy_drag_lays_the_set_out_where_it_was_dragged_and_keeps_the_originals() {
    let mut p = Project::new();
    p.set_sample_rate(48_000.0);
    let t = p.add_track("T", Uuid::nil());
    let u = p.add_track("U", Uuid::nil());
    let w = p.add_track("W", Uuid::nil());
    let a = audio(&mut p, t, 48_000, 1000, "a.wav");
    let mut m = MidiClip::default();
    m.timeline_start_tick = 1920; // one second at 120 bpm
    let mc = p.add_midi_clip_box(u, &m);
    p.graph_mut().clear_history();

    let made = p.copy_clips_by(&[a, mc], 48_000, 1, &[]);
    let tc = p.time_conv();
    let start = |id| zonus_model::boxtime::start(p.graph().get_box(id).unwrap(), &tc);
    println!(
        "copies {made:?}; T {:?} U {:?} W {:?}",
        p.clip_ids(t),
        p.clip_ids(u),
        p.midi_clip_ids(w)
    );
    assert_eq!(made.len(), 2);
    assert_eq!(
        (p.clip_ids(t), start(a)),
        (vec![a], 48_000),
        "the audio left in place"
    );
    assert_eq!(p.midi_clip_ids(u), [mc], "the MIDI left in place");
    let copied_audio = p.clip_ids(u);
    assert_eq!(copied_audio.len(), 1, "the audio's copy a row down");
    assert_eq!(start(copied_audio[0]), 96_000, "and a second later");
    let copied_midi = p.midi_clip_ids(w);
    assert_eq!(copied_midi.len(), 1, "the MIDI's copy a row down");
    assert_eq!(
        p.midi_clip(copied_midi[0]).unwrap().timeline_start_tick,
        3840
    );
    p.undo();
    assert!(
        p.clip_ids(u).is_empty() && p.midi_clip_ids(w).is_empty(),
        "one undo step"
    );
}
