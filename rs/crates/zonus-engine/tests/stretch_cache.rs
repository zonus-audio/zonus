//! A clip's offline stretch kept across rebuilds and, live, deferred (C++ `ensureClipStretch`,
//! `pumpStretchRendering`): rendered once per key and served through every unrelated edit; a live
//! runtime streams the clip through the real-time stretcher while the worker renders it, nearest the
//! playhead first, and plays the render once it lands.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use zonus_engine::runtime::{BuildOptions, build_tracks_with_cache};
use zonus_engine::runtime_clips::MediaCache;
use zonus_engine::stretch_cache::StretchCache;

use crate::devices_fixture;
use devices_fixture::*;

fn opts() -> BuildOptions {
    BuildOptions {
        sample_rate: SR,
        block: BLOCK,
        final_quality: false,
    }
}

/// One build through `cache` (read whole): the source track `t`'s first clip plays from.
fn rendered_source(
    p: &mut zonus_model::project::Project,
    t: zonus_box::Uuid,
    cache: &Rc<RefCell<StretchCache>>,
) -> zonus_media::source::AudioSourcePtr {
    let mut media = MediaCache::default().with_stretch_cache(Rc::clone(cache));
    let tracks = build_tracks_with_cache(p, &opts(), &mut media);
    let track = tracks.iter().find(|x| x.box_id() == t).unwrap();
    track.clips()[0].source_buffer()
}

#[test]
fn a_render_is_kept_by_its_key_and_made_again_when_the_key_moves() {
    let (mut p, t) = project("stretch-key");
    let clip = p.clip_ids(t)[0];
    p.set_clip_stretch_ratio(clip, 1.5);
    let cache = Rc::new(RefCell::new(StretchCache::default()));
    let build = |p: &mut zonus_model::project::Project| {
        let mut media = MediaCache::default().with_stretch_cache(Rc::clone(&cache));
        build_tracks_with_cache(p, &opts(), &mut media)
    };
    let tracks = build(&mut p);
    let c = &tracks.iter().find(|x| x.box_id() == t).unwrap().clips()[0];
    assert!(
        c.is_stretched() && !c.is_realtime_stretched(),
        "rendered offline at once"
    );
    let first = cache
        .borrow()
        .entry(clip)
        .and_then(|e| e.buffer.clone())
        .expect("kept");

    // An unrelated edit: the same render, not a new one.
    p.set_track_name(t, "Renamed");
    build(&mut p);
    let again = cache
        .borrow()
        .entry(clip)
        .and_then(|e| e.buffer.clone())
        .unwrap();
    assert!(
        std::sync::Arc::ptr_eq(&first, &again),
        "served from the cache"
    );

    // A new ratio is a new key.
    p.set_clip_stretch_ratio(clip, 1.25);
    build(&mut p);
    let moved = cache
        .borrow()
        .entry(clip)
        .and_then(|e| e.buffer.clone())
        .unwrap();
    assert!(!std::sync::Arc::ptr_eq(&first, &moved), "rendered again");
    assert!((cache.borrow().entry(clip).unwrap().key.ratio - 1.25).abs() < 1e-12);

    // Back to no stretch: nothing to render, nothing kept.
    p.set_clip_stretch_ratio(clip, 1.0);
    build(&mut p);
    assert!(cache.borrow().entry(clip).unwrap().buffer.is_none());
}

#[test]
fn live_a_render_is_deferred_streamed_meanwhile_and_installed_by_the_pump() {
    let (mut p, t) = project("stretch-live");
    let clip = p.clip_ids(t)[0];
    p.set_clip_stretch_ratio(clip, 1.5);
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    assert_eq!(
        rig.handle.stretches_pending(),
        1,
        "waiting, not blocking the rebuild"
    );

    let deadline = Instant::now() + Duration::from_secs(30);
    let mut installed = 0;
    while installed == 0 {
        assert!(Instant::now() < deadline, "the worker never finished");
        installed = rig.handle.pump_stretches(&p, 0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(rig.handle.stretches_pending(), 0);
    rig.handle.rebuild(&mut p).unwrap();
    assert_eq!(rig.handle.stretches_pending(), 0, "the render is kept now");
    let kept = rig
        .handle
        .stretch_cache()
        .entry(clip)
        .and_then(|e| e.buffer.clone());
    let len = kept.as_ref().map_or(0, |b| b.len());
    assert!(
        (len as f64 - LEN as f64 * 1.5).abs() < 64.0,
        "a render 1.5 times the clip: {len} samples"
    );
}

/// The cache in the bundle (C++ `ProjectBundleRenders`): written beside a save, read back on open,
/// an unchanged file left alone, an orphan swept, the folder gone when caching is declined.
#[test]
fn the_renders_go_into_the_bundle_and_come_back() {
    use zonus_engine::stretch_renders;
    let (mut p, t) = project("stretch-renders");
    let clip = p.clip_ids(t)[0];
    p.set_clip_stretch_ratio(clip, 1.5);
    let cache = Rc::new(RefCell::new(StretchCache::default()));
    let mut media = MediaCache::default().with_stretch_cache(Rc::clone(&cache));
    build_tracks_with_cache(&mut p, &opts(), &mut media);

    let bundle = std::env::temp_dir().join(format!("zonus-renders-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bundle);
    std::fs::create_dir_all(&bundle).unwrap();
    stretch_renders::write(&bundle, &cache.borrow(), true);
    let wav = bundle
        .join("renders")
        .join(format!("{}.wav", clip.simple()));
    assert!(
        wav.is_file() && wav.with_extension("wfc").is_file(),
        "{}",
        wav.display()
    );
    let index = std::fs::read_to_string(bundle.join("renders/index.json")).unwrap();
    assert!(
        index.contains("\"warpKey\"") && index.contains(&clip.simple().to_string()),
        "{index}"
    );

    let mut back = StretchCache::default();
    assert_eq!(stretch_renders::read(&bundle, &mut back, 0.0), 1);
    let (a, b) = (
        back.entry(clip).unwrap().clone(),
        cache.borrow().entry(clip).unwrap().clone(),
    );
    assert!(a.key.matches(&b.key));
    assert!(
        a.buffer.is_none() && a.file.as_deref() == Some(wav.as_path()),
        "nothing read: the render is its file"
    );
    // What a build plays from it is the render as it was made.
    let back = Rc::new(RefCell::new(back));
    let made = b.buffer.clone().unwrap();
    let played = rendered_source(&mut p, t, &back);
    assert_eq!(played.len(), made.len());
    let worst = (0..made.len() as i64)
        .map(|i| (played.sample(0, i) - made.sample(0, i)).abs())
        .fold(0.0f32, f32::max);
    assert!(worst == 0.0, "the render back bit for bit: worst {worst}");

    // Saved again unchanged: the bytes are left alone.
    let before = std::fs::metadata(&wav).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    stretch_renders::write(&bundle, &cache.borrow(), true);
    assert_eq!(std::fs::metadata(&wav).unwrap().modified().unwrap(), before);

    // Nothing kept any more: no folder left behind; and caching declined takes it too.
    stretch_renders::write(&bundle, &StretchCache::default(), true);
    assert!(
        !bundle.join("renders").exists(),
        "an empty cache leaves no folder"
    );
    stretch_renders::write(&bundle, &cache.borrow(), true);
    stretch_renders::write(&bundle, &cache.borrow(), false);
    assert!(!bundle.join("renders").exists(), "declined: the disk back");
    let _ = std::fs::remove_dir_all(&bundle);
}

/// A render kept at another rate than the engine's is left on disk: not read into memory on open
/// (the key holds the rate, so no build at this rate could use it), kept by a save -- copied into a
/// bundle saved elsewhere -- and read, not rendered again, once a build asks for its very key.
#[test]
fn a_render_at_another_rate_stays_on_disk_until_a_build_asks_for_it() {
    use zonus_engine::stretch_renders;
    let (mut p, t) = project("stretch-other-rate");
    let clip = p.clip_ids(t)[0];
    p.set_clip_stretch_ratio(clip, 1.5);
    let made = Rc::new(RefCell::new(StretchCache::default()));
    let mut media = MediaCache::default().with_stretch_cache(Rc::clone(&made));
    build_tracks_with_cache(&mut p, &opts(), &mut media);
    let root = std::env::temp_dir().join(format!("zonus-renders-rate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (a, b) = (root.join("a"), root.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    stretch_renders::write(&a, &made.borrow(), true);
    let name = format!("{}.wav", clip.simple());
    let wav = a.join("renders").join(&name);

    // Opened with the engine at another rate (the render is at SR, 48 kHz): nothing read.
    let mut opened = StretchCache::default();
    assert_eq!(
        stretch_renders::read(&a, &mut opened, 44100.0),
        0,
        "read none"
    );
    assert!(opened.entry(clip).is_none(), "nothing in memory for it");
    assert_eq!(opened.on_disk().count(), 1, "left on disk");

    // Saved in place and saved elsewhere: kept, and indexed.
    stretch_renders::write(&a, &opened, true);
    stretch_renders::write(&b, &opened, true);
    for bundle in [&a, &b] {
        let index = std::fs::read_to_string(bundle.join("renders/index.json")).unwrap_or_default();
        assert!(
            bundle.join("renders").join(&name).is_file()
                && index.contains(&clip.simple().to_string()),
            "{}: the render and its index line kept",
            bundle.display()
        );
    }

    // Marked, so a render made again would show: what a build at the render's rate plays.
    let frames = zonus_wav::read_info(&wav).unwrap().frames as usize;
    let marked = vec![0.125f32; frames];
    let spec = zonus_wav::WavSpec {
        channels: 1,
        sample_rate: SR as u32,
        format: zonus_wav::SampleFormat::Float32,
    };
    zonus_wav::write_file(&wav, spec, None, &[marked.as_slice()]).unwrap();
    let opened = Rc::new(RefCell::new(opened));
    let played = rendered_source(&mut p, t, &opened);
    let mid = played.sample(0, frames as i64 / 2);
    assert_eq!(mid, 0.125, "played from disk, not rendered again");
    assert_eq!(
        opened.borrow().on_disk().count(),
        0,
        "no longer only on disk"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A kept render streams: the live build plays it from its read-ahead (no RAM, kept across
/// rebuilds), and an offline build sharing the same cache opens one of its own that reads blocking
/// -- the live one must never block, the export must never read silence.
#[test]
fn a_kept_render_streams_live_and_reads_blocking_offline() {
    use std::sync::Arc;
    use zonus_engine::runtime_clips::{MediaKept, StreamMedia};
    use zonus_engine::stretch_renders;
    let (mut p, t) = project("stretch-streamed");
    let clip = p.clip_ids(t)[0];
    p.set_clip_stretch_ratio(clip, 1.5);
    let made = Rc::new(RefCell::new(StretchCache::default()));
    let mut media = MediaCache::default().with_stretch_cache(Rc::clone(&made));
    build_tracks_with_cache(&mut p, &opts(), &mut media);
    let reference = made.borrow().entry(clip).unwrap().buffer.clone().unwrap();
    let bundle = std::env::temp_dir().join(format!("zonus-renders-stream-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bundle);
    std::fs::create_dir_all(&bundle).unwrap();
    stretch_renders::write(&bundle, &made.borrow(), true);

    let mut opened = StretchCache::default();
    stretch_renders::read(&bundle, &mut opened, SR);
    let cache = Rc::new(RefCell::new(opened));
    let ra = Arc::new(zonus_media::source::ReadAhead::start());
    let streamed = |blocking: bool| {
        MediaCache::streamed(StreamMedia {
            read_ahead: Arc::clone(&ra),
            window_frames: 1024,
            blocking_reads: blocking,
        })
        .with_stretch_cache(Rc::clone(&cache))
    };
    let mut kept = MediaKept::default();
    let mut build = |blocking: bool, kept: &mut MediaKept| {
        let mut media = streamed(blocking).with_kept(std::mem::take(kept));
        let tracks = build_tracks_with_cache(&mut p, &opts(), &mut media);
        *kept = media.take_kept();
        let track = tracks.iter().find(|x| x.box_id() == t).unwrap();
        track.clips()[0].source_buffer()
    };
    let live = build(false, &mut kept);
    let again = build(false, &mut kept);
    assert!(live.ram().is_none(), "streamed, not read into RAM");
    assert!(Arc::ptr_eq(&live, &again), "kept across rebuilds");

    let offline = build(true, &mut MediaKept::default());
    assert!(
        !Arc::ptr_eq(&live, &offline),
        "the offline build opens its own"
    );
    let far = reference.len() as i64 - 10;
    assert!(
        reference.sample(0, far) != 0.0,
        "the render sounds there, so silence would show"
    );
    assert_eq!(
        offline.sample(0, far),
        reference.sample(0, far),
        "offline: read blocking, the render's own sample"
    );
    assert_eq!(
        live.sample(0, far),
        0.0,
        "live: a window it does not hold answers silence at once, never a disk read"
    );
    let _ = std::fs::remove_dir_all(&bundle);
}
