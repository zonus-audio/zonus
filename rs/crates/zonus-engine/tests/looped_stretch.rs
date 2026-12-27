//! A looped clip with a stretch, live: its render is deferred to the worker as an unlooped one's
//! is, and meanwhile it streams through the real-time stretcher, the position wrapped into the loop
//! cycle (the user's report: switching Loop on a follow-tempo clip of Europe2 took 17.7 s, a Rubber
//! Band render on the spot, as C++ does). A wrap is a locate to the stretcher, so the bridge is
//! silent for its prime at each one; the render that lands seconds later has none. A final-quality
//! build renders it offline as C++ does.

use std::cell::RefCell;
use std::rc::Rc;

use zonus_box::Uuid;
use zonus_engine::stretch_cache::StretchCache;
use zonus_model::project::Project;

use crate::stretch_fixture::{CHUNK, OUT, build, loudness, play};

/// Loops played: two and a half cycles.
const PLAYED: usize = OUT * 5 / 2;

/// The fixture's stretched tone, looped over two and a half cycles; `reversed` too, when asked.
fn project(name: &str, reversed: bool) -> (Project, Uuid, Uuid) {
    let (mut p, t, c) = crate::stretch_fixture::project(name);
    p.set_clip_looped(c, true);
    p.trim_clip(c, 0, 0, PLAYED as i64);
    p.set_clip_reversed(c, reversed);
    (p, t, c)
}

/// The chunks a wrap's prime may darken: the one it falls in and the next.
fn near_a_wrap(i: usize) -> bool {
    (1..3).any(|k| {
        let w = k * OUT / CHUNK;
        i == w || i == w + 1
    })
}

/// The bridge, then the render, of the same clip: their loudness per chunk.
fn bridge_and_render(name: &str, reversed: bool) -> (Vec<f32>, Vec<f32>) {
    let (mut p, t, c) = project(name, reversed);
    let cache = Rc::new(RefCell::new(StretchCache::deferring()));
    let started = std::time::Instant::now();
    let mut tracks = build(&mut p, &cache, false);
    let took = started.elapsed();
    let track = tracks.iter_mut().find(|x| x.box_id() == t).unwrap();
    {
        let clip = &track.clips()[0];
        assert!(
            clip.is_looped() && clip.is_realtime_stretched() && cache.borrow().is_pending(c),
            "looped, streamed through the real-time stretcher, its render waiting"
        );
        assert_eq!(
            clip.length_samples() as usize,
            PLAYED,
            "two and a half cycles"
        );
    }
    assert!(
        took < std::time::Duration::from_millis(500),
        "the build did not render: {took:?}"
    );
    let bridge = loudness(&play(track));
    cache.borrow_mut().render_pending(&p, 0, None);
    let mut tracks = build(&mut p, &cache, false);
    let track = tracks.iter_mut().find(|x| x.box_id() == t).unwrap();
    assert!(
        !track.clips()[0].is_realtime_stretched(),
        "the render landed and plays"
    );
    (bridge, loudness(&play(track)))
}

fn assert_the_same_loop(bridge: &[f32], rendered: &[f32]) {
    assert_eq!(bridge.len(), rendered.len());
    for i in 3..bridge.len() - 1 {
        if near_a_wrap(i) {
            continue;
        }
        let ratio = bridge[i] / rendered[i];
        assert!(
            (0.7..1.4).contains(&ratio),
            "chunk {i}: the bridge {} against the render {} -- the same place in the loop\n\
             bridge {bridge:?}\nrender {rendered:?}",
            bridge[i],
            rendered[i]
        );
    }
}

#[test]
fn a_looped_stretched_clip_streams_round_its_loop_while_its_render_waits() {
    let (bridge, rendered) = bridge_and_render("looped", false);
    // The rising tone looped saws: loud just before a wrap, quiet just after the prime.
    let wrap = OUT / CHUNK;
    assert!(
        bridge[wrap - 1] > 3.0 * bridge[wrap + 3],
        "the bridge goes round: {} before the wrap, {} after",
        bridge[wrap - 1],
        bridge[wrap + 3]
    );
    assert_the_same_loop(&bridge, &rendered);
}

#[test]
fn a_looped_reversed_stretched_clip_streams_round_its_loop_back_to_front() {
    let (bridge, rendered) = bridge_and_render("looped-reversed", true);
    let wrap = OUT / CHUNK;
    assert!(
        bridge[wrap + 3] > 3.0 * bridge[wrap - 1],
        "reversed, each cycle falls: {} before the wrap, {} after",
        bridge[wrap - 1],
        bridge[wrap + 3]
    );
    assert_the_same_loop(&bridge, &rendered);
}

#[test]
fn a_final_quality_build_renders_a_looped_clip_offline_as_cpp_does() {
    let (mut p, t, c) = project("looped-final", false);
    let cache = Rc::new(RefCell::new(StretchCache::deferring()));
    let tracks = build(&mut p, &cache, true);
    let clip = &tracks.iter().find(|x| x.box_id() == t).unwrap().clips()[0];
    assert!(
        clip.is_stretched() && !clip.is_realtime_stretched() && !cache.borrow().is_pending(c),
        "rendered offline, nothing deferred"
    );
}
