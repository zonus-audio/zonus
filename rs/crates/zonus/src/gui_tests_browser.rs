//! The Browser driven as the app is (lane G): a file chosen in the Files tab and auditioned with
//! the bar's play button reaches the engine's preview.

use super::*;
use zonus_ui::Point;

#[test]
fn a_chosen_file_is_auditioned_through_the_engines_preview() {
    let Some((dir, copy)) = corpus_copy("fx-chains.zproj", "browser-audition") else {
        return;
    };
    let folder = copy.join("media");
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.app.fx.browser.open_folder(&folder);
    f.with(|a, h| a.show_browser(h.ui()));
    f.deliver();
    let list = f.app.views[0].1.browser.as_ref().unwrap().files_list();
    let o = f.h.ui.rect(list).expect("the files are laid out");
    f.h.click(Point::new(o.x + 40.0, o.y + 11.0));
    f.deliver();
    f.h.click_on(Role::Button, Some("\u{25b6}"));
    f.deliver();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let preview = std::sync::Arc::clone(f.app.audio.handle.preview_state());
    // Streamed: the engine plays it before any idle turn has read it (C++ `startPreviewFile`).
    while preview.length() == 0 {
        assert!(
            std::time::Instant::now() < until,
            "the audition never started"
        );
        // The audio thread takes the source: a few blocks of the fake device.
        f.backend
            .pump(&zonus_io_api::DeviceId("speakers".into()), 2);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(preview.length() > 0, "the engine has the file to play");

    // The waveform read too (playback did not wait for it).
    while f.app.fx.audition_loading() {
        assert!(std::time::Instant::now() < until, "the peaks never came");
        f.with(|a, h| a.poll_lane_g(h, std::time::Instant::now()));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // Stopped part way, then ▶ again: on from there, the file not read again.
    preview.seek(preview.length() / 2);
    f.h.click_on(Role::Button, Some("\u{25a0}"));
    f.deliver();
    let at = preview.position();
    f.h.click_on(Role::Button, Some("\u{25b6}"));
    f.deliver();
    assert!(
        !f.app.fx.audition_loading(),
        "the same file resumes: nothing loading"
    );
    assert!(
        preview.position() >= at && preview.is_playing(),
        "on from {at}, now {}",
        preview.position()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_preset_dragged_from_the_browser_onto_an_fx_plus_is_inserted_there() {
    if super::fx::device_bundle().is_none() {
        println!("SKIPPED: no device bundle, so no device presets");
        return;
    }
    let Some((dir, copy)) = corpus_copy("fx-chains.zproj", "browser-drag") else {
        return;
    };
    let mut f = Fixture::new();
    let bundle = super::fx::device_bundle().unwrap();
    f.app
        .audio
        .use_device_bundle(&bundle)
        .expect("the bundle opens");
    f.with(|a, _| a.open_path(&copy)).unwrap();
    for (panel, command) in [
        (zonus_app_core::dock_layout::FX, commands::SHOW_FX_PANEL),
        (zonus_app_core::dock_layout::BROWSER, commands::SHOW_BROWSER),
    ] {
        if !f.app.model.layout.is_shown(panel) {
            f.command(command);
        }
    }
    let p = &f.app.session.project;
    let track = p
        .tracks()
        .into_iter()
        .max_by_key(|t| p.effect_ids(*t).len())
        .unwrap();
    f.app.view.select_track(Some(track));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    for _ in 0..3 {
        f.deliver();
    }
    f.h.click_on(Role::Tab, Some("Presets"));
    f.deliver();
    let browser = f.app.views[0].1.browser.as_ref().unwrap();
    let (search, list) = (browser.presets.search(), browser.presets.list());
    let r = f.h.ui.rect(search).unwrap();
    f.h.click(Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
    f.h.type_text("Gentle Glue");
    f.deliver();
    let rows = f.app.fx.preset_rows();
    let at = rows
        .iter()
        .position(|(t, h)| !h && t == "Gentle Glue")
        .unwrap();
    let l = f.h.ui.rect(list).unwrap();
    let from = Point::new(l.x + 40.0, l.y + 22.0 * at as f32 + 11.0);
    f.h.click(from);
    f.deliver();
    // Past the double-click time: the drag's press is a press of its own.
    f.h.advance(std::time::Duration::from_secs(1));
    let graph = f.app.views[0].1.fx.as_ref().unwrap().graph();
    let g = f.h.ui.rect(graph).unwrap();
    let plus = f.app.fx.panel.scene(&f.app.session.project).graph.inserts[0].bounds;
    let to = Point::new(
        g.x + (plus.x + plus.w / 2) as f32,
        g.y + (plus.y + plus.h / 2) as f32,
    );
    let before = f.app.session.project.effect_ids(track).len();
    // Held over a block first: the block it would land on is outlined (C++ `presetHoverBlock`).
    let block = f.app.fx.panel.scene(&f.app.session.project).graph.blocks[0].bounds;
    let on_block = Point::new(
        g.x + (block.x + 20) as f32,
        g.y + (block.y + block.h / 2) as f32,
    );
    f.h.press(zonus_ui::PointerButton::Primary, from);
    for i in 1..=8 {
        let k = i as f32 / 8.0;
        f.h.move_to(Point::new(
            from.x + (on_block.x - from.x) * k,
            from.y + (on_block.y - from.y) * k,
        ));
    }
    let outlined = f.app.views[0]
        .1
        .fx
        .as_ref()
        .unwrap()
        .preset_over(&mut f.h.ui);
    assert!(outlined.is_some(), "the block under the preset is outlined");
    // Moved on to the "+", where it lands.
    f.h.move_to(to);
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let outlined = f.app.views[0]
        .1
        .fx
        .as_ref()
        .unwrap()
        .preset_over(&mut f.h.ui);
    assert!(outlined.is_none(), "and let go after the drop");
    f.deliver();
    assert_eq!(
        f.app.session.project.effect_ids(track).len(),
        before + 1,
        "the preset's device inserted at the plus"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_files_list_moves_with_the_arrows_and_a_press_on_the_selection_keeps_it_for_a_drag() {
    let dir = std::env::temp_dir().join(format!("zonus-files-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for n in ["a.wav", "b.wav", "c.wav"] {
        std::fs::write(dir.join(n), b"").unwrap();
    }
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.app.fx.browser.open_folder(&dir);
    f.with(|a, h| a.show_browser(h.ui()));
    f.deliver();
    let list = f.app.views[0].1.browser.as_ref().unwrap().files_list();
    let o = f.h.ui.rect(list).unwrap();
    let row = |i: usize| Point::new(o.x + 40.0, o.y + 22.0 * i as f32 + 11.0);
    let names = |f: &Fixture| {
        f.app
            .fx
            .browser
            .files_selected()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect::<Vec<_>>()
    };
    f.h.click(row(0));
    f.deliver();
    assert_eq!(names(&f), ["a.wav"]);
    assert!(f.key("Down"), "the list's context takes it");
    f.deliver();
    assert_eq!(names(&f), ["b.wav"], "Down moves the selection");
    assert!(f.key("End"));
    f.deliver();
    assert_eq!(names(&f), ["c.wav"], "End to the last row");
    assert!(f.key("Home"));
    f.deliver();
    assert_eq!(names(&f), ["a.wav"], "Home to the first");

    // Two selected; a press on one of them keeps both, so a drag would carry both.
    f.h.advance(std::time::Duration::from_secs(1));
    // The toggle role's modifier: ⌘ on macOS, Ctrl elsewhere.
    let cmd = if cfg!(target_os = "macos") {
        zonus_ui::Modifiers {
            meta: true,
            ..Default::default()
        }
    } else {
        zonus_ui::Modifiers {
            ctrl: true,
            ..Default::default()
        }
    };
    f.h.hold(cmd);
    f.h.click(row(2));
    f.h.release_modifiers();
    f.deliver();
    assert_eq!(names(&f), ["a.wav", "c.wav"]);
    f.h.advance(std::time::Duration::from_secs(1));
    f.h.press(zonus_ui::PointerButton::Primary, row(0));
    f.deliver();
    assert_eq!(
        names(&f),
        ["a.wav", "c.wav"],
        "the press waits for the release"
    );
    f.h.release(zonus_ui::PointerButton::Primary, row(0));
    f.deliver();
    assert_eq!(
        names(&f),
        ["a.wav"],
        "a click without a drag selects the one"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn up_in_the_files_tab_reads_the_parent_off_the_ui_thread_and_lists_it() {
    let dir = std::env::temp_dir().join(format!("zonus-files-up-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let child = dir.join("Drums");
    std::fs::create_dir_all(&child).unwrap();
    std::fs::write(dir.join("bass.wav"), b"").unwrap();
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.app.fx.browser.open_folder(&child);
    f.with(|a, h| a.show_browser(h.ui()));
    f.deliver();
    f.h.click_on(Role::Button, Some("Up"));
    f.deliver();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let listed = loop {
        f.with(|a, h| a.poll_lane_g(h, std::time::Instant::now()));
        if let Some(l) = f.app.fx.browser.files_listed() {
            break l;
        }
        assert!(
            std::time::Instant::now() < until,
            "the parent was never read"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(listed.0, dir);
    assert_eq!(
        listed.1,
        ["Drums", "bass.wav"],
        "folders first, then the files"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn play_on_a_midi_file_only_stops_the_audition() {
    let dir = std::env::temp_dir().join(format!("zonus-audition-midi-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("song.mid"), b"MThd").unwrap();
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.app.fx.browser.open_folder(&dir);
    f.with(|a, h| a.show_browser(h.ui()));
    f.deliver();
    let list = f.app.views[0].1.browser.as_ref().unwrap().files_list();
    let o = f.h.ui.rect(list).unwrap();
    f.h.click(Point::new(o.x + 40.0, o.y + 11.0));
    f.deliver();
    f.h.click_on(Role::Button, Some("\u{25b6}"));
    f.deliver();
    assert!(
        !f.app.fx.audition_loading(),
        "notes have no sound of their own: nothing read"
    );
    assert!(!f.app.audio.handle.preview_state().is_playing());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_source_the_project_plays_is_auditioned_from_memory_at_once() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "audition-kept") else {
        return;
    };
    let mut f = Fixture::new();
    // Opened as the app opens it: the engine holds its media.
    f.s.folders.push_back(copy.clone());
    f.command(commands::OPEN_PROJECT);
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    // The project's own media file, chosen in the Files tab.
    f.app.fx.browser.open_folder(&copy.join("media"));
    f.with(|a, h| a.show_browser(h.ui()));
    f.deliver();
    let list = f.app.views[0].1.browser.as_ref().unwrap().files_list();
    let o = f.h.ui.rect(list).unwrap();
    f.h.click(Point::new(o.x + 40.0, o.y + 11.0));
    f.deliver();
    f.h.click_on(Role::Button, Some("\u{25b6}"));
    f.deliver();
    // No idle turn: nothing read from disk, the engine already has it.
    let preview = std::sync::Arc::clone(f.app.audio.handle.preview_state());
    for _ in 0..20 {
        f.backend
            .pump(&zonus_io_api::DeviceId("speakers".into()), 2);
        if preview.length() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        preview.length() > 0,
        "the project's own source plays before any read"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A source chosen in the Project Media tab and played is heard and drawn from the project's own
/// media (C++ `bufferForSource`), even when the file it was imported from is gone: the audition
/// read the original path, so such a source played nothing and drew no waveform (the person's
/// report). Its waveform shows as soon as the row is chosen (the person's ask), and stays when it
/// plays.
#[test]
fn a_project_media_source_played_shows_its_waveform() {
    let dir = std::env::temp_dir().join(format!("zonus-audition-media-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    let wav = dir.join("tone.wav");
    super::import::tone(&wav, f.app.audio.rate() as u32);
    let track = f
        .app
        .session
        .project
        .add_track("Vox", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.s.files.push_back(vec![wav.clone()]);
    f.command(commands::IMPORT_AUDIO);
    super::import::finish_import(&mut f);
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.with(|a, h| {
        let b = a.views[0].1.browser.as_ref().unwrap();
        b.select_tab(h.ui(), zonus_app_ui::browser_view::MEDIA_TAB);
        a.show_browser(h.ui());
    });
    f.deliver();
    let list = f.app.views[0].1.browser.as_ref().unwrap().media_list();
    // The original gone since the import (moved, deleted, another machine): the project's own
    // media is what is drawn and played.
    std::fs::remove_file(&wav).unwrap();
    let o = f.h.ui.rect(list).unwrap();
    f.h.click(Point::new(o.x + 40.0, o.y + 11.0));
    f.deliver();
    assert!(
        f.app.fx.browser.media_audition_path().is_some(),
        "the source chosen"
    );
    // Drawn as soon as it is chosen, from its stored summary: no poll, nothing played.
    let wave = |f: &mut Fixture| {
        let b = f.app.views[0].1.browser.as_ref().unwrap();
        b.audition.waveform(&mut f.h.ui)
    };
    let chosen = wave(&mut f);
    assert!(
        chosen.iter().any(|p| *p > 0.01),
        "the waveform shown on the choice: {} peaks",
        chosen.len()
    );
    assert!(!f.app.fx.audition_loading(), "nothing read for it");
    f.h.click_on(Role::Button, Some("\u{25b6}"));
    f.deliver();
    assert!(!wave(&mut f).is_empty(), "playing it keeps the picture");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while f.app.fx.audition_loading() {
        assert!(std::time::Instant::now() < until, "the peaks never came");
        f.with(|a, h| a.poll_audition(h.ui(), std::time::Instant::now()));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let preview = std::sync::Arc::clone(f.app.audio.handle.preview_state());
    for _ in 0..20 {
        f.backend
            .pump(&zonus_io_api::DeviceId("speakers".into()), 2);
        if preview.length() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(preview.length() > 0, "and heard");
    let peaks = f.app.views[0]
        .1
        .browser
        .as_ref()
        .unwrap()
        .audition
        .waveform(&mut f.h.ui);
    let loudest = peaks.iter().fold(0.0f32, |m, p| m.max(*p));
    assert!(
        !peaks.is_empty() && loudest > 0.01,
        "a waveform drawn: {} peaks, the loudest {loudest}",
        peaks.len()
    );
    zonus_model::scratch_media::discard(f.app.session.project.root());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A Project Media row whose media has no stored summary (`.wfc` gone) still shows its waveform
/// when chosen: read on a thread, the bar sweeping meanwhile; nothing plays.
#[test]
fn a_chosen_media_row_without_a_summary_reads_its_waveform_on_a_thread() {
    let dir = std::env::temp_dir().join(format!("zonus-media-nowfc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    let wav = dir.join("tone.wav");
    super::import::tone(&wav, f.app.audio.rate() as u32);
    let track = f
        .app
        .session
        .project
        .add_track("Vox", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.s.files.push_back(vec![wav.clone()]);
    f.command(commands::IMPORT_AUDIO);
    super::import::finish_import(&mut f);
    let peaks_dir = f.app.session.project.peaks_dir().unwrap().to_path_buf();
    for e in std::fs::read_dir(&peaks_dir).unwrap().flatten() {
        let _ = std::fs::remove_file(e.path());
    }
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.with(|a, h| {
        let b = a.views[0].1.browser.as_ref().unwrap();
        b.select_tab(h.ui(), zonus_app_ui::browser_view::MEDIA_TAB);
        a.show_browser(h.ui());
    });
    f.deliver();
    let list = f.app.views[0].1.browser.as_ref().unwrap().media_list();
    let o = f.h.ui.rect(list).unwrap();
    f.h.click(Point::new(o.x + 40.0, o.y + 11.0));
    f.deliver();
    let wave = |f: &mut Fixture| {
        let b = f.app.views[0].1.browser.as_ref().unwrap();
        b.audition.waveform(&mut f.h.ui)
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while wave(&mut f).is_empty() {
        assert!(std::time::Instant::now() < until, "the waveform never came");
        f.with(|a, h| a.poll_audition(h.ui(), std::time::Instant::now()));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(wave(&mut f).iter().any(|p| *p > 0.01), "a real waveform");
    let preview = f.app.audio.handle.preview_state();
    assert_eq!(preview.length(), 0, "nothing played");
    zonus_model::scratch_media::discard(f.app.session.project.root());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Files tab too (the person's ask): a file chosen there shows its waveform in the audition
/// bar without being played -- summarised on a thread, block by block, the bar sweeping meanwhile.
#[test]
fn a_file_chosen_in_the_files_tab_shows_its_waveform_without_playing() {
    let dir = std::env::temp_dir().join(format!("zonus-files-wave-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    super::import::tone(&dir.join("tone.wav"), f.app.audio.rate() as u32);
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.app.fx.browser.open_folder(&dir);
    f.with(|a, h| a.show_browser(h.ui()));
    f.deliver();
    let list = f.app.views[0].1.browser.as_ref().unwrap().files_list();
    let o = f.h.ui.rect(list).expect("the files are laid out");
    f.h.click(Point::new(o.x + 40.0, o.y + 11.0));
    f.deliver();
    assert_eq!(
        f.app.fx.browser.files_audition_path().as_deref(),
        Some(dir.join("tone.wav").as_path()),
        "the file chosen"
    );
    let wave = |f: &mut Fixture| {
        let b = f.app.views[0].1.browser.as_ref().unwrap();
        b.audition.waveform(&mut f.h.ui)
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while wave(&mut f).is_empty() {
        assert!(std::time::Instant::now() < until, "the waveform never came");
        f.with(|a, h| a.poll_audition(h.ui(), std::time::Instant::now()));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(wave(&mut f).iter().any(|p| *p > 0.01), "a real waveform");
    assert_eq!(
        f.app.audio.handle.preview_state().length(),
        0,
        "nothing played"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Until the audition's file is read on its thread: a press waits for that, and so does the playhead.
fn wait_for_audition(f: &mut Fixture) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while f.app.is_audition_loading() {
        assert!(std::time::Instant::now() < until, "the file was never read");
        f.with(|a, h| a.poll_audition(h.ui(), std::time::Instant::now()));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// C++ `AuditionBar::seekFromMouse`: a press in the waveform moves the audition there -- while it
/// plays, and on a chosen file that is not playing yet, which then plays from there.
#[test]
fn a_press_in_the_waveform_moves_the_audition_there() {
    let dir = std::env::temp_dir().join(format!("zonus-wave-seek-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    super::import::tone(&dir.join("tone.wav"), f.app.audio.rate() as u32);
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.app.fx.browser.open_folder(&dir);
    f.with(|a, h| a.show_browser(h.ui()));
    f.deliver();
    let list = f.app.views[0].1.browser.as_ref().unwrap().files_list();
    let o = f.h.ui.rect(list).expect("the files are laid out");
    f.h.click(Point::new(o.x + 40.0, o.y + 11.0));
    f.deliver();
    // Its waveform drawn, nothing playing.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        f.with(|a, h| a.poll_audition(h.ui(), std::time::Instant::now()));
        let b = f.app.views[0].1.browser.as_ref().unwrap();
        if !b.audition.waveform(&mut f.h.ui).is_empty() {
            break;
        }
        assert!(std::time::Instant::now() < until, "the waveform never came");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let wave = f.app.views[0].1.browser.as_ref().unwrap().audition.wave();
    let r = f.h.ui.rect(wave).expect("the waveform laid out");
    let preview = std::sync::Arc::clone(f.app.audio.handle.preview_state());
    let at = |frac: f32| Point::new(r.x + r.w * frac, r.y + r.h / 2.0);
    let settle = |f: &mut Fixture| {
        wait_for_audition(f);
        for _ in 0..40 {
            f.with(|a, h| a.poll_audition(h.ui(), std::time::Instant::now()));
            f.backend
                .pump(&zonus_io_api::DeviceId("speakers".into()), 1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let fraction =
        |p: &zonus_engine::preview::PreviewShared| p.position() as f64 / p.length().max(1) as f64;

    // Not playing: the press plays it from there.
    f.h.click(at(0.5));
    f.deliver();
    settle(&mut f);
    assert!(preview.length() > 0, "it plays");
    let got = fraction(&preview);
    assert!(
        (0.45..0.85).contains(&got),
        "from the middle (played on a little since): {got:.3}"
    );

    // Playing: a press elsewhere moves it there.
    f.h.click(at(0.2));
    f.deliver();
    settle(&mut f);
    let got = fraction(&preview);
    assert!(
        (0.15..0.45).contains(&got),
        "moved back to a fifth: {got:.3}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Stop goes back to the start (the person's ask): the playhead drawn there and ▶ playing from
/// it; a newly chosen file shows its playhead at its start too.
#[test]
fn stop_and_a_new_file_put_the_playhead_at_the_start() {
    let dir = std::env::temp_dir().join(format!("zonus-wave-stop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    super::import::tone(&dir.join("a.wav"), rate);
    super::import::tone(&dir.join("b.wav"), rate);
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.app.fx.browser.open_folder(&dir);
    f.with(|a, h| a.show_browser(h.ui()));
    f.deliver();
    let list = f.app.views[0].1.browser.as_ref().unwrap().files_list();
    let o = f.h.ui.rect(list).expect("the files are laid out");
    let row = |i: f32| Point::new(o.x + 40.0, o.y + 11.0 + 22.0 * i);
    let preview = std::sync::Arc::clone(f.app.audio.handle.preview_state());
    let run = |f: &mut Fixture, n: usize| {
        for _ in 0..n {
            f.with(|a, h| a.poll_audition(h.ui(), std::time::Instant::now()));
            f.backend
                .pump(&zonus_io_api::DeviceId("speakers".into()), 1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let drawn = |f: &mut Fixture| {
        let b = f.app.views[0].1.browser.as_ref().unwrap();
        b.audition.progress(&mut f.h.ui)
    };
    f.h.click(row(0.0));
    f.deliver();
    f.h.click_on(Role::Button, Some("\u{25b6}"));
    f.deliver();
    wait_for_audition(&mut f);
    run(&mut f, 30);
    assert!(preview.position() > 0, "it played on");
    assert!(drawn(&mut f).is_some_and(|p| p > 0.0), "the playhead moved");

    f.h.click_on(Role::Button, Some("\u{25a0}"));
    f.deliver();
    run(&mut f, 3);
    assert_eq!(drawn(&mut f), Some(0.0), "Stop: the playhead at the start");
    assert_eq!(preview.position(), 0, "and the audition there");

    f.h.click_on(Role::Button, Some("\u{25b6}"));
    f.deliver();
    run(&mut f, 2);
    let from = preview.position() as f64 / preview.length().max(1) as f64;
    assert!(from < 0.2, "▶ plays from the start: {from:.3}");

    // Another file chosen while this one plays: its playhead at its start.
    f.h.click(row(1.0));
    f.deliver();
    run(&mut f, 3);
    assert_eq!(
        drawn(&mut f),
        Some(0.0),
        "a new file: the playhead at its start"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Run in a child so the SDK's process-wide preset root never races other tests or touches
/// the person's presets. The child uses the real Rust bundle and the browser's row menu.
#[test]
fn browser_deletes_a_user_preset_without_a_device_on_a_track() {
    const CHILD: &str = "ZONUS_PRESET_DELETE_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let bundle = std::env::var_os("ZONUS_RUST_DEVICES_CLAP")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../../devices/build-rust/ZonusDevices.clap")
            });
        if !bundle.exists() {
            println!("SKIPPED: no Rust device bundle for the browser deletion regression");
            return;
        }
        let root =
            std::env::temp_dir().join(format!("zonus-preset-delete-{}", zonus_box::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "browser_deletes_a_user_preset_without_a_device_on_a_track",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("ZONUS_RUST_DEVICES_CLAP", bundle.canonicalize().unwrap())
            .env("ZONUS_USER_PRESET_ROOT", &root)
            .status();
        std::fs::remove_dir_all(root).unwrap();
        assert!(
            result.unwrap().success(),
            "the isolated browser regression failed"
        );
        return;
    }
    use zonus_plugin_api::PluginInstance;
    use zonus_plugin_host::clap::{ClapInstance, ClapLibrary};
    let bundle = std::env::var_os("ZONUS_RUST_DEVICES_CLAP")
        .map(PathBuf::from)
        .expect("set ZONUS_RUST_DEVICES_CLAP to the Rust bundle for this regression");
    let root = PathBuf::from(std::env::var_os("ZONUS_USER_PRESET_ROOT").unwrap());
    assert!(root.is_absolute());
    let library = ClapLibrary::open(&bundle).unwrap();
    let name = "Browser delete regression";
    // The same name under another device must survive: deletion uses the row's device ID.
    for id in ["gain", "compressor"] {
        let mut instance = ClapInstance::create(
            library.clone(),
            &format!("{}{}", zonus_plugin_host::devices::DEVICE_ID_PREFIX, id),
            None,
        )
        .unwrap();
        assert!(instance.zonus().unwrap().save_user_preset(name));
        assert!(!instance.is_activated());
    }
    let mut f = Fixture::new();
    f.app.audio.use_device_bundle(&bundle).unwrap();
    f.app
        .fx
        .panel
        .set_registry(super::super::fx::device_registry(&[&library]));
    f.command(commands::BROWSE_PRESETS);
    f.with(|a, h| {
        a.presets_event(
            h,
            zonus_app_ui::presets_tab_view::PresetsAction::Search(name.into()),
        )
    });
    f.deliver();
    let before = format!(
        "{:?}",
        f.app
            .session
            .project
            .graph()
            .all_boxes()
            .collect::<Vec<_>>()
    );
    let history = f.app.session.project.graph().history_steps();
    let dirty = f.app.session.is_dirty();
    let windows = f.s.opened.len();
    let choose_delete = |f: &mut Fixture, device_name: &str| {
        let rows = f.app.fx.preset_rows();
        // Find the exact device header, then its only matching preset.
        let header = rows
            .iter()
            .position(|(t, h)| *h && t == device_name)
            .unwrap();
        assert_eq!(rows[header + 1], (name.into(), false));
        let list = f.app.views[0].1.browser.as_ref().unwrap().presets.list();
        let r = f.h.ui.rect(list).unwrap();
        f.h.right_click(Point::new(
            r.x + 40.0,
            r.y + 22.0 * (header + 1) as f32 + 11.0,
        ));
        f.deliver();
        f.h.click_on(Role::MenuItem, Some("Delete"));
        f.deliver();
    };
    for answer in [Some(1), None] {
        f.s.answers.push_back(answer);
        choose_delete(&mut f, "Gain");
        assert!(
            root.join("gain").join(format!("{name}.json")).exists(),
            "Cancel or dismissal preserves the preset"
        );
    }
    f.s.answers.push_back(Some(0));
    choose_delete(&mut f, "Gain");
    assert!(
        !root.join("gain").join(format!("{name}.json")).exists(),
        "Delete removes the exact device's preset without a track instance"
    );
    assert!(
        root.join("compressor")
            .join(format!("{name}.json"))
            .exists()
    );
    assert_eq!(
        f.app.fx.preset_rows().iter().filter(|(_, h)| !h).count(),
        1,
        "discovery refresh leaves only Compressor's preset"
    );
    // A stale discovered row whose file disappeared: the extension rejects deletion, and the
    // browser reports that failure rather than silently claiming success.
    std::fs::remove_file(root.join("compressor").join(format!("{name}.json"))).unwrap();
    f.s.answers.push_back(Some(0));
    choose_delete(&mut f, "Compressor");
    assert_eq!(
        f.app.status_scene(std::time::Instant::now()).message,
        Some(format!("\"{name}\" was not deleted"))
    );
    assert!(f.app.fx.preset_rows().is_empty());

    // A row can also outlive its library: say why it cannot be deleted, keeping the file.
    let mut instance = ClapInstance::create(
        library.clone(),
        &format!("{}gain", zonus_plugin_host::devices::DEVICE_ID_PREFIX),
        None,
    )
    .unwrap();
    assert!(instance.zonus().unwrap().save_user_preset(name));
    drop(instance);
    f.app.refill_presets();
    f.with(|a, h| a.show_presets_tab(h.ui()));
    f.deliver();
    f.app.audio.devices.clear();
    f.s.answers.push_back(Some(0));
    choose_delete(&mut f, "Gain");
    assert!(
        f.app
            .status_scene(std::time::Instant::now())
            .message
            .is_some_and(|s| s.contains("unavailable"))
    );
    assert!(root.join("gain").join(format!("{name}.json")).exists());
    assert_eq!(
        format!(
            "{:?}",
            f.app
                .session
                .project
                .graph()
                .all_boxes()
                .collect::<Vec<_>>()
        ),
        before
    );
    assert_eq!(f.app.session.project.graph().history_steps(), history);
    assert_eq!(f.app.session.is_dirty(), dirty);
    assert_eq!(f.s.opened.len(), windows, "no device editor is opened");
}
