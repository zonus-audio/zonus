//! File > Export Audio driven as the app does it: a corpus project exported whole, with no tail, as a
//! 32-bit float WAV, is the render recorded for it, sample for sample.

use super::*;
use zonus_app_core::export_audio::{ExportChoice, ExportRange};

/// The render recorded for a corpus project.
fn recorded_render(name: &str) -> Option<zonus_wav::WavFile> {
    let root = std::env::var_os("ZONUS_ORACLE_ROOT")
        .map(PathBuf::from)
        .or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .map(|d| d.join("zonus-oracle-corpus-4"))
                .find(|d| d.is_dir())
        })?;
    zonus_wav::read_file(
        root.join("recorded/renders/2026-10-19")
            .join(format!("{name}.wav")),
    )
    .ok()
}

#[test]
fn an_exported_project_is_the_recorded_render_sample_for_sample() {
    let choice = ExportChoice {
        range: ExportRange::Whole,
        tail_seconds: 0.0,
        bit_depth: 32,
    };
    let mut failures = Vec::new();
    for name in ["audio-plain", "comps", "multichannel"] {
        let Some(recorded) = recorded_render(name) else {
            println!("{name:14} SKIPPED: no recorded render");
            continue;
        };
        let Some((dir, copy)) = corpus_copy(&format!("{name}.zproj"), &format!("export-{name}"))
        else {
            return;
        };
        let mut f = Fixture::new();
        f.with(|a, _| a.open_path(&copy)).unwrap();
        let out = dir.join("mix.wav");
        f.with(|a, _| a.export_audio_to(&out, &choice)).unwrap();
        let ours = zonus_wav::read_file(&out).expect("the export is a WAV");
        let frames = |w: &zonus_wav::WavFile| w.channels.first().map_or(0, Vec::len);
        let mut worst = 0.0f32;
        for (a, b) in ours.channels.iter().zip(&recorded.channels) {
            for (x, y) in a.iter().zip(b) {
                worst = worst.max((x - y).abs());
            }
        }
        println!(
            "{name:14} {} ch x {} frames (C++ {} x {}), worst {worst:e}",
            ours.channels.len(),
            frames(&ours),
            recorded.channels.len(),
            frames(&recorded)
        );
        if ours.channels.len() != recorded.channels.len()
            || frames(&ours) != frames(&recorded)
            || worst != 0.0
        {
            failures.push(format!("{name}: worst {worst:e}"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Export Audio from the File menu's command: the dialog opens in a window of its own, without a
/// loop region its Loop option cannot be chosen, Export... asks where to write it, and the WAV is
/// written there at the depth chosen; the choice is kept for next time.
#[test]
fn export_audio_asks_then_writes_the_file_chosen() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "export-dialog") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let main = f.app.main_window().unwrap();
    f.command(commands::EXPORT_AUDIO);
    f.deliver();
    let win = f.app.fx.export.dialog_window().expect("the dialog opened");
    f.h.set_window(win);
    f.h.frame();
    super::fx::snapshot_window_if_asked(&mut f, win, "-export-audio");
    f.h.click_on(Role::RadioButton, Some("Loop region"));
    f.deliver();
    f.h.click_on(Role::ComboBox, Some("Bit depth"));
    f.deliver();
    f.h.click_on(Role::MenuItemCheckBox, Some("16-bit"));
    f.deliver();
    let out = dir.join("Exported");
    f.s.saves.push_back(out.clone());
    f.h.click_on(Role::Button, Some("Export..."));
    f.deliver();
    f.h.set_window(main);
    f.deliver();
    assert!(f.app.exporting(), "rendering in the idle turns");
    while f.app.exporting() {
        f.with(|a, h| a.poll_lane_g(h, std::time::Instant::now()));
    }
    assert_eq!(f.app.fx.export.dialog_window(), None, "the dialog closed");
    let file = dir.join("Exported.wav");
    let info = zonus_wav::read_info(&file).expect("written as a WAV, \".wav\" added");
    assert_eq!(
        (info.spec.channels, info.spec.format),
        (2, zonus_wav::SampleFormat::Int16),
        "the whole project at 16-bit: no loop region to choose"
    );
    let titles: Vec<&str> = f.s.alerts.iter().map(|a| a.title.as_str()).collect();
    assert!(titles.contains(&"Export finished"), "said: {titles:?}");
    assert_eq!(
        f.app.model.settings.export_bit_depth, 16,
        "kept for next time"
    );
    assert_eq!(f.app.model.settings.export_range, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_audio_renders_a_selection_and_exports_region_stems_to_the_chosen_folder() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "export-ranges") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|app, _| app.open_path(&copy)).unwrap();
    let main = f.app.main_window().unwrap();
    let project = &mut f.app.session.project;
    let time = project.time_conv();
    let one_second = time.to_samples(1.0);
    project.add_marker(one_second, "Chorus", 0, one_second);
    let clip = project
        .tracks()
        .iter()
        .find_map(|&id| project.clip_ids(id).into_iter().next())
        .unwrap();
    let selected_samples =
        zonus_model::boxtime::length(project.graph().get_box(clip).unwrap(), &time);
    let stems = project
        .tracks()
        .iter()
        .filter(|&&id| {
            zonus_app_core::export_audio::is_audio_track(project, id)
                && project.parent_of(id).is_nil()
        })
        .count();
    f.app.view.select_clip(clip);
    f.app.model.settings.export_tail_seconds = 0.0;
    let selection_path = dir.join("Selection.wav");
    let stem_folder = dir.join("Stems");
    std::fs::create_dir(&stem_folder).unwrap();
    for (range, folder) in [("Selection", false), ("Region", true)] {
        f.command(commands::EXPORT_AUDIO);
        f.deliver();
        let win = f.app.fx.export.dialog_window().unwrap();
        f.h.set_window(win);
        f.h.frame();
        f.h.click_on(Role::RadioButton, Some(range));
        f.deliver();
        if folder {
            f.h.click_on(Role::ComboBox, Some("Output"));
            f.deliver();
            f.h.click_on(Role::MenuItemCheckBox, Some("Stems"));
            f.deliver();
            f.s.folders.push_back(stem_folder.clone());
        } else {
            f.s.saves.push_back(selection_path.clone());
        }
        f.h.click_on(Role::Button, Some("Export..."));
        f.deliver();
        f.h.set_window(main);
        f.deliver();
        while f.app.exporting() {
            f.with(|a, h| a.poll_lane_g(h, std::time::Instant::now()));
        }
    }

    let wave = zonus_wav::read_file(selection_path).unwrap();
    assert_eq!(wave.channels[0].len(), selected_samples as usize);
    let files: Vec<_> = std::fs::read_dir(stem_folder).unwrap().collect();
    assert_eq!(files.len(), stems);
    for file in files {
        let wave = zonus_wav::read_file(file.unwrap().path()).unwrap();
        assert_eq!(wave.channels[0].len(), one_second as usize);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The kept stretch renders of the open project, by clip: (clip, drafted, samples of channel 0).
fn kept_renders(f: &mut Fixture) -> Vec<(zonus_box::Uuid, bool, Vec<f32>)> {
    let cache = f.app.audio.handle.stretch_cache();
    let mut out: Vec<_> = cache
        .renders()
        .filter_map(|(id, e)| {
            let ram = e.buffer.as_ref()?.ram()?;
            Some((id, e.key.draft, ram.first()?.clone()))
        })
        .collect();
    out.sort_by_key(|(id, ..)| id.to_string());
    out
}

fn worst_difference(a: &[f32], b: &[f32]) -> f32 {
    (a.iter().zip(b)).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()))
}

/// What the app's speakers play for `blocks` blocks from the start, channel 0, past the
/// de-clicker's start ramp.
fn heard(f: &mut Fixture, blocks: usize) -> Vec<f32> {
    let speakers = zonus_io_api::DeviceId("speakers".into());
    f.app.audio.transport().set_position(0);
    f.app.audio.transport().play();
    f.backend.pump(&speakers, 2);
    let _ = f.backend.take_output(&speakers, 0);
    f.app.audio.transport().set_position(0);
    f.backend.pump(&speakers, blocks);
    let out = f.backend.take_output(&speakers, 0);
    f.app.audio.transport().pause();
    out
}

/// Draft while working, final on export (C++ `finaliseStretchesForRender` ->
/// `upgradeStretchesToFinalQuality`): with the setting on the app's clips are drafts, and File >
/// Export Audio still writes the C++ render of the project -- which C++ makes at final quality,
/// `stretch-warp` rendered by C++ with the setting on being the very file of the setting off -- and
/// leaves the final renders on the live clips (C++ intends that: "deliberately NOT put back"; its
/// app does not exactly, see `upgrade_stretches_to_final_quality`: awaiting the person's decision).
///
/// What proves the fix: only the parts after the export (the kept renders final, the speakers
/// playing the final render, an edit drafting again). The "export is C++'s render bit for bit" part
/// would pass without the fix, the offline build having always been final.
#[test]
fn export_audio_with_draft_on_is_final_quality_and_leaves_the_final_renders_live() {
    let choice = ExportChoice {
        range: ExportRange::Whole,
        tail_seconds: 0.0,
        bit_depth: 32,
    };
    let Some(recorded) = recorded_render("stretch-warp") else {
        println!("SKIPPED: no recorded render of stretch-warp");
        return;
    };
    let Some((dir, copy)) = corpus_copy("stretch-warp.zproj", "export-draft") else {
        return;
    };
    // At the block C++ rendered it at (512): a clip that follows the tempo plays through the
    // real-time stretcher, whose output depends on the block size it is fed in.
    let mut speakers = FakeDevice::interface("speakers", 0, 2);
    speakers.info.default_buffer_frames = 512;
    let mut f = Fixture::with_device(speakers);
    f.with(|a, _| a.open_path(&copy)).unwrap();
    // Project Settings > Stretch quality > "Draft while working, final on export", and the
    // background renders the app then queues, run to the end as its idle turns run them.
    f.with(|a, _| a.session.project.set_draft_stretch_while_editing(true));
    f.with(|a, _| a.adopt_engine()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while f.app.audio.handle.stretches_pending() > 0 {
        assert!(
            std::time::Instant::now() < deadline,
            "the renders never landed"
        );
        f.with(|a, _| a.pump_stretches(std::time::Instant::now()));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let working = kept_renders(&mut f);
    println!(
        "while working: {} kept render(s), drafts: {:?}",
        working.len(),
        working.iter().map(|(_, d, _)| *d).collect::<Vec<_>>()
    );
    assert!(
        !working.is_empty() && working.iter().all(|(_, draft, _)| *draft),
        "every stretch of the open project is a draft while working"
    );

    const BLOCKS: usize = 200;
    let draft_heard = heard(&mut f, BLOCKS);
    let out = dir.join("mix.wav");
    f.with(|a, _| a.export_audio_to(&out, &choice)).unwrap();
    let ours = zonus_wav::read_file(&out).expect("the export is a WAV");
    let mut worst = 0.0f32;
    for (a, b) in ours.channels.iter().zip(&recorded.channels) {
        worst = worst.max(worst_difference(a, b));
    }
    let dbfs = 20.0 * worst.max(1e-10).log10();
    println!(
        "export with draft on against the C++ render: {} x {} frames (C++ {} x {}), worst {worst:e} ({dbfs:.1} dBFS)",
        ours.channels.len(),
        ours.channels[0].len(),
        recorded.channels.len(),
        recorded.channels[0].len()
    );
    assert_eq!(
        ours.channels[0].len(),
        recorded.channels[0].len(),
        "as long as C++'s"
    );
    assert!(
        worst == 0.0,
        "the export is final quality, sample for sample ({worst:e})"
    );

    // What stays: the final renders, on the live clips and in the cache, replacing the drafts.
    let after = kept_renders(&mut f);
    let mut changed = 0.0f32;
    for ((id, was_draft, was), (id2, now_draft, now)) in working.iter().zip(&after) {
        assert_eq!(id, id2);
        let d = worst_difference(was, now);
        println!("clip {id}: draft {was_draft} -> {now_draft}, draft against final {d:e}");
        assert!(!now_draft, "left at final quality after the export");
        changed = changed.max(d);
    }
    assert!(
        changed > 1.0e-4,
        "the draft really was a different render ({changed:e})"
    );

    // And the speakers play them: the live engine, not just the cache.
    let final_heard = heard(&mut f, BLOCKS);
    let mid = 3000..draft_heard
        .len()
        .min(final_heard.len())
        .min(ours.channels[0].len())
        - 1000;
    let slice = |v: &[f32]| v[mid.clone()].to_vec();
    let exported = slice(&ours.channels[0]);
    let (before, after) = (
        worst_difference(&slice(&draft_heard), &exported),
        worst_difference(&slice(&final_heard), &exported),
    );
    println!(
        "speakers over {} samples against the export: while working {before:e}, after the export {after:e}",
        exported.len()
    );
    assert!(
        before > 1.0e-4,
        "what was heard while working was the draft ({before:e})"
    );
    assert!(
        after == 0.0,
        "after the export the speakers play the final render ({after:e})"
    );

    // The next edit that touches a stretch drafts it again.
    let clip = working[0].0;
    f.with(|a, _| {
        a.session.project.set_clip_stretch_ratio(clip, 1.3);
        a.adopt_engine()
    })
    .unwrap();
    let pending = f.app.audio.handle.stretches_pending();
    let drafted = f
        .app
        .audio
        .handle
        .stretch_cache()
        .entry(clip)
        .is_none_or(|e| e.key.draft);
    println!("after a ratio edit: {pending} render(s) pending, drafted again: {drafted}");
    assert!(
        pending > 0 && drafted,
        "an edit after the export is drafted again"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A freeze that is refused renders nothing (C++ `toggleFreezeTrack` checks `canFreezeTrack` and
/// the track's content range, then calls `finaliseStretchesForRender`, `MainComponentMedia.cpp:
/// 408`): with the setting on, the drafts stay drafts when there is nothing to freeze.
#[test]
fn a_refused_freeze_does_not_upgrade_the_drafts() {
    let Some((dir, copy)) = corpus_copy("stretch-warp.zproj", "freeze-refused-draft") else {
        return;
    };
    let mut speakers = FakeDevice::interface("speakers", 0, 2);
    speakers.info.default_buffer_frames = 512;
    let mut f = Fixture::with_device(speakers);
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, _| a.session.project.set_draft_stretch_while_editing(true));
    f.with(|a, _| a.adopt_engine()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while f.app.audio.handle.stretches_pending() > 0 {
        assert!(
            std::time::Instant::now() < deadline,
            "the renders never landed"
        );
        f.with(|a, _| a.pump_stretches(std::time::Instant::now()));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let empty = f
        .app
        .session
        .project
        .add_track("Empty", zonus_box::Uuid::nil());
    f.with(|a, _| a.adopt_engine()).unwrap();
    f.app.view.select_track(Some(empty));
    let before: Vec<bool> = kept_renders(&mut f).iter().map(|r| r.1).collect();
    f.command(commands::FREEZE_SELECTED_TRACK);
    let after: Vec<bool> = kept_renders(&mut f).iter().map(|r| r.1).collect();
    println!(
        "freeze of an empty track: freezing {}, drafts before {before:?}, after {after:?}",
        f.app.freezing()
    );
    assert!(!f.app.freezing(), "nothing to freeze, so no render");
    assert!(
        !before.is_empty() && before.iter().all(|d| *d),
        "drafts while working: {before:?}"
    );
    assert_eq!(after, before, "a refused freeze left the drafts alone");
    let _ = std::fs::remove_dir_all(&dir);
}
