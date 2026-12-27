//! Draft while working, final on export (C++ `Tests_ClipStretch.cpp`, "stretch quality: draft while
//! working, final on export"; `Project::upgradeStretchesToFinalQuality`, `finaliseStretchesForRender`).
//! The same one-clip stretch rendered by the two engines, the export build getting the final one
//! sample for sample, and -- since C++'s upgrade leaves the final buffers on the live clips --
//! what the LIVE engine plays once an export has run. The C++ block is `Tests_ClipStretch.cpp:172-247`.
//!
//! Which tests prove the fix: the first five would pass without it (an offline build was always
//! final); the live-engine test is the one that failed before. It departs from the C++ app on one
//! point, DEVIATION awaiting the person's decision (keep Rust's
//! final, or match C++'s real-time stream then draft): the C++ app runs with
//! `setAsyncStretchRendering (true)` (`MainComponent.cpp:108`), and then `ensureClipStretch` defers
//! every streamable clip even while `forcingFinalQuality` is set
//! (`ProjectClipsStretch.cpp:268-273`: the async test ignores the flag), so after an export those
//! clips stream through the real-time stretcher and the pump renders them as drafts again
//! (`ProjectClipsWarp.cpp:564`). Rust renders them final and keeps them live, which is what C++'s
//! comment intends, not what it does. C++'s `Tests_ClipStretch.cpp` and the corpus run with async
//! off, which is why they do not see it.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use zonus_box::Uuid;
use zonus_engine::offline_renderer::{Options, render};
use zonus_engine::stretch_cache::StretchCache;
use zonus_media::source::AudioSourcePtr;
use zonus_model::project::Project;

use crate::devices_fixture::{FakeFactory, live_rig};
use crate::stretch_fixture::{BLOCK, build, project};

fn cache() -> Rc<RefCell<StretchCache>> {
    Rc::new(RefCell::new(StretchCache::default()))
}

/// What the cache holds for `clip`: the render, and whether it is a draft.
fn kept(cache: &Rc<RefCell<StretchCache>>, clip: Uuid) -> (AudioSourcePtr, bool) {
    let c = cache.borrow();
    let e = c.entry(clip).expect("an entry");
    (e.buffer.clone().expect("a render"), e.key.draft)
}

fn samples(s: &AudioSourcePtr) -> Vec<f32> {
    s.ram().expect("a render held in memory")[0].clone()
}

/// The worst absolute difference over the shorter of the two, and how loud it is.
fn worst(a: &[f32], b: &[f32]) -> (f32, f32) {
    let w = a
        .iter()
        .zip(b)
        .fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    (w, 20.0 * w.max(1e-10).log10())
}

fn say(what: &str, w: (f32, f32)) {
    println!("{what}: worst difference {:e} ({:.1} dBFS)", w.0, w.1);
}

/// The final render of the fixture clip at `ratio`, from a cache of its own with the setting off.
fn final_only(name: &str, ratio: f64) -> Vec<f32> {
    let (mut p, _, c) = project(name);
    p.set_clip_stretch_ratio(c, ratio);
    let k = cache();
    build(&mut p, &k, false);
    let (buf, draft) = kept(&k, c);
    assert!(!draft, "the setting is off, so this is the final render");
    samples(&buf)
}

#[test]
fn draft_is_off_by_default_and_the_one_render_is_the_final_one() {
    let (mut p, _, c) = project("draft-default");
    println!("draft by default: {}", p.is_draft_stretch_while_editing());
    assert!(!p.is_draft_stretch_while_editing(), "off by default");
    let k = cache();
    build(&mut p, &k, false);
    let (buf, draft) = kept(&k, c);
    println!("render: {} samples, draft {draft}", buf.len());
    assert!(!buf.is_empty() && !draft, "it renders, at final quality");
}

#[test]
fn draft_on_is_a_cheaper_engine_of_about_the_same_length_not_a_relabelled_final() {
    let fin = final_only("draft-vs-final", 1.5);
    let (mut p, _, c) = project("draft-on");
    p.set_draft_stretch_while_editing(true);
    assert!(p.is_draft_stretch_while_editing(), "the setting takes");
    let k = cache();
    build(&mut p, &k, false);
    let (buf, draft) = kept(&k, c);
    let d = samples(&buf);
    println!(
        "draft {} samples (entry draft: {draft}) against final {}",
        d.len(),
        fin.len()
    );
    assert!(draft, "the working build keeps a DRAFT entry");
    assert!(
        d.len().abs_diff(fin.len()) < fin.len() / 20,
        "about the same length"
    );
    let w = worst(&d, &fin);
    say("draft against final", w);
    assert!(
        w.0 > 1.0e-4,
        "a different render ({:e}) -- a cheaper engine, not a relabelled one",
        w.0
    );
}

#[test]
fn an_export_build_replaces_the_draft_with_the_final_render_sample_for_sample() {
    let fin = final_only("draft-export-ref", 1.5);
    let (mut p, _, c) = project("draft-export");
    p.set_draft_stretch_while_editing(true);
    let k = cache();
    build(&mut p, &k, false);
    assert!(kept(&k, c).1, "drafted while working");
    // The export's build (`final_quality`), through the SAME cache the working build filled.
    build(&mut p, &k, true);
    let (buf, draft) = kept(&k, c);
    let up = samples(&buf);
    let w = worst(&up, &fin);
    say("export build against the final render", w);
    println!(
        "entry draft after the export build: {draft}, {} samples",
        up.len()
    );
    assert!(!draft, "the kept entry is final now");
    assert_eq!(up.len(), fin.len());
    assert!(w.0 < 1.0e-4, "sample for sample ({:e})", w.0);
}

#[test]
fn with_the_setting_off_an_export_build_changes_nothing() {
    let (mut p, _, c) = project("draft-noop");
    let k = cache();
    build(&mut p, &k, false);
    let (before, _) = kept(&k, c);
    build(&mut p, &k, true);
    let (after, draft) = kept(&k, c);
    println!(
        "same buffer kept: {} ({} samples, draft {draft})",
        Arc::ptr_eq(&before, &after),
        after.len()
    );
    assert!(
        Arc::ptr_eq(&before, &after),
        "nothing to upgrade, nothing rendered"
    );
}

#[test]
fn an_edit_after_the_export_is_drafted_again() {
    let fin125 = final_only("draft-again-ref", 1.25);
    let (mut p, _, c) = project("draft-again");
    p.set_draft_stretch_while_editing(true);
    let k = cache();
    build(&mut p, &k, false);
    build(&mut p, &k, true);
    p.set_clip_stretch_ratio(c, 1.25);
    build(&mut p, &k, false);
    let (buf, draft) = kept(&k, c);
    let w = worst(&samples(&buf), &fin125);
    say("the edit after the export against a final 1.25", w);
    assert!(draft, "drafted again");
    assert!(
        w.0 > 1.0e-4,
        "a draft ({:e}), not the final: the export is not a mode change",
        w.0
    );
}

/// The worst difference in the middle of two renders at the best alignment within a few blocks:
/// the live engine and an offline render start a block or two apart. The lag is printed.
fn aligned(a: &[f32], b: &[f32]) -> (f32, f32) {
    let mut best = (f32::MAX, 0i64);
    for lag in -1100i64..=1100 {
        let w = (2000..a.len() - 2000)
            .map(|i| (a[i] - b[(i as i64 + lag) as usize]).abs())
            .fold(0.0f32, f32::max);
        if w < best.0 {
            best = (w, lag);
        }
    }
    println!("  (best lag {} samples)", best.1);
    (best.0, 20.0 * best.0.max(1e-10).log10())
}

/// Two passes of `blocks` blocks from sample 0, master channel 0.
fn live_pass(rig: &mut crate::devices_fixture::LiveRig, blocks: usize) -> Vec<f32> {
    rig.handle.transport().set_position(0);
    rig.play(blocks)
}

fn live_with_a_draft_clip(name: &str) -> (crate::devices_fixture::LiveRig, Project, Uuid) {
    let (mut p, _, c) = project(name);
    p.ensure_master_track();
    p.set_draft_stretch_while_editing(true);
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while rig.handle.stretches_pending() > 0 || rig.handle.stretch_cache().entry(c).is_none() {
        assert!(Instant::now() < deadline, "the worker never finished");
        if rig.handle.pump_stretches(&p, 0) > 0 {
            rig.handle.rebuild(&mut p).unwrap();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    (rig, p, c)
}

/// C++ `upgradeStretchesToFinalQuality` reconciles the live clips at final quality and intends to
/// leave them there ("deliberately NOT put back afterwards"): after an export the engine that is
/// playing plays the final render, until a later rebuild (any, not only a stretch edit) drafts it
/// again. This is Rust's behaviour, not exactly the C++ app's (see the module comment).
#[test]
fn after_an_export_the_live_engine_plays_the_final_render_until_the_next_edit() {
    const BLOCKS: usize = 120;
    let (mut rig, mut p, c) = live_with_a_draft_clip("draft-live");
    assert!(
        rig.handle.stretch_cache().entry(c).unwrap().key.draft,
        "a draft is kept"
    );
    let before = live_pass(&mut rig, BLOCKS);
    let again = live_pass(&mut rig, BLOCKS);
    say(
        "live, draft, two passes (determinism)",
        aligned(&before, &again),
    );

    // The export, as the app begins it: the live tracks rebuilt with the final-quality flag on
    // (the app's `upgrade_stretches_to_final_quality`, around its own `adopt_engine`), then the
    // offline engine.
    rig.handle.force_final_stretches(true);
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.force_final_stretches(false);
    let mut off = rig.handle.offline_engine(&mut p).expect("offline engine");
    let r = render(
        &mut off.engine,
        &Options {
            from: 0,
            to: (BLOCKS * BLOCK) as i64,
            tail: 0,
            track_index: -1,
        },
        &mut |_| true,
    )
    .unwrap();
    let exported = r.audio.channel(0).to_vec();
    drop(off);
    let draft_vs_export = aligned(&before, &exported);
    say("live draft against the export (aligned)", draft_vs_export);
    assert!(draft_vs_export.0 > 1.0e-4, "the export is not the draft");
    assert!(
        !rig.handle.stretch_cache().entry(c).unwrap().key.draft,
        "the cache holds the final now"
    );

    let after = live_pass(&mut rig, BLOCKS);
    let vs_export = aligned(&after, &exported);
    let vs_before = aligned(&after, &before);
    say("live after the export against the export", vs_export);
    say("live after the export against live before", vs_before);
    assert!(
        vs_export.0 < 1.0e-4,
        "the live engine plays the final render after an export ({:e}); still the draft: {:e}",
        vs_export.0,
        vs_before.0
    );

    // Any later rebuild drafts it again, as C++'s next reconcile does (`ensureClipStretch` sees
    // an entry whose draft flag no longer matches), an unrelated edit as much as a stretch edit.
    let t = p.tracks()[0];
    p.set_track_name(t, "Renamed");
    rig.handle.rebuild(&mut p).unwrap();
    let draft_after_rename = rig
        .handle
        .stretch_cache()
        .entry(c)
        .is_none_or(|e| e.key.draft);
    println!("after renaming a track: kept entry draft or gone: {draft_after_rename}");
    assert!(draft_after_rename, "an unrelated edit drafts it again too");
    p.set_clip_stretch_ratio(c, 1.25);
    rig.handle.rebuild(&mut p).unwrap();
    let pending = rig.handle.stretches_pending();
    let draft = rig
        .handle
        .stretch_cache()
        .entry(c)
        .is_none_or(|e| e.key.draft);
    println!("after a ratio edit: pending {pending}, kept entry draft or gone: {draft}");
    assert!(
        pending == 1 && draft,
        "the edit is drafted again, not kept final"
    );
}
