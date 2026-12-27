//! The plug-ins this machine has, as the app uses them (lane G): a scanned plug-in is listed in
//! the browser behind "+", chosen there, inserted, and made by the engine -- not a stand-in.

use super::*;
use zonus_ui::Point;

#[path = "gui_tests_missing_devices.rs"]
mod missing_devices;

const GAIN_JSFX: &str =
    "desc:Zonus Test Gain\nslider1:0<-12,12,1>Gain (dB)\n@sample\nspl0 *= 1;\nspl1 *= 1;\n";

// The host only runs JSFX on macOS. On Linux use the editorless
// Simple amplifier from swh-lv2, with the same zero dB default.
fn gain_plugin(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    if cfg!(target_os = "macos") {
        let file = dir.join("test-gain.jsfx");
        std::fs::write(&file, GAIN_JSFX).unwrap();
        return Some(file);
    }
    let file = std::path::PathBuf::from("/usr/lib/lv2/amp-swh.lv2");
    if !file.is_dir() {
        println!("SKIPPED: no {} on this machine", file.display());
        return None;
    }
    Some(file)
}

#[cfg(target_os = "macos")]
#[test]
fn restored_plugin_state_does_not_prompt_to_save_on_close() {
    let dir = super::rig::scratch("close-with-plugin");
    let file = dir.join("test-gain.jsfx");
    std::fs::write(&file, GAIN_JSFX).unwrap();
    let found = zonus_plugin_host::formats::scan_file(&file, &[]).unwrap();
    let plugin = &found[0];
    let reference = zonus_engine::plugin_refs::stored_ref_of(plugin);
    let path = dir.join("Song.zproj");

    let fixture = || {
        let mut f = Fixture::new();
        f.app.audio.use_device_bundles(&[]).unwrap();
        f.app.adopt_known_plugins_for_tests(found.clone());
        f
    };
    let mut f = fixture();
    let p = &mut f.app.session.project;
    let track = p.add_track("Vox", zonus_box::Uuid::nil());
    let device = p.add_plugin_effect(track, &reference);
    f.with(|a, h| a.fx_edited(h.ui()));
    assert!(stand_ins(&mut f).is_empty());
    f.s.saves.push_back(path.clone());
    assert!(f.key("Cmd+S"));
    let manifest = std::fs::read(path.join("project.json")).unwrap();
    let saved = zonus_app_core::session::Session::open(&path).unwrap();
    let saved_device = saved.project.graph().get_box(device).unwrap();
    assert!(saved_device.has(zonus_model::schema::key::PLUGIN_STATE));
    assert!(!saved_device.has(&zonus_model::schema::param_key("slider1")));
    drop(f);

    let mut f = fixture();
    f.s.folders.push_back(path.clone());
    f.command(commands::OPEN_PROJECT);
    assert_eq!(f.app.session.opened_from(), Some(path.as_path()));
    assert!(stand_ins(&mut f).is_empty());
    f.with(|a, h| a.pump_device_turn(h, std::time::Instant::now()));
    let main = f.app.main_window().unwrap();
    f.with(|a, h| a.close_requested(h, main));
    assert!(f.s.alerts.is_empty(), "{:?}", f.s.alerts);
    assert!(f.s.exited);
    assert_eq!(std::fs::read(path.join("project.json")).unwrap(), manifest);

    let mut f = fixture();
    f.s.folders.push_back(path.clone());
    f.command(commands::OPEN_PROJECT);
    let main = f.app.main_window().unwrap();
    f.command(commands::ADD_TRACK);
    f.with(|a, h| a.close_requested(h, main));
    assert_eq!(f.s.alerts.last().unwrap().title, "Save changes?");
    assert!(!f.s.exited);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_scanned_plug_in_is_offered_by_the_browser_and_made_by_the_engine() {
    let Some(bundle) = super::fx::device_bundle() else {
        println!("SKIPPED: no device bundle, so no device factory");
        return;
    };
    let dir = std::env::temp_dir().join(format!("zonus-plugins-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let Some(file) = gain_plugin(&dir) else {
        return;
    };
    let found = zonus_plugin_host::formats::scan_file(&file, &[]).expect("the gain plug-in reads");
    assert_eq!(found.len(), 1, "{found:?}");
    let plugin_name = found[0].name.clone();

    let mut f = Fixture::new();
    f.app
        .audio
        .use_device_bundle(&bundle)
        .expect("the bundle opens");
    f.app.audio.set_known_plugins(found.clone());
    f.app.fx.plugins.known = found;
    if !f.app.model.layout.is_shown(zonus_app_core::dock_layout::FX) {
        f.command(commands::SHOW_FX_PANEL);
    }
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    for _ in 0..3 {
        f.deliver();
    }
    let graph = f.app.views[0].1.fx.as_ref().unwrap().graph();
    let o = f.h.ui.rect(graph).unwrap();
    let plus = f.app.fx.panel.scene(&f.app.session.project).graph.inserts[0].bounds;
    f.h.click(Point::new(
        o.x + (plus.x + plus.w / 2) as f32,
        o.y + (plus.y + plus.h / 2) as f32,
    ));
    f.deliver();
    f.h.type_text(&plugin_name);
    f.deliver();
    f.h.shortcut("Enter");
    f.deliver();
    let ids = f.app.session.project.effect_ids(t);
    assert_eq!(ids.len(), 1, "the plug-in inserted from the browser");
    let missing: Vec<_> = f
        .app
        .audio
        .handle
        .devices_mut()
        .map(|s| s.missing().into_iter().map(|m| m.device_box).collect())
        .unwrap_or_default();
    let made = f
        .app
        .audio
        .handle
        .devices_mut()
        .is_some_and(|mut s| s.get_mut(ids[0]).is_some());
    assert!(
        made && !missing.contains(&ids[0]),
        "made by the engine, not a stand-in (made {made}, missing {missing:?})"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Hand-found (2026-11-13): an app started without the built-in devices' bundles beside it
/// (`target/release/zonus` run as built) had no device factory at all, so every plug-in chosen
/// from the browser became a stand-in, "not installed", although the scan had found it.
#[test]
fn a_scanned_plug_in_is_made_without_the_device_bundles() {
    let dir = std::env::temp_dir().join(format!("zonus-plugins-nb-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // JSFX is hosted on macOS only; elsewhere the plug-in of the report, Ardour's ACE EQ (LV2).
    let file = if cfg!(target_os = "macos") {
        let file = dir.join("test-gain.jsfx");
        std::fs::write(&file, GAIN_JSFX).unwrap();
        file
    } else {
        std::path::PathBuf::from("/usr/lib/lv2/a-eq.lv2")
    };
    if !file.exists() {
        println!("SKIPPED: no {} on this machine", file.display());
        return;
    }
    let found = zonus_plugin_host::formats::scan_file(&file, &[]).expect("the plug-in reads");

    let mut f = Fixture::new();
    // What start-up does when it finds no bundle beside the app.
    let _ = f.app.audio.use_device_bundles(&[]);
    f.app.adopt_known_plugins_for_tests(found.clone());
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    let reference = zonus_engine::plugin_refs::stored_ref_of(&found[0]);
    let id = f.app.session.project.add_plugin_effect(t, &reference);
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.fx_edited(h.ui()));
    f.deliver();
    let missing = stand_ins(&mut f);
    let made = f
        .app
        .audio
        .handle
        .devices_mut()
        .is_some_and(|mut s| s.get_mut(id).is_some());
    assert!(
        made && !missing.contains(&id),
        "made by the engine, not a stand-in (made {made}, missing {missing:?})"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn stand_ins(f: &mut Fixture) -> Vec<zonus_box::Uuid> {
    f.app
        .audio
        .handle
        .devices_mut()
        .map(|s| s.missing().into_iter().map(|m| m.device_box).collect())
        .unwrap_or_default()
}

#[test]
fn a_stand_in_comes_back_when_a_scan_finds_its_plug_in() {
    let Some(bundle) = super::fx::device_bundle() else {
        println!("SKIPPED: no device bundle, so no device factory");
        return;
    };
    let dir = std::env::temp_dir().join(format!("zonus-rescan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let Some(file) = gain_plugin(&dir) else {
        return;
    };
    let found = zonus_plugin_host::formats::scan_file(&file, &[]).expect("the gain plug-in reads");

    let mut f = Fixture::new();
    f.app
        .audio
        .use_device_bundle(&bundle)
        .expect("the bundle opens");
    let hosted = super::super::fx::plugins::hosted(&found);
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    let fx = p.add_plugin_effect(t, &hosted[0].plugin);
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.fx_edited(h.ui()));
    f.deliver();
    let before = stand_ins(&mut f);
    assert!(
        before.contains(&fx),
        "not known yet: a stand-in ({before:?})"
    );
    assert!(
        f.app
            .fx
            .panel
            .scene(&f.app.session.project)
            .graph
            .blocks
            .iter()
            .any(|b| b.missing.is_some()),
        "the panel marks the stand-in"
    );

    f.with(|a, h| a.plugins_rescanned(h.ui(), found.clone()));
    f.deliver();
    let after = stand_ins(&mut f);
    assert!(
        !after.contains(&fx),
        "made by the engine once the scan knows it ({after:?})"
    );
    let marked = |f: &Fixture| {
        let scene = f.app.fx.panel.scene(&f.app.session.project);
        scene.graph.blocks.iter().any(|b| b.missing.is_some())
    };
    assert!(!marked(&f), "the panel no longer marks it");
    let _ = std::fs::remove_dir_all(&dir);
}

const INDEX: &str = r#"<index version="1" name="Test JSFX">
  <category name="Utility">
    <reapack name="gain.jsfx" type="effect" desc="Test Gain">
      <version name="1.0" author="Zonus"><source>https://example.invalid/gain.jsfx</source></version>
    </reapack>
  </category>
</index>"#;

fn offline_index(_: &str) -> Result<String, String> {
    Ok(INDEX.into())
}

fn offline_download(_: &str, dest: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(dest, GAIN_JSFX).map_err(|e| e.to_string())
}

fn wait_for_jsfx(f: &mut Fixture) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while f
        .with(|a, h| a.poll_lane_g(h, std::time::Instant::now()))
        .is_some()
    {
        assert!(std::time::Instant::now() < until, "the job never finished");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    f.h.frame();
}

#[test]
fn get_jsfx_effects_lists_a_repositorys_effects_and_installs_the_chosen_one() {
    let dir = std::env::temp_dir().join(format!("zonus-jsfx-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut f = Fixture::new();
    f.app
        .fx
        .jsfx
        .offline(offline_index, offline_download, dir.clone());
    f.command(commands::BROWSE_JSFX);
    f.deliver();
    let win = f.app.fx.jsfx.window().expect("the window opened");
    wait_for_jsfx(&mut f);
    f.h.set_window(win);
    f.h.frame();
    let list = f.app.fx.jsfx.list().unwrap();
    let r = f.h.ui.rect(list).expect("the effects are laid out");
    f.h.click(Point::new(r.x + 40.0, r.y + 11.0));
    f.deliver();
    f.h.click_on(Role::Button, Some("Install"));
    f.deliver();
    wait_for_jsfx(&mut f);
    assert!(
        dir.join("Utility/gain.jsfx").is_file(),
        "installed under its category"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A download as slow as somebody else's server, so the install's window has time to show.
fn slow_download(url: &str, dest: &std::path::Path) -> Result<(), String> {
    std::thread::sleep(std::time::Duration::from_millis(300));
    offline_download(url, dest)
}

/// C++ `runWithDeferredProgress`: an install runs behind "Installing <effect>..." with Cancel,
/// which goes once it is done; the window shows only when it is slow.
#[test]
fn a_jsfx_install_shows_its_progress_window_with_cancel() {
    let dir = std::env::temp_dir().join(format!("zonus-jsfx-slow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut f = Fixture::new();
    f.app
        .fx
        .jsfx
        .offline(offline_index, slow_download, dir.clone());
    f.command(commands::BROWSE_JSFX);
    f.deliver();
    let win = f.app.fx.jsfx.window().expect("the window opened");
    wait_for_jsfx(&mut f);
    f.h.set_window(win);
    f.h.frame();
    let list = f.app.fx.jsfx.list().unwrap();
    let r = f.h.ui.rect(list).expect("the effects are laid out");
    f.h.click(Point::new(r.x + 40.0, r.y + 11.0));
    f.deliver();
    f.h.click_on(Role::Button, Some("Install"));
    f.deliver();
    let progress = f
        .with(|a, h| a.show_jsfx_progress(h))
        .expect("the install's progress window");
    let spec = f.s.opened.last().unwrap().clone();
    assert!(
        spec.title.starts_with("Installing ") && spec.title.ends_with('\u{2026}'),
        "titled as C++'s: {}",
        spec.title
    );
    f.h.set_window(progress);
    f.h.frame();
    assert!(
        f.h.access().find(Role::Button, Some("Cancel")).is_some(),
        "an install can be cancelled"
    );
    f.h.set_window(win);
    wait_for_jsfx(&mut f);
    assert!(dir.join("Utility/gain.jsfx").is_file(), "installed");
    assert!(
        f.with(|a, h| a.show_jsfx_progress(h)).is_none(),
        "the window gone with the job"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(target_os = "macos")]
const GFX_JSFX: &str = "desc:Zonus Test Gfx
slider1:0<0,1000,1>Seen
@gfx 200 100
gfx_r=1; gfx_g=0; gfx_b=0; gfx_a=1;
gfx_rect(0,0,gfx_w,gfx_h);
mouse_cap & 1 ? ( slider1 = mouse_x; sliderchange(slider1); );
c = gfx_getchar();
c == 'a' || c == 'A' ? ( slider1 = 777; sliderchange(slider1); );
";

/// The `Seen` slider of the running script.
#[cfg(target_os = "macos")]
fn seen(f: &mut Fixture, fx: zonus_box::Uuid) -> Option<f64> {
    let mut set = f.app.audio.handle.devices_mut()?;
    let i = set.get_mut(fx)?.instance_mut()?;
    let id = i.params().into_iter().find(|p| p.name == "Seen")?.id;
    i.param_value(id)
}

#[cfg(target_os = "macos")]
#[test]
fn a_jsfx_with_gfx_draws_in_its_window_and_takes_the_mouse_and_keys() {
    let Some(bundle) = super::fx::device_bundle() else {
        println!("SKIPPED: no device bundle, so no device factory");
        return;
    };
    let dir = std::env::temp_dir().join(format!("zonus-gfx-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("test-gfx.jsfx");
    std::fs::write(&file, GFX_JSFX).unwrap();
    let found = zonus_plugin_host::formats::scan_file(&file, &[]).expect("the JSFX reads");

    let mut f = Fixture::new();
    f.app
        .audio
        .use_device_bundle(&bundle)
        .expect("the bundle opens");
    f.app.audio.set_known_plugins(found.clone());
    let hosted = super::super::fx::plugins::hosted(&found);
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    let fx = p.add_plugin_effect(t, &hosted[0].plugin);
    f.with(|a, h| a.fx_edited(h.ui()));
    // As Edit asks for it: the window opens after the batch.
    f.app.request_device_window(fx);
    f.deliver();
    f.deliver();
    let frame =
        |f: &mut Fixture| f.with(|a, h| a.poll_software_views(h.ui(), std::time::Instant::now()));
    assert!(frame(&mut f).is_some(), "the view runs frames while open");
    // Its window laid out, the next frame has its size.
    f.deliver();
    let panel = zonus_app_core::device_windows::panel_id_for(fx);
    let win = f
        .app
        .views
        .iter()
        .find(|(_, v)| {
            f.app
                .model
                .layout
                .windows
                .iter()
                .any(|w| w.id == v.window && w.root.contains_panel(&panel))
        })
        .map(|(k, _)| *k)
        .expect("the device's window");
    f.h.set_window(win);
    f.h.frame();
    frame(&mut f);
    f.h.frame();
    snapshot_window_into(&mut f, win, "ZONUS_FX_SNAPSHOT", "-jsfx-gfx");
    let widget = f
        .app
        .fx
        .devices
        .software_widget(fx)
        .expect("its window's view");
    let image = f
        .h
        .ui
        .with_widget::<zonus_app_ui::software_view::SoftwareViewWidget, _>(widget, |w, _| w.frame())
        .flatten()
        .expect("a frame drawn");
    let px = match f.h.ui.image(image) {
        Some(zonus_ui::ImageSource::Raster(r)) => r.pixel(10, 10),
        other => panic!("not a raster: {other:?}"),
    };
    assert_eq!(px, [255, 0, 0, 255], "the script's red, opaque");

    let r = f.h.ui.rect(widget).expect("the view is laid out");
    let at = Point::new(r.x + 50.0, r.y + r.h / 2.0);
    f.h.press(zonus_ui::PointerButton::Primary, at);
    frame(&mut f);
    f.h.release(zonus_ui::PointerButton::Primary, at);
    let x = seen(&mut f, fx);
    assert!(
        x.is_some_and(|x| (45.0..=55.0).contains(&x) || (95.0..=105.0).contains(&x)),
        "the script saw the click at 50 logical pixels (x{{1,2}} for the scale): {x:?}"
    );
    f.h.type_text("a");
    frame(&mut f);
    assert_eq!(seen(&mut f, fx), Some(777.0), "and the key typed");
    // A parameter a device's editor moves during playback comes back as `ParamValue` on the
    // devices' main-thread turn, which reads the device again (`read_device`). Its place still
    // shows the view, so nothing may be said there (the person's report, 2026-10-26: "This device
    // has no editor to show here." over a playing Plex Delay's editor). Called directly: the test
    // host opens no native editor, and a JSFX sends no `ParamValue`.
    f.with(|a, _| {
        a.read_device(fx);
    });
    let note = f.app.device_header(fx).note;
    assert_eq!(note, None, "no note over the view");

    // The device removed takes its window: the frames stop and the image goes.
    f.app.session.project.remove_effect(t, fx);
    f.with(|a, h| {
        a.fx_edited(h.ui());
        a.open_requested_devices(h)
    });
    assert!(frame(&mut f).is_none(), "no frames without a window");
    assert!(f.h.ui.image(image).is_none(), "its last frame let go");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether `device`'s panel is in a window of the layout.
#[cfg(target_os = "macos")]
fn gfx_panel_shown(f: &Fixture, device: zonus_box::Uuid) -> bool {
    let panel = zonus_app_core::device_windows::panel_id_for(device);
    f.app
        .model
        .layout
        .windows
        .iter()
        .any(|w| w.root.contains_panel(&panel))
}

/// The window showing `device`'s panel, laid out and a frame run: the view's widget holds a
/// frame, red where the script drew. The image's id, for letting go of it later.
#[cfg(target_os = "macos")]
fn gfx_view_drawn(f: &mut Fixture, device: zonus_box::Uuid) -> zonus_ui::ImageId {
    let panel = zonus_app_core::device_windows::panel_id_for(device);
    let win = f
        .app
        .views
        .iter()
        .find(|(_, v)| {
            f.app
                .model
                .layout
                .windows
                .iter()
                .any(|w| w.id == v.window && w.root.contains_panel(&panel))
        })
        .map(|(k, _)| *k)
        .expect("the device's window");
    f.h.set_window(win);
    f.h.frame();
    f.with(|a, h| a.poll_software_views(h.ui(), std::time::Instant::now()));
    f.h.frame();
    let widget = f
        .app
        .fx
        .devices
        .software_widget(device)
        .expect("its window's view");
    let image = f
        .h
        .ui
        .with_widget::<zonus_app_ui::software_view::SoftwareViewWidget, _>(widget, |w, _| w.frame())
        .flatten()
        .expect("a frame drawn");
    let px = match f.h.ui.image(image) {
        Some(zonus_ui::ImageSource::Raster(r)) => r.pixel(10, 10),
        other => panic!("not a raster: {other:?}"),
    };
    assert_eq!(px, [255, 0, 0, 255], "the script's red, opaque");
    image
}

/// The person's report of 2026-12-07 (session 4.2): the JSFX editor showed, then its place went
/// dark while the window and its header stayed. What the first test does not cover -- the windows
/// opened and closed around an open view: another device's window (the unpinned one goes with it),
/// the window closed at its tab and opened again, and a rebuild with the view up.
#[cfg(target_os = "macos")]
#[test]
fn a_jsfx_view_survives_the_windows_opened_and_closed_around_it() {
    let Some(bundle) = super::fx::device_bundle() else {
        println!("SKIPPED: no device bundle, so no device factory");
        return;
    };
    let dir = std::env::temp_dir().join(format!("zonus-gfx-life-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let gfx = |name: &str| {
        format!(
            "desc:{name}\nslider1:0<0,1000,1>Seen\n@gfx 200 100\n\
             gfx_r=1; gfx_g=0; gfx_b=0; gfx_a=1;\ngfx_rect(0,0,gfx_w,gfx_h);\n"
        )
    };
    let (a, b, gain) = (
        dir.join("gfx-a.jsfx"),
        dir.join("gfx-b.jsfx"),
        dir.join("gain.jsfx"),
    );
    std::fs::write(&a, gfx("Zonus Test Gfx One")).unwrap();
    std::fs::write(&b, gfx("Zonus Test Gfx Two")).unwrap();
    std::fs::write(&gain, GAIN_JSFX).unwrap();
    let mut found = zonus_plugin_host::formats::scan_file(&a, &[]).expect("A reads");
    found.extend(zonus_plugin_host::formats::scan_file(&b, &[]).expect("B reads"));
    found.extend(zonus_plugin_host::formats::scan_file(&gain, &[]).expect("gain reads"));

    let mut f = Fixture::new();
    f.app
        .audio
        .use_device_bundle(&bundle)
        .expect("the bundle opens");
    f.app.audio.set_known_plugins(found.clone());
    let hosted = super::super::fx::plugins::hosted(&found);
    let one = hosted
        .iter()
        .find(|h| h.plugin.name == "Zonus Test Gfx One")
        .expect("A hosted");
    let two = hosted
        .iter()
        .find(|h| h.plugin.name == "Zonus Test Gfx Two")
        .expect("B hosted");
    let g = hosted
        .iter()
        .find(|h| h.plugin.name == "Zonus Test Gain")
        .expect("gain hosted");
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    let dev_a = p.add_plugin_effect(t, &one.plugin);
    let dev_b = p.add_plugin_effect(t, &two.plugin);
    f.with(|a, h| a.fx_edited(h.ui()));

    // A's window: its view draws.
    f.app.request_device_window(dev_a);
    f.deliver();
    f.deliver();
    let image_a = gfx_view_drawn(&mut f, dev_a);

    // The person lets A's window go of its pin -- it opened pinned above the others, so the
    // dock header's pin is what takes it off -- and another device's window opens: the unpinned
    // window goes with it, its view let go.
    f.app
        .model
        .layout
        .windows
        .iter_mut()
        .find(|w| {
            w.root
                .contains_panel(&zonus_app_core::device_windows::panel_id_for(dev_a))
        })
        .expect("A's window")
        .always_on_top = false;
    f.app.request_device_window(dev_b);
    f.deliver();
    f.deliver();
    assert!(
        !gfx_panel_shown(&f, dev_a),
        "A's window went when B's opened"
    );
    assert!(f.h.ui.image(image_a).is_none(), "A's last frame let go");

    // A's window opened again: its view must draw again -- the report says the place stayed dark.
    f.app.request_device_window(dev_a);
    f.deliver();
    f.deliver();
    assert!(gfx_panel_shown(&f, dev_a), "A's window is back");
    gfx_view_drawn(&mut f, dev_a);

    // A's window closed at its tab (the panel out of the layout, as the tab's × does it), and
    // opened again.
    let panel_a = zonus_app_core::device_windows::panel_id_for(dev_a);
    f.app.model.layout.remove_panel(&panel_a);
    f.with(|a, h| a.sync_windows(h));
    f.app.request_device_window(dev_a);
    f.deliver();
    f.deliver();
    gfx_view_drawn(&mut f, dev_a);

    // A rebuild with the view up (another device added to the track): the instance is kept, the
    // view draws on.
    let p = &mut f.app.session.project;
    p.add_plugin_effect(t, &g.plugin);
    f.with(|a, h| a.fx_edited(h.ui()));
    f.deliver();
    gfx_view_drawn(&mut f, dev_a);

    let _ = std::fs::remove_dir_all(&dir);
}

/// The cause of the person's report of 2026-12-07 (session 4.2): a new image a frame filled the
/// window's GPU atlas, which evicts nothing, and the view went dark after 15 frames at 2x. A view
/// keeps one image and replaces its pixels: the id stays, its version moves on with each frame.
#[cfg(target_os = "macos")]
#[test]
fn a_jsfx_view_replaces_its_one_image_frame_by_frame() {
    let Some(bundle) = super::fx::device_bundle() else {
        println!("SKIPPED: no device bundle, so no device factory");
        return;
    };
    let dir = std::env::temp_dir().join(format!("zonus-gfx-stream-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("gfx-stream.jsfx");
    std::fs::write(
        &path,
        "desc:Zonus Test Gfx Stream\nslider1:0<0,1000,1>Seen\n@gfx 200 100\n\
         gfx_r=1; gfx_g=0; gfx_b=0; gfx_a=1;\ngfx_rect(0,0,gfx_w,gfx_h);\n",
    )
    .unwrap();
    let found = zonus_plugin_host::formats::scan_file(&path, &[]).expect("it reads");
    let mut f = Fixture::new();
    f.app
        .audio
        .use_device_bundle(&bundle)
        .expect("the bundle opens");
    f.app.audio.set_known_plugins(found.clone());
    let hosted = super::super::fx::plugins::hosted(&found);
    let plugin = hosted
        .iter()
        .find(|h| h.plugin.name == "Zonus Test Gfx Stream")
        .expect("hosted");
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    let dev = p.add_plugin_effect(t, &plugin.plugin);
    f.with(|a, h| a.fx_edited(h.ui()));
    f.app.request_device_window(dev);
    f.deliver();
    f.deliver();

    let first = gfx_view_drawn(&mut f, dev);
    let version = f.h.ui.image_version(first).expect("registered");
    for _ in 0..20 {
        f.with(|a, h| a.poll_software_views(h.ui(), std::time::Instant::now()));
    }
    let last = gfx_view_drawn(&mut f, dev);
    assert_eq!(last, first, "one image for the view, not one a frame");
    assert!(
        f.h.ui.image_version(last).expect("still registered") > version,
        "its pixels replaced as the frames came"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Plug-in > `item` through the menu bar; the submenu `sub` opened first when given.
fn plugin_menu_click(f: &mut Fixture, sub: Option<&str>, item: &str) {
    f.h.click_on(Role::MenuItem, Some("Plug-in"));
    f.deliver();
    if let Some(sub) = sub {
        f.h.click_on(Role::MenuItem, Some(sub));
        f.deliver();
    }
    f.h.click_on(Role::MenuItem, Some(item));
    f.deliver();
    f.deliver();
}

#[test]
fn the_plug_in_menu_adds_a_device_or_a_plug_in_to_the_selected_track() {
    let Some(bundle) = super::fx::device_bundle() else {
        println!("SKIPPED: no device bundle, so no built-in list");
        return;
    };
    let dir = std::env::temp_dir().join(format!("zonus-plugin-menu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let Some(file) = gain_plugin(&dir) else {
        return;
    };
    let found = zonus_plugin_host::formats::scan_file(&file, &[]).expect("the gain plug-in reads");

    let mut f = Fixture::new();
    f.app
        .audio
        .use_device_bundle(&bundle)
        .expect("the bundle opens");
    f.with(|a, h| a.fx_edited(h.ui()));
    f.deliver();
    f.with(|a, _| a.adopt_known_plugins_for_tests(found.clone()));
    let built_in = f.app.model.plugin_menu.built_in.len();
    assert!(built_in > 40, "the device library's built-ins: {built_in}");

    // No track selected: said, and nothing added.
    f.app.view.select_track(None);
    plugin_menu_click(&mut f, None, "Add Compressor to selected track");
    let said = f.s.alerts.last().map(|a| a.title.clone());
    assert_eq!(said.as_deref(), Some("No track selected"));

    let t = f
        .app
        .session
        .project
        .add_track("Vox", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.fx_edited(h.ui()));
    f.deliver();
    plugin_menu_click(&mut f, None, "Add Compressor to selected track");
    let ids = f.app.session.project.effect_ids(t);
    assert_eq!(ids.len(), 1, "the compressor added to the selected track");
    assert!(
        f.app.fx.devices.windows.devices().contains(&ids[0]),
        "and its window opened"
    );
    // Third-party sits below some fifty built-ins, past the test window's height: chosen by its
    // id, as the menu reports it.
    f.command(CommandId(zonus_app_core::plugin_menu::PLUGIN_BASE));
    f.deliver();
    assert_eq!(
        f.app.session.project.effect_ids(t).len(),
        2,
        "the plug-in added from Third-party"
    );
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.effect_ids(t).len(),
        1,
        "one undo step"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_plug_in_with_no_editor_shows_its_parameters_and_a_drag_is_kept_in_one_step() {
    let Some(bundle) = super::fx::device_bundle() else {
        println!("SKIPPED: no device bundle, so no device factory");
        return;
    };
    let dir = std::env::temp_dir().join(format!("zonus-generic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let Some(file) = gain_plugin(&dir) else {
        return;
    };
    let found = zonus_plugin_host::formats::scan_file(&file, &[]).expect("the gain plug-in reads");

    let mut f = Fixture::new();
    f.app
        .audio
        .use_device_bundle(&bundle)
        .expect("the bundle opens");
    f.app.audio.set_known_plugins(found.clone());
    let hosted = super::super::fx::plugins::hosted(&found);
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    let fx = p.add_plugin_effect(t, &hosted[0].plugin);
    f.with(|a, h| a.fx_edited(h.ui()));
    f.app.request_device_window(fx);
    f.deliver();
    f.deliver();
    let panel = zonus_app_core::device_windows::panel_id_for(fx);
    let win = f
        .app
        .views
        .iter()
        .find(|(_, v)| {
            f.app
                .model
                .layout
                .windows
                .iter()
                .any(|w| w.id == v.window && w.root.contains_panel(&panel))
        })
        .map(|(k, _)| *k)
        .expect("the device's window");
    f.h.set_window(win);
    f.h.frame();
    snapshot_window_into(&mut f, win, "ZONUS_FX_SNAPSHOT", "-generic");
    let (label, param) = if cfg!(target_os = "macos") {
        ("Gain (dB)", "slider1")
    } else {
        ("Amps gain (dB)", "sym:gain")
    };
    let slider =
        f.h.access()
            .find(Role::Slider, Some(label))
            .expect("its parameter as a row");
    let r = slider.bounds.expect("laid out");
    let before = f.app.session.project.graph().history_mark();
    f.h.drag(
        Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0),
        Point::new(r.x + r.w * 0.9, r.y + r.h / 2.0),
        6,
    );
    f.deliver();
    let key = zonus_model::schema::param_key(param);
    let kept = f
        .app
        .session
        .project
        .graph()
        .get_box(fx)
        .map(|b| b.get(&key).to_double());
    assert!(
        kept.is_some_and(|v| v > 3.0),
        "the release kept in the box ({key}): {kept:?}"
    );
    assert_ne!(f.app.session.project.graph().history_mark(), before);
    f.command(commands::UNDO);
    let undone = f
        .app
        .session
        .project
        .graph()
        .get_box(fx)
        .map(|b| b.get(&key).to_double())
        .unwrap_or(0.0);
    assert!(undone.abs() < 0.01, "one undo step: {undone}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// C++ Track > Insert Virtual Instrument on New Track (REAPER's verb): an instrument the scan
/// found, chosen from the Plug-in menu, makes the whole instrument track at once -- named after it,
/// the instrument in its chain, MIDI from any input, armed and monitoring, selected -- and one undo
/// takes all of it back.
#[test]
fn an_instrument_on_a_new_track_is_the_whole_gesture_in_one_undo_step() {
    use zonus_app_core::plugin_menu::{HostedEntry, NEW_INSTRUMENT_BASE};
    let mut f = Fixture::new();
    f.app.model.plugin_menu.hosted = vec![HostedEntry {
        plugin: zonus_model::plugin::PluginRef::new("clap", "fake.synth", "Fake Synth"),
        format: "CLAP".into(),
        instrument: true,
    }];
    let before = f.app.session.project.tracks();
    f.command(commands::CommandId(NEW_INSTRUMENT_BASE));
    let p = &f.app.session.project;
    let added: Vec<_> = (p.tracks().into_iter())
        .filter(|t| !before.contains(t))
        .collect();
    assert_eq!(added.len(), 1, "one new track");
    let t = added[0];
    let devices = p.effect_ids(t);
    let flag = |k: &str| p.track_box(t).is_some_and(|b| b.get(k).to_bool());
    let got = (
        p.track_name(t),
        devices.len(),
        p.track_midi_source(t),
        flag(zonus_model::schema::key::ARMED),
        flag(zonus_model::schema::key::MONITORING),
        f.app.view.selected_track() == Some(t),
    );
    assert_eq!(
        got,
        ("Fake Synth".into(), 1, String::new(), true, true, true),
        "(name, devices, MIDI in -- empty is any, armed, monitoring, selected)"
    );
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.tracks(),
        before,
        "one undo takes the whole track back"
    );
}
