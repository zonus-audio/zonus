//! Tab in a name field (C++ `renameNext`): the next name of the same kind, and the end is the end.

use zonus_app_core::name_tab::{next_clip, next_index, step};
use zonus_box::Uuid;
use zonus_model::midi_clip::MidiClip;
use zonus_model::project::{ClipInput, Project};
use zonus_model::tempo_map::PPQN;

const SR: i64 = 48000;

#[test]
fn tab_steps_along_a_list_and_stops_at_its_ends() {
    let order = ['a', 'b', 'c'];
    assert_eq!(step(&order, 'a', true), Some('b'));
    assert_eq!(step(&order, 'b', false), Some('a'));
    assert_eq!(step(&order, 'c', true), None, "the end is the end");
    assert_eq!(step(&order, 'a', false), None);
    assert_eq!(step(&order, 'z', true), None, "not in the list");
    assert_eq!(next_index(3, 1, true), Some(2));
    assert_eq!(next_index(3, 2, true), None);
    assert_eq!(next_index(0, 0, false), None);
}

#[test]
fn a_clips_next_name_is_its_tracks_next_clip_in_time_audio_and_midi_alike() {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    let track = p.add_track("One", Uuid::nil());
    let other = p.add_track("Two", Uuid::nil());
    let audio = |p: &mut Project, track, start| {
        let input = ClipInput {
            name: "take".into(),
            start,
            length: SR,
            media: "take.wav".into(),
            ..Default::default()
        };
        p.add_clip(track, &input, "take.wav")
    };
    // Added out of time order: the late one first. 120 BPM: a beat is half a second.
    let late = audio(&mut p, track, 6 * SR);
    let early = audio(&mut p, track, 0);
    let elsewhere = audio(&mut p, other, 3 * SR);
    let mut m = MidiClip::default();
    m.timeline_start_tick = 4 * i64::from(PPQN); // 2 s
    m.window_length_ticks = 2 * i64::from(PPQN);
    let midi = p.add_midi_clip_box(track, &m);

    assert_eq!(next_clip(&p, early, true), Some((midi, track)));
    assert_eq!(next_clip(&p, midi, true), Some((late, track)));
    assert_eq!(next_clip(&p, late, false), Some((midi, track)));
    assert_eq!(
        next_clip(&p, late, true),
        None,
        "the last clip of its track"
    );
    assert_eq!(next_clip(&p, elsewhere, true), None, "alone on its track");
}
