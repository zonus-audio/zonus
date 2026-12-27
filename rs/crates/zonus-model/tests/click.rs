//! Click as MIDI: where its beats are (`Tests_Metronome`'s beats, `Tests_MetronomePatterns`'
//! patterns) and filling clips with it.

use zonus_box::Uuid;
use zonus_model::click_notes::{
    self as click, Accent, Pattern, PatternTable, Rate, Voice, beats_in_span,
};
use zonus_model::meter_map::MeterMap;
use zonus_model::midi_clip::MidiClip;
use zonus_model::project::Project;
use zonus_model::tempo_map::PPQN;
use zonus_model::timeline::{MeterPoint, TimeSignature};

fn sig(n: i32, d: i32) -> TimeSignature {
    TimeSignature {
        numerator: n,
        denominator: d,
    }
}

/// "D" downbeat, "A" accent, "b" beat, "." subdivision.
fn accents(b: &[click::Beat]) -> String {
    b.iter()
        .map(|b| match b.accent {
            Accent::Downbeat => 'D',
            Accent::Accent => 'A',
            Accent::Subdivision => '.',
            _ => 'b',
        })
        .collect()
}

fn span(meter: &MeterMap, from: f64, to: f64, sub: i32, stride: i32) -> Vec<click::Beat> {
    beats_in_span(
        meter,
        from,
        to,
        Rate {
            subdivision: sub,
            stride,
        },
        None,
        click::MAX_BEATS,
    )
}

#[test]
fn felt_beats_with_subdivisions_and_a_stride_counted_in_the_bar() {
    let m = MeterMap::default();
    assert_eq!(accents(&span(&m, 0.0, 4.0, 1, 1)), "Dbbb");
    let two = span(&m, 0.0, 2.0, 2, 1);
    assert_eq!(accents(&two), "D.b.");
    assert!((two[1].beat - 0.5).abs() < 1e-9);
    let three = span(&m, 0.0, 1.0, 3, 1);
    assert_eq!(accents(&three), "D..");
    assert!((three[1].beat - 1.0 / 3.0).abs() < 1e-9);
    assert_eq!(accents(&span(&m, 0.0, 4.0, 1, 2)), "Db");
    assert_eq!(accents(&span(&m, 0.0, 8.0, 1, 4)), "DD");
    let half = span(&m, 1.0, 5.0, 1, 2);
    assert_eq!(accents(&half), "bD", "beat 3 and the next downbeat");
    assert!((half[0].beat - 1.0).abs() < 1e-9 && (half[1].beat - 3.0).abs() < 1e-9);
    assert_eq!(accents(&span(&m, 0.0, 4.0, 2, 2)), "D.b.");
    assert!(span(&m, 2.0, 2.0, 1, 1).is_empty());
}

#[test]
fn patterns_fit_cycle_and_store_only_what_differs() {
    let p = Pattern::parse("DBA.");
    assert_eq!((p.len(), p.to_text().as_str()), (4, "DBA."));
    assert_eq!(p.at(3), Accent::Off);
    assert_eq!(Pattern::parse("DA").fitted_to(4).to_text(), "DABB");
    assert_eq!(Pattern::parse("DABBA").fitted_to(3).to_text(), "DAB");
    assert_eq!(Pattern::default_for(3).to_text(), "DBB");

    let mut t = PatternTable::default();
    t.set(sig(4, 4), &Pattern::parse("DBAB"));
    assert_eq!(t.pattern_for(sig(4, 4)).to_text(), "DBAB");
    t.set(sig(4, 4), &Pattern::parse("DBBB"));
    assert!(t.is_empty(), "the default is not stored");
    assert_eq!(
        t.pattern_for(sig(12, 8)).len(),
        4,
        "12/8 has four felt beats"
    );
    assert!(t.cycle(sig(4, 4), 2));
    assert_eq!(t.pattern_for(sig(4, 4)).to_text(), "DB.B");
    t.cycle(sig(4, 4), 2);
    t.cycle(sig(4, 4), 2);
    assert_eq!(t.pattern_for(sig(4, 4)).to_text(), "DBAB");
    t.cycle(sig(4, 4), 2);
    assert!(t.is_empty());
    assert!(!t.cycle(sig(4, 4), 4), "past the bar");
}

#[test]
fn a_pattern_accents_the_bar_and_an_off_beat_takes_its_subdivisions() {
    let m = MeterMap::default();
    let mut t = PatternTable::default();
    t.set(sig(4, 4), &Pattern::parse("DBAB"));
    let r = |sub, stride| Rate {
        subdivision: sub,
        stride,
    };
    let b = beats_in_span(&m, 0.0, 8.0, r(1, 1), Some(&t), click::MAX_BEATS);
    assert_eq!(accents(&b), "DbAbDbAb");
    t.set(sig(4, 4), &Pattern::parse("D.A."));
    let b = beats_in_span(&m, 0.0, 4.0, r(2, 1), Some(&t), click::MAX_BEATS);
    assert_eq!(accents(&b), "D.A.");

    let seven = MeterMap::new(vec![MeterPoint {
        bar: 0,
        sig: sig(7, 8),
    }]);
    let mut t = PatternTable::default();
    t.set(sig(7, 8), &Pattern::parse("DBABABB"));
    let b = beats_in_span(&seven, 0.0, 3.5, r(1, 1), Some(&t), click::MAX_BEATS);
    assert_eq!(accents(&b), "DbAbAbb");
}

#[test]
fn filling_replaces_the_notes_in_one_step_and_refuses_what_is_no_midi_clip() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let mut c = MidiClip::default();
    c.window_length_ticks = 8 * i64::from(PPQN);
    let id = p.add_midi_clip_box(t, &c);
    let voice = Voice::default();
    assert_eq!(
        p.fill_midi_clips_with_click(&[id, t], &voice, Rate::default(), None, false),
        1
    );
    let notes = p.midi_clip(id).unwrap().notes().to_vec();
    assert_eq!(notes.len(), 8);
    assert_eq!(
        (notes[0].start_tick, notes[1].start_tick),
        (0, i64::from(PPQN))
    );
    assert_eq!(notes[0].note_number, 76);
    assert_eq!(notes[1].velocity, 80);
    assert_eq!(
        (notes[0].channel, notes[0].length_ticks),
        (10, i64::from(PPQN) / 8)
    );

    let other = Voice {
        notes: [60, 61, 62, 63],
        ..Voice::default()
    };
    p.fill_midi_clips_with_click(&[id], &other, Rate::default(), None, false);
    assert_eq!(p.midi_clip(id).unwrap().notes()[0].note_number, 60);
    p.undo();
    assert_eq!(
        p.midi_clip(id).unwrap().notes()[0].note_number,
        76,
        "one undo per fill"
    );
    assert_eq!(
        p.fill_midi_clips_with_click(&[], &voice, Rate::default(), None, false),
        0
    );
}

#[test]
fn no_metronome_no_click_track() {
    let mut p = Project::new();
    let n = p.num_tracks();
    assert!(
        p.add_click_track(0, &Voice::default(), Rate::default(), None)
            .is_nil()
    );
    assert_eq!(p.num_tracks(), n);
}
