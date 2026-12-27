//! How far a batch of deferred stretch renders has come (C++ `stretchRenderProgress`): the renders
//! landed since the queue was empty against those plus the ones still waiting -- what the status
//! bar's work bar shows -- and a new batch starting from nothing once the queue drained.

use std::cell::RefCell;
use std::rc::Rc;

use zonus_engine::stretch_cache::StretchCache;
use zonus_model::project::ClipInput;

use crate::stretch_fixture::{LEN, RATIO, SR, build};

#[test]
fn a_batch_of_renders_counts_from_nothing_to_whole_and_starts_again() {
    let (mut p, t, c) = crate::stretch_fixture::project("batch");
    // A second stretched clip on the same track, after the first.
    let media = p
        .graph()
        .get_box(c)
        .unwrap()
        .get(zonus_model::schema::key::MEDIA)
        .to_text();
    let input = ClipInput {
        name: "tone 2".into(),
        start: 2 * LEN as i64,
        length: LEN as i64,
        source_rate: SR,
        media,
        ..ClipInput::default()
    };
    let c2 = p.add_clip(t, &input, "");
    p.set_clip_stretch_ratio(c2, RATIO);
    let cache = Rc::new(RefCell::new(StretchCache::deferring()));
    build(&mut p, &cache, false);
    assert_eq!(cache.borrow().pending_count(), 2, "both renders wait");
    assert_eq!(cache.borrow().batch_progress(), 0.0, "none landed yet");

    cache.borrow_mut().render_pending(&p, 0, Some(1));
    let half = cache.borrow().batch_progress();
    assert!((half - 0.5).abs() < 1e-9, "one of two: {half}");

    cache.borrow_mut().render_pending(&p, 0, None);
    assert_eq!(cache.borrow().batch_progress(), 1.0, "drained");

    // Another edit: a new batch of one, from nothing, not from the old count.
    p.set_clip_stretch_ratio(c, RATIO * 1.5);
    build(&mut p, &cache, false);
    assert_eq!(cache.borrow().pending_count(), 1);
    assert_eq!(
        cache.borrow().batch_progress(),
        0.0,
        "the new batch starts from nothing"
    );
}
