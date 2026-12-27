//! The FX chain panel driven as the app is (lane G): it follows the selected track, a click on a
//! block's badge flips its flag in one undo step, a block dragged below the last moves it.
//! `ZONUS_FX_SNAPSHOT=<file.ppm>` also renders the window, the panel in it, for a look.

use super::*;
use zonus_app_core::dock_layout::FX;
use zonus_app_core::fx_graph_layout::badges;
use zonus_model::project::ALL_CHANNELS;
use zonus_ui::{Point, PointerButton};

/// The device bundle the FX tests run the corpus's devices on. Without one every device is a
/// stand-in, which has no badges.
pub(super) fn device_bundle() -> Option<PathBuf> {
    super::devices::bundle()
}

/// The corpus's FX project open, the FX panel shown and the first track with devices selected.
pub(super) fn fx_fixture(tag: &str) -> Option<(Fixture, zonus_box::Uuid, PathBuf)> {
    let (dir, copy) = corpus_copy("fx-chains.zproj", tag)?;
    let mut f = Fixture::new();
    if let Some(b) = device_bundle() {
        f.app.audio.use_device_bundle(&b).expect("the bundle opens");
    }
    f.with(|a, _| a.open_path(&copy)).unwrap();
    if !f.app.model.layout.is_shown(FX) {
        f.command(commands::SHOW_FX_PANEL);
    }
    let p = &f.app.session.project;
    let track = p
        .tracks()
        .into_iter()
        .find(|t| p.effect_ids(*t).len() >= 2)
        .expect("a track with two devices");
    f.app.view.select_track(Some(track));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    for _ in 0..3 {
        f.deliver();
    }
    Some((f, track, dir))
}

/// The window into `ZONUS_FX_SNAPSHOT`, with `suffix` before its extension.
fn snapshot_if_asked(f: &mut Fixture, suffix: &str) {
    let win = f.app.main_window().unwrap();
    snapshot_window_if_asked(f, win, suffix);
}

/// Window `win` into `ZONUS_FX_SNAPSHOT`, with `suffix` before its extension.
pub(super) fn snapshot_window_if_asked(f: &mut Fixture, win: WindowKey, suffix: &str) {
    snapshot_window_into(f, win, "ZONUS_FX_SNAPSHOT", suffix);
}

#[test]
fn the_fx_panel_follows_the_track_and_a_badge_and_a_drag_edit_its_chain() {
    let Some((mut f, track, _dir)) = fx_fixture("fx-panel") else {
        return;
    };
    let Some(graph) = f.app.views[0].1.fx.as_ref().map(|p| p.graph()) else {
        panic!("the FX panel was registered");
    };
    let scene = f.app.fx.panel.scene(&f.app.session.project);
    assert_eq!(
        scene.title,
        format!("FX  -  {}", f.app.session.project.track_name(track)),
        "the panel follows the selected track"
    );
    assert!(
        scene.graph.blocks.len() >= 2,
        "its blocks: {:?}",
        scene.graph.blocks
    );
    assert_eq!(
        scene
            .chips
            .iter()
            .map(|c| c.label.as_str())
            .collect::<Vec<_>>(),
        ["pre-pan"],
        "the tree bar shows the default tree's chip"
    );
    assert!(
        scene.chips[0].bounds.h > 10,
        "the chip has a height: {:?}",
        scene.chips[0].bounds
    );
    snapshot_if_asked(&mut f, "");

    let o = f.h.ui.rect(graph).expect("the graph is laid out");
    let first = scene
        .graph
        .blocks
        .iter()
        .min_by_key(|b| b.bounds.y)
        .unwrap();
    let device = first.device;
    let m = badges(first.bounds).mute;
    let at = |x: i32, y: i32| Point::new(o.x + x as f32, o.y + y as f32);
    let muted = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(device)
            .unwrap()
            .get(zonus_model::schema::key::MUTED)
            .to_bool()
    };
    let before = muted(&f);
    f.h.click(at(m.x + m.w / 2, m.y + m.h / 2));
    f.deliver();
    if first.missing.is_some() {
        // No bundle: every device is a stand-in, drawn without badges, so the click selects it.
        assert_eq!(muted(&f), before, "a stand-in has no badge to flip");
        println!("SKIPPED the badge and drag checks: no device bundle, every device a stand-in");
        return;
    }
    assert_ne!(muted(&f), before, "the M badge flips the device's mute");
    f.command(commands::UNDO);
    assert_eq!(muted(&f), before, "one undo step");

    // Dragged below the last stage: it becomes the last.
    let scene = f.app.fx.panel.scene(&f.app.session.project);
    let last = scene
        .graph
        .blocks
        .iter()
        .max_by_key(|b| b.bounds.bottom())
        .unwrap();
    let (fx, fy) = (first.bounds.x + 20, first.bounds.y + first.bounds.h / 2);
    let below = last.bounds.bottom() + 8;
    f.h.press(PointerButton::Primary, at(fx, fy));
    f.deliver();
    f.h.move_to(at(fx, fy + 10));
    f.deliver();
    f.h.move_to(at(fx, below));
    f.deliver();
    f.h.release(PointerButton::Primary, at(fx, below));
    f.deliver();
    let scene = f.app.fx.panel.scene(&f.app.session.project);
    let now_last = scene
        .graph
        .blocks
        .iter()
        .max_by_key(|b| b.bounds.y)
        .unwrap();
    assert_eq!(now_last.device, device, "the dragged block is the last now");
    assert_eq!(f.app.fx.panel.selected(), device, "and stays selected");

    // The header's Bypass latches the whole chain off, and the graph says so.
    f.h.click_on(Role::Button, Some("Bypass"));
    f.deliver();
    let bypassed = f
        .app
        .session
        .project
        .track_box(track)
        .unwrap()
        .get(zonus_model::schema::key::FX_CHAIN_BYPASS)
        .to_bool();
    assert!(
        bypassed && f.app.fx.panel.scene(&f.app.session.project).chain_bypassed,
        "Bypass bypasses the chain"
    );
    snapshot_if_asked(&mut f, "-bypassed");
}

#[test]
fn a_headers_fx_pad_toggles_its_tracks_own_floating_panel() {
    use zonus_app_core::fx_track_panels::panel_id_for;
    use zonus_app_core::track_slots::Slot;
    let Some((mut f, track, _dir)) = fx_fixture("fx-pad") else {
        return;
    };
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let origin = f.h.ui.rect(headers).unwrap();
    let scene = f.app.arrangement.headers(&f.app.view);
    let row = scene
        .rows
        .iter()
        .find(|r| r.id == track)
        .expect("its header");
    let pad = row.slots.get(Slot::Fx);
    // The FX half is the pad's left half; its right half switches the chain.
    let fx_half = Point::new(
        origin.x + pad.x as f32 + pad.w as f32 * 0.25,
        origin.y + pad.y as f32 + pad.h as f32 / 2.0,
    );
    let windows = f.app.views.len();
    f.h.click(fx_half);
    f.deliver();
    let id = panel_id_for(track);
    let w = f
        .app
        .model
        .layout
        .windows
        .iter()
        .find(|w| w.root.contains_panel(&id))
        .expect("the track's panel is in a window");
    assert!(
        !w.is_main && w.always_on_top && f.app.views.len() == windows + 1,
        "a pinned window of its own: main {}, on top {}, views {}",
        w.is_main,
        w.always_on_top,
        f.app.views.len()
    );
    let panel = f.app.fx.tracks.panel(track).expect("its model");
    assert_eq!(panel.track(), track, "the panel shows the pad's track");
    let lit = |f: &Fixture| {
        let scene = f.app.arrangement.headers(&f.app.view);
        scene
            .rows
            .iter()
            .find(|r| r.id == track)
            .is_some_and(|r| r.fx.open)
    };
    assert!(lit(&f), "the pad reads open while its panel is up");
    assert!(
        f.app.mixer.fx_open.contains(&track),
        "and the mixer's FX pad reads open too (C++ `mixer->refresh()`)"
    );
    let bypassed = |f: &Fixture| {
        f.app
            .session
            .project
            .track_box(track)
            .unwrap()
            .get(zonus_model::schema::key::FX_CHAIN_BYPASS)
            .to_bool()
    };
    assert!(!bypassed(&f), "the FX half does not switch the chain");

    // Selecting another track moves the docked panel, not this one.
    let other = f.app.session.project.tracks()[0];
    f.app.view.select_track(Some(other));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    assert_eq!(f.app.fx.tracks.panel(track).map(|p| p.track()), Some(track));

    // A click on a badge in its own window edits its own track's chain.
    let float = f
        .app
        .views
        .iter()
        .find(|(_, v)| {
            f.app
                .model
                .layout
                .windows
                .iter()
                .any(|w| w.id == v.window && w.root.contains_panel(&id))
        })
        .map(|(k, _)| *k)
        .expect("the panel's window");
    f.h.set_window(float);
    f.h.frame();
    f.deliver();
    let graph = f.app.fx.track_view(track).unwrap().graph();
    let o = f.h.ui.rect(graph).expect("its graph is laid out");
    let scene = f
        .app
        .fx
        .tracks
        .panel(track)
        .unwrap()
        .scene(&f.app.session.project);
    let first = scene
        .graph
        .blocks
        .iter()
        .min_by_key(|b| b.bounds.y)
        .unwrap();
    let m = badges(first.bounds).mute;
    let muted = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(first.device)
            .unwrap()
            .get(zonus_model::schema::key::MUTED)
            .to_bool()
    };
    let before = muted(&f);
    f.h.click(Point::new(
        o.x + (m.x + m.w / 2) as f32,
        o.y + (m.y + m.h / 2) as f32,
    ));
    f.deliver();
    if first.missing.is_some() {
        assert_eq!(muted(&f), before, "a stand-in has no badge to flip");
    } else {
        assert_ne!(muted(&f), before, "its M badge mutes its track's device");
    }
    snapshot_window_if_asked(&mut f, float, "-track");
    // The same window in the floating variant (the shell sets it on every floating window).
    f.h.ui
        .set_window_variant(float, Some(zonus_ui::tokens::FLOATING));
    f.h.frame();
    snapshot_window_if_asked(&mut f, float, "-track-floating");
    let main = f.app.main_window().unwrap();
    f.h.set_window(main);

    // The pad again: put away.
    f.h.click(fx_half);
    f.deliver();
    assert!(
        !f.app.model.layout.mentions_panel(&id) && f.app.fx.tracks.panel(track).is_none(),
        "the second press puts it away"
    );
    assert!(!lit(&f), "and the pad no longer reads open");
    assert_eq!(f.app.views.len(), windows, "its window is gone");
}

#[test]
fn a_tracks_panel_reopened_keeps_its_width() {
    use zonus_app_core::fx_track_panels::panel_id_for;
    use zonus_app_core::track_slots::Slot;
    let Some((mut f, track, _dir)) = fx_fixture("fx-reopen") else {
        return;
    };
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let origin = f.h.ui.rect(headers).unwrap();
    let scene = f.app.arrangement.headers(&f.app.view);
    let pad = scene
        .rows
        .iter()
        .find(|r| r.id == track)
        .unwrap()
        .slots
        .get(Slot::Fx);
    let fx_half = Point::new(
        origin.x + pad.x as f32 + pad.w as f32 * 0.25,
        origin.y + pad.y as f32 + pad.h as f32 / 2.0,
    );
    let id = panel_id_for(track);
    let mut widths = Vec::new();
    for _ in 0..3 {
        f.h.click(fx_half);
        f.deliver();
        let float = f
            .app
            .views
            .iter()
            .find(|(_, v)| {
                f.app
                    .model
                    .layout
                    .windows
                    .iter()
                    .any(|w| w.id == v.window && w.root.contains_panel(&id))
            })
            .map(|(k, _)| *k)
            .expect("its window");
        f.h.set_window(float);
        f.h.frame();
        f.deliver();
        // What the panel lays out, not only the widget: a reopened panel's model must know its
        // size and its tree bar (the person saw the graph squeezed to nothing and no chips).
        let graph = f.app.fx.track_view(track).unwrap().graph();
        let scene = f
            .app
            .fx
            .tracks
            .panel(track)
            .unwrap()
            .scene(&f.app.session.project);
        let widest = scene
            .graph
            .blocks
            .iter()
            .map(|b| b.bounds.w)
            .max()
            .unwrap_or(0) as f32;
        assert!(
            !scene.chips.is_empty(),
            "the tree chips on opening {}",
            widths.len() + 1
        );
        widths.push(widest.min(f.h.ui.rect(graph).map_or(0.0, |r| r.w)));
        let main = f.app.main_window().unwrap();
        f.h.set_window(main);
        f.h.click(fx_half);
        f.deliver();
    }
    assert!(
        widths.iter().all(|w| (w - widths[0]).abs() < 1.0) && widths[0] > 200.0,
        "the widest block on each opening: {widths:?}"
    );
}

#[test]
fn a_plus_opens_the_plug_in_browser_and_the_typed_choice_is_inserted_there() {
    if device_bundle().is_none() {
        println!("SKIPPED: no device bundle, so no built-in devices to list");
        return;
    }
    let Some((mut f, track, _dir)) = fx_fixture("fx-browser") else {
        return;
    };
    let graph = f.app.views[0].1.fx.as_ref().map(|p| p.graph()).unwrap();
    let o = f.h.ui.rect(graph).expect("the graph is laid out");
    let scene = f.app.fx.panel.scene(&f.app.session.project);
    let plus = scene.graph.inserts.first().expect("a \"+\"").bounds;
    let before = f.app.session.project.effect_ids(track);
    f.h.click(Point::new(
        o.x + (plus.x + plus.w / 2) as f32,
        o.y + (plus.y + plus.h / 2) as f32,
    ));
    f.deliver();
    assert!(
        f.h.access().find(Role::Dialog, None).is_some(),
        "the browser opened at the \"+\" {plus:?} of {:?}:\n{}",
        scene.graph.inserts,
        f.h.access().outline()
    );
    snapshot_if_asked(&mut f, "-browser");
    f.h.type_text("plate");
    f.deliver();
    f.h.shortcut("Enter");
    f.deliver();
    assert!(
        f.h.access().find(Role::Dialog, None).is_none(),
        "the browser closed on the choice"
    );
    let after = f.app.session.project.effect_ids(track);
    let added: Vec<_> = after.iter().filter(|d| !before.contains(d)).collect();
    assert_eq!(
        added.len(),
        1,
        "one device inserted: {before:?} -> {after:?}"
    );
    let device = *added[0];
    let id = f
        .app
        .session
        .project
        .graph()
        .get_box(device)
        .map(|b| b.get(zonus_model::schema::key::DEVICE_ID).to_text());
    assert!(
        id.as_deref().is_some_and(|i| i.contains("plate")),
        "the typed one: {id:?}"
    );
    assert!(
        f.app.fx.devices.windows.devices().contains(&device),
        "its editor's window opened"
    );
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.effect_ids(track),
        before,
        "one undo step"
    );
}

#[test]
fn the_preset_button_saves_the_tracks_chain_and_lists_it_to_apply() {
    let Some((mut f, track, dir)) = fx_fixture("fx-chain-presets") else {
        return;
    };
    let chains = dir.join("FX Presets");
    std::fs::create_dir_all(&chains).unwrap();
    f.app.fx.presets.set_folder(chains.clone());
    let main = f.app.main_window().unwrap();

    // Preset, then Save Chain... in its menu: the dialog in a window of its own.
    f.h.click_on(Role::Button, Some("Preset"));
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Save Chain\u{2026}"));
    f.deliver();
    let dialog = f
        .app
        .fx
        .presets
        .dialog_window()
        .expect("the Save Chain dialog opened");
    f.h.set_window(dialog);
    f.h.frame();
    snapshot_window_if_asked(&mut f, dialog, "-save-chain");
    f.h.type_text("Test chain");
    f.deliver();
    f.h.shortcut("Enter");
    f.deliver();
    let file = zonus_model::fx_preset::file_for(&chains, "Test chain");
    assert!(file.is_file(), "the chain was written: {}", file.display());
    assert_eq!(
        f.app.fx.presets.dialog_window(),
        None,
        "the dialog closed once saved"
    );

    // Applied to another track from the same menu, in one undo step.
    let p = &mut f.app.session.project;
    let other = p.add_track("Empty", zonus_box::Uuid::nil());
    let devices = p.effect_ids(track).len();
    f.app.view.select_track(Some(other));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.h.set_window(main);
    f.deliver();
    f.h.click_on(Role::Button, Some("Preset"));
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Test chain"));
    f.deliver();
    assert_eq!(
        f.app.session.project.effect_ids(other).len(),
        devices,
        "the chain applied to the track shown"
    );
    f.command(commands::UNDO);
    assert!(
        f.app.session.project.effect_ids(other).is_empty(),
        "one undo step"
    );

    // In the Browser's Presets tab, a second click on the chain's name renames it once the
    // double-click time has passed (C++ `ClickToEdit`).
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.deliver();
    f.h.click_on(Role::Tab, Some("Presets"));
    f.deliver();
    f.h.click_on(Role::Button, Some("Chains"));
    f.deliver();
    let rows = f.app.fx.preset_rows();
    let at = rows
        .iter()
        .position(|(t, h)| !h && t == "Test chain")
        .unwrap_or_else(|| panic!("the chain listed: {rows:?}"));
    let list = f.app.views[0].1.browser.as_ref().unwrap().presets.list();
    let o = f.h.ui.rect(list).unwrap();
    let row = Point::new(o.x + 40.0, o.y + 22.0 * at as f32 + 11.0);
    f.h.click(row);
    f.deliver();
    f.h.advance(std::time::Duration::from_secs(1));
    f.h.click(row);
    f.deliver();
    let later = std::time::Instant::now() + std::time::Duration::from_secs(1);
    f.with(|a, h| a.poll_lane_g(h, later));
    f.deliver();
    f.key("Cmd+A");
    f.h.type_text("Renamed chain");
    f.h.shortcut("Enter");
    f.deliver();
    assert!(
        zonus_model::fx_preset::file_for(&chains, "Renamed chain").is_file(),
        "renamed in its folder"
    );

    // Tab in the rename goes on to the next chain's name.
    std::fs::copy(
        zonus_model::fx_preset::file_for(&chains, "Renamed chain"),
        zonus_model::fx_preset::file_for(&chains, "Second chain"),
    )
    .unwrap();
    f.with(|a, _| a.refill_presets());
    f.with(|a, h| a.show_presets_tab(h.ui()));
    f.deliver();
    let rows = f.app.fx.preset_rows();
    let at = rows
        .iter()
        .position(|(t, h)| !h && t == "Renamed chain")
        .unwrap_or_else(|| panic!("listed: {rows:?}"));
    let row = Point::new(o.x + 40.0, o.y + 22.0 * at as f32 + 11.0);
    f.h.advance(std::time::Duration::from_secs(1));
    f.h.click(row);
    f.deliver();
    f.h.advance(std::time::Duration::from_secs(1));
    f.h.click(row);
    f.deliver();
    let later = std::time::Instant::now() + std::time::Duration::from_secs(1);
    f.with(|a, h| a.poll_lane_g(h, later));
    f.deliver();
    f.key("Cmd+A");
    f.h.type_text("Alpha");
    f.h.shortcut("Tab");
    f.deliver();
    f.key("Cmd+A");
    f.h.type_text("Zeta");
    f.h.shortcut("Enter");
    f.deliver();
    for name in ["Alpha", "Zeta"] {
        assert!(
            zonus_model::fx_preset::file_for(&chains, name).is_file(),
            "{name} renamed, the second through Tab"
        );
    }

    // Delete in the row's menu asks in the app's own dialog first; Cancel keeps the file (the
    // Delete answer moves it to the person's real Trash, so it is not taken here).
    let rows = f.app.fx.preset_rows();
    let at = rows
        .iter()
        .position(|(t, h)| !h && t == "Alpha")
        .unwrap_or_else(|| panic!("listed: {rows:?}"));
    let row = Point::new(o.x + 40.0, o.y + 22.0 * at as f32 + 11.0);
    let asked = f.s.alerts.len();
    f.s.answers.push_back(Some(1));
    f.h.right_click(row);
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Delete"));
    f.deliver();
    let titles: Vec<&str> = f.s.alerts[asked..]
        .iter()
        .map(|a| a.title.as_str())
        .collect();
    assert_eq!(titles, ["Delete chain"], "asked once, before anything went");
    assert!(f.app.questions.is_empty(), "the dialog answered and closed");
    assert!(
        zonus_model::fx_preset::file_for(&chains, "Alpha").is_file(),
        "Cancel kept the chain"
    );
}

#[test]
fn the_browsers_files_tab_imports_a_double_clicked_file_at_the_playhead() {
    let Some((mut f, _track, dir)) = fx_fixture("browser-files") else {
        return;
    };
    let folder = dir.join("song.zproj").join("media");
    let wav = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().to_string())
        .find(|n| n.ends_with(".wav"))
        .expect("a wav in the corpus project");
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
    let clips = |f: &Fixture| f.app.session.project.graph().all_boxes().count();
    let before = clips(&f);
    let list = f.app.views[0]
        .1
        .browser
        .as_ref()
        .expect("the Browser was registered")
        .files_list();
    let o = f.h.ui.rect(list).expect("the files are laid out");
    snapshot_if_asked(&mut f, "-browser-files");
    // The file's row: the folder's importable files, A to Z.
    let index = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| zonus_app_core::import_flow::is_importable_file(&e.path()))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .position(|n| n == wav)
        .unwrap();
    let at = Point::new(o.x + 40.0, o.y + 22.0 * index as f32 + 11.0);
    f.h.double_click(at);
    f.deliver();
    super::import::finish_import(&mut f);
    assert!(
        clips(&f) > before,
        "the double-clicked file was imported: {before} -> {} boxes",
        clips(&f)
    );
}

#[test]
fn the_presets_tab_lists_every_devices_presets_and_a_double_click_uses_one() {
    if device_bundle().is_none() {
        println!("SKIPPED: no device bundle, so no device presets");
        return;
    }
    let Some((mut f, track, _dir)) = fx_fixture("browser-presets") else {
        return;
    };
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.deliver();
    f.h.click_on(Role::Tab, Some("Presets"));
    f.deliver();
    let listed = f.app.fx.preset_rows().iter().filter(|(_, h)| !h).count();
    assert!(
        listed > 400,
        "every device's presets, with no instance: {listed}"
    );
    let search = f.app.views[0].1.browser.as_ref().unwrap().presets.search();
    let r = f.h.ui.rect(search).expect("the search field is laid out");
    f.h.click(Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
    f.h.type_text("Gentle Glue");
    f.deliver();
    let rows = f.app.fx.preset_rows();
    let at = rows
        .iter()
        .position(|(t, h)| !h && t == "Gentle Glue")
        .unwrap_or_else(|| panic!("found by name: {rows:?}"));
    snapshot_if_asked(&mut f, "-browser-presets");
    let list = f.app.views[0].1.browser.as_ref().unwrap().presets.list();
    let o = f.h.ui.rect(list).expect("the rows are laid out");
    let before = f.app.session.project.effect_ids(track);
    let names = |f: &Fixture| {
        f.app
            .session
            .project
            .effect_ids(track)
            .into_iter()
            .map(|d| f.app.session.project.device_preset_name(d))
            .collect::<Vec<_>>()
    };
    f.h.double_click(Point::new(o.x + 40.0, o.y + 22.0 * at as f32 + 11.0));
    f.deliver();
    let after = f.app.session.project.effect_ids(track);
    // Clear filters empties the search field too, not only the query behind it.
    f.h.click_on(Role::Button, Some("Clear filters"));
    f.deliver();
    let typed =
        f.h.ui
            .with_widget::<zonus_ui::TextField, _>(search, |t, _| t.text())
            .unwrap_or_default();
    assert_eq!(typed, "", "the field cleared with the filters");
    assert!(
        after.len() > before.len() || names(&f).iter().any(|n| n == "Gentle Glue"),
        "the preset was used on the track: {:?}",
        names(&f)
    );
}

#[test]
fn command_c_and_v_in_the_focused_fx_panel_copy_a_block_after_the_selection() {
    if device_bundle().is_none() {
        println!("SKIPPED: no device bundle, so no running device to copy");
        return;
    }
    let Some((mut f, track, _dir)) = fx_fixture("fx-copy") else {
        return;
    };
    let graph = f.app.views[0].1.fx.as_ref().unwrap().graph();
    let o = f.h.ui.rect(graph).unwrap();
    let scene = f.app.fx.panel.scene(&f.app.session.project);
    let b = scene
        .graph
        .blocks
        .iter()
        .min_by_key(|b| b.bounds.y)
        .unwrap()
        .bounds;
    f.h.click(Point::new(
        o.x + (b.x + 30) as f32,
        o.y + (b.y + b.h / 2) as f32,
    ));
    f.deliver();
    let before = f.app.session.project.effect_ids(track).len();
    let focused = f.with(|a, h| a.fx_focused(h.ui()));
    let sel = f.app.fx.panel.selected();
    assert!(
        focused.is_some(),
        "the click focused the graph (selected {sel:?})"
    );
    let state = f
        .app
        .session
        .project
        .device_whole_state(sel)
        .map(|s| s.len());
    assert!(state.is_some(), "the selected block runs and has a state");
    assert!(f.key("Cmd+C"), "⌘C taken by the focused panel");
    assert!(f.key("Cmd+V"), "⌘V too");
    f.deliver();
    assert_eq!(
        f.app.session.project.effect_ids(track).len(),
        before + 1,
        "the block pasted after itself"
    );
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.effect_ids(track).len(),
        before,
        "one undo step"
    );
}

#[test]
fn a_block_on_a_wide_track_is_given_its_channels_from_the_strip() {
    if device_bundle().is_none() {
        println!("SKIPPED: no device bundle, so the blocks are stand-ins");
        return;
    }
    let Some((mut f, track, _dir)) = fx_fixture("fx-channels") else {
        return;
    };
    f.app.session.project.set_track_channels(track, 6);
    f.with(|a, h| a.fx_edited(h.ui()));
    f.deliver();
    let graph = f.app.views[0].1.fx.as_ref().unwrap().graph();
    let o = f.h.ui.rect(graph).unwrap();
    let scene = f.app.fx.panel.scene(&f.app.session.project);
    let top = scene
        .graph
        .blocks
        .iter()
        .min_by_key(|b| b.bounds.y)
        .unwrap()
        .clone();
    assert_eq!(
        top.channels.as_deref(),
        Some("1/2"),
        "the block says its pair"
    );
    f.h.click(Point::new(
        o.x + (top.bounds.x + 30) as f32,
        o.y + (top.bounds.y + top.bounds.h / 2) as f32,
    ));
    f.deliver();
    f.deliver();
    snapshot_if_asked(&mut f, "-channels");
    f.h.click_on(Role::ComboBox, Some("Channels"));
    f.deliver();
    f.h.click_on(Role::MenuItemCheckBox, Some("3/4"));
    f.deliver();
    let p = &f.app.session.project;
    assert_eq!(
        (
            p.effect_channel_offset(top.device),
            p.effect_channel_count(top.device)
        ),
        (2, 0),
        "3/4 chosen"
    );
    let shown = f.app.fx.panel.scene(p).graph.blocks;
    let label = shown.iter().find(|b| b.device == top.device).unwrap();
    assert_eq!(
        label.channels.as_deref(),
        Some("3/4"),
        "and the block says so"
    );
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.effect_channel_offset(top.device),
        0,
        "one undo step"
    );

    // The whole track asked of a device whose main port is stereo: the engine runs it on two
    // (lane A2's `device_widths`), and the picker says so.
    f.h.click_on(Role::ComboBox, Some("Channels"));
    f.deliver();
    f.h.click_on(Role::MenuItemCheckBox, Some("All (1-6)"));
    f.deliver();
    let p = &f.app.session.project;
    assert_eq!(
        p.effect_channel_count(top.device),
        ALL_CHANNELS,
        "All chosen"
    );
    let ran = f
        .app
        .audio
        .handle
        .device_widths()
        .into_iter()
        .find(|(d, _)| *d == top.device);
    let strip = f.app.fx.panel.scene(p).strip;
    let text = strip.window.map(|w| w.text);
    assert_eq!(
        text.as_deref(),
        Some("All (on 1/2)"),
        "what runs, beside what was asked (the engine says {ran:?})"
    );
}

#[test]
fn a_block_clicked_while_the_presets_tab_shows_filters_it_to_that_device() {
    let Some((mut f, _track, _dir)) = fx_fixture("presets-follow") else {
        return;
    };
    // The top block, where it is on screen now.
    let click_top = |f: &mut Fixture| {
        let graph = f.app.views[0].1.fx.as_ref().unwrap().graph();
        let o = f.h.ui.rect(graph).unwrap();
        let top = f
            .app
            .fx
            .panel
            .scene(&f.app.session.project)
            .graph
            .blocks
            .iter()
            .min_by_key(|b| b.bounds.y)
            .unwrap()
            .clone();
        f.h.click(Point::new(
            o.x + (top.bounds.x + 30) as f32,
            o.y + (top.bounds.y + top.bounds.h / 2) as f32,
        ));
        f.deliver();
        top.device
    };
    // The Browser not showing: a click is not a request to open it.
    click_top(&mut f);
    assert_eq!(f.app.fx.preset_device(), "");

    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER)
    {
        f.command(commands::SHOW_BROWSER);
    }
    f.deliver();
    f.h.click_on(Role::Tab, Some("Presets"));
    f.deliver();
    let device = click_top(&mut f);
    let want = f
        .app
        .session
        .project
        .graph()
        .get_box(device)
        .map(|b| b.get(zonus_model::schema::key::DEVICE_ID).to_text())
        .unwrap_or_default();
    assert!(!want.is_empty(), "a built-in device");
    assert_eq!(
        f.app.fx.preset_device(),
        want,
        "the tab follows the clicked device"
    );
}
