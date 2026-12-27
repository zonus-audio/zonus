//! A recording placed as a take (C++ `addRecordedTake` through `insertTakeInternal` and
//! `deriveTakeWindow`): its slide and trims put it where it was recorded and play it from past its
//! hidden head, inside a region it was appended to as well as at its start; gain 1, no fades; one
//! undo step.

use zonus_box::Uuid;
use zonus_model::project::{Project, RecordedTakeSpec};

fn spec(start: i64, offset: i64, length: i64, media_length: i64, lane: i32) -> RecordedTakeSpec {
    RecordedTakeSpec {
        name: "Vocal".into(),
        media: "Vocal.wav".into(),
        source_file: "/tmp/Vocal.wav".into(),
        lane,
        start,
        offset,
        length,
        media_length,
    }
}

#[test]
fn a_recorded_take_plays_where_it_was_recorded_past_its_head() {
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    let t = p.add_track("A", Uuid::nil());
    let cg = p.add_comp_group(t, 10_000, 40_000);
    let depth = p.graph().history_mark().depth;

    // A loop pass: 20 000 samples of a 50 000-sample file, past a 6 000-sample head and one earlier
    // pass, recorded at 18 000 -- inside the region, not at its start.
    let take = p.add_recorded_take(cg, &spec(18_000, 6_000 + 20_000, 20_000, 50_000, 1));
    assert!(!take.is_nil());
    assert_eq!(p.graph().history_mark().depth, depth + 1, "one undo step");
    let w = p.take_window(take, 10_000).expect("a window");
    assert_eq!(
        (w.start, w.offset, w.length, w.fade_in, w.fade_out, w.gain),
        (18_000, 26_000, 20_000, 0, 0, 1.0),
        "where it was recorded, from past its head, as long as the pass"
    );
    assert_eq!(p.take_lane(take), 1);
    assert_eq!(p.take_ids(cg), vec![take]);
    let b = p.graph().get_box(take).unwrap();
    assert_eq!(
        (b.get("media").to_text(), b.get("sourceFile").to_text()),
        ("Vocal.wav".to_string(), "/tmp/Vocal.wav".to_string())
    );

    // A length past the file is what the file holds after the offset.
    let tail = p.add_recorded_take(cg, &spec(10_000, 46_000, 9_999, 50_000, 2));
    let w = p.take_window(tail, 10_000).unwrap();
    assert_eq!((w.start, w.offset, w.length), (10_000, 46_000, 4_000));

    assert!(
        p.add_recorded_take(Uuid::nil(), &spec(0, 0, 10, 10, 0))
            .is_nil()
    );
}
