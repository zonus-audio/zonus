//! A reversed clip with a stretch, live: its render is deferred to the worker like a forward
//! clip's, and meanwhile it streams through the real-time stretcher fed with the source read back to
//! front -- the stretcher still runs forwards, over a reversed reading -- so the edit returns at
//! once (the user's choice; C++ renders it on the spot, which took 17 s on a 14.7 M-sample clip).
//! A final-quality build (export, freeze) renders it offline as C++ does.

use std::cell::RefCell;
use std::rc::Rc;

use zonus_box::Uuid;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::rt_guard::{RtScope, thread_violations};
use zonus_engine::stretch_cache::StretchCache;
use zonus_model::project::Project;

use crate::stretch_fixture::{BLOCK, LEN, OUT, RATIO, build, loudness, play};

/// The fixture's stretched tone, reversed.
fn project(name: &str) -> (Project, Uuid, Uuid) {
    let (mut p, t, c) = crate::stretch_fixture::project(name);
    p.set_clip_reversed(c, true);
    (p, t, c)
}

#[test]
fn a_reversed_stretched_clip_streams_reversed_while_its_render_waits() {
    let (mut p, t, c) = project("live");
    let cache = Rc::new(RefCell::new(StretchCache::deferring()));
    let started = std::time::Instant::now();
    let mut tracks = build(&mut p, &cache, false);
    let took = started.elapsed();
    let track = tracks.iter_mut().find(|x| x.box_id() == t).unwrap();
    {
        let clip = &track.clips()[0];
        assert!(
            clip.is_reversed() && clip.is_realtime_stretched(),
            "reversed and streamed through the real-time stretcher, not rendered on the spot"
        );
        assert_eq!(
            clip.length_samples() as usize,
            OUT,
            "at its stretched length"
        );
    }
    assert!(
        cache.borrow().is_pending(c),
        "its render waits for the worker"
    );
    assert!(
        took < std::time::Duration::from_millis(500),
        "the build did not render: {took:?}"
    );

    let bridge = loudness(&play(track));
    // What the render will play, for the comparison: rendered now, at the same quality.
    cache.borrow_mut().render_pending(&p, 0, None);
    let mut tracks = build(&mut p, &cache, false);
    let track = tracks.iter_mut().find(|x| x.box_id() == t).unwrap();
    assert!(
        !track.clips()[0].is_realtime_stretched() && track.clips()[0].is_stretched(),
        "the render landed and plays"
    );
    let rendered = loudness(&play(track));

    // Skip the first chunks: the real-time stretcher primes there.
    let n = bridge.len().min(rendered.len());
    let (first, last) = (bridge[3], bridge[n - 2]);
    assert!(
        first > 4.0 * last,
        "the bridge falls as the reversed tone does: {first} at the start, {last} at the end"
    );
    for i in 3..n - 1 {
        let ratio = bridge[i] / rendered[i];
        assert!(
            (0.7..1.4).contains(&ratio),
            "chunk {i}: the bridge {} against the render {} -- the same reversed tone",
            bridge[i],
            rendered[i]
        );
    }
}

#[test]
fn a_final_quality_build_renders_a_reversed_clip_offline_as_cpp_does() {
    let (mut p, t, c) = project("final");
    let cache = Rc::new(RefCell::new(StretchCache::deferring()));
    let tracks = build(&mut p, &cache, true);
    let clip = &tracks.iter().find(|x| x.box_id() == t).unwrap().clips()[0];
    assert!(
        clip.is_stretched() && !clip.is_realtime_stretched() && !cache.borrow().is_pending(c),
        "rendered offline, nothing deferred"
    );
}

#[test]
fn a_warped_reversed_clip_streams_through_the_mirrored_schedule() {
    // The real-time schedule of a warp is not the offline render's (C++ builds it with no media
    // length, so its head and tail rates differ from Rubber Band's key-frame map), so the measure of
    // the mirror is the forward stream: the reversed bridge must be it played back to front.
    let (mut p, t, c) = project("warped");
    let cache = Rc::new(RefCell::new(StretchCache::deferring()));
    build(&mut p, &cache, false); // the media's length, for the marker
    // An uneven warp, so its mirror is not itself: the source's second quarter at twice the ratio,
    // the rest at the ratio -- reversed, that slow stretch comes in the second half.
    let a = p.add_warp_marker(c, LEN as i64 / 4);
    let b = p.add_warp_marker(c, LEN as i64 / 2);
    assert!(a >= 0 && b >= 0, "two markers");
    let quarter = (LEN as f64 / 4.0 * RATIO) as i64;
    let moved = p.move_warp_marker(c, b, 3 * quarter);
    assert_eq!(
        moved,
        3 * quarter,
        "the second marker where the warp wants it"
    );
    let mut tracks = build(&mut p, &cache, false);
    let track = tracks.iter_mut().find(|x| x.box_id() == t).unwrap();
    assert!(
        track.clips()[0].is_realtime_stretched(),
        "streamed while its render waits"
    );
    let reversed = play(track);

    p.set_clip_reversed(c, false); // a warped forward clip streams by preference
    let mut tracks = build(&mut p, &cache, false);
    let track = tracks.iter_mut().find(|x| x.box_id() == t).unwrap();
    assert!(track.clips()[0].is_realtime_stretched());
    let mut forward = play(track);
    forward.reverse();

    // Chunks that divide the clip, so both are cut at the same places; the ends skipped, where the
    // stretcher primes and flushes.
    let rms = |a: &[f32]| -> Vec<f32> {
        a.chunks(4800)
            .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt())
            .collect()
    };
    let (r, f) = (rms(&reversed), rms(&forward));
    assert_eq!(r.len(), f.len());
    for i in 2..r.len() - 2 {
        if f[i] < 0.01 && r[i] < 0.01 {
            continue; // both silent: where this schedule maps before the source
        }
        let ratio = r[i] / f[i];
        assert!(
            (0.8..1.25).contains(&ratio),
            "chunk {i}: reversed {} against the forward stream reversed {}\nreversed {r:?}\nforward {f:?}",
            r[i],
            f[i]
        );
    }
}

#[test]
fn the_reversed_stream_allocates_nothing_on_the_audio_thread() {
    let (mut p, t, _) = project("alloc");
    let cache = Rc::new(RefCell::new(StretchCache::deferring()));
    let mut tracks = build(&mut p, &cache, false);
    let c = &mut tracks
        .iter_mut()
        .find(|x| x.box_id() == t)
        .unwrap()
        .clips_mut()[0];
    assert!(c.is_realtime_stretched());
    let mut block = AudioBuffer::new(1, BLOCK);
    let before = thread_violations();
    {
        let _rt = RtScope::enter();
        for i in 0..64 {
            block.clear();
            c.render_into(&mut block, (i * BLOCK) as i64, BLOCK);
        }
    }
    let rt = thread_violations() - before;
    assert_eq!(rt, 0, "the reversed stream allocated {rt} times");
    assert!(
        block.channel(0).iter().any(|v| v.abs() > 0.01),
        "and it played"
    );
}
