//! Device editor windows driven as the app is (lane G): a double click on an FX block opens its
//! device's window pinned above the others, with the header the running device answers; opening
//! another device keeps the pinned one. With the device bundle (`ZONUS_RUST_DEVICES_CLAP`), the header
//! lists the device's presets and one applies as one undo step. `ZONUS_FX_SNAPSHOT=<file.ppm>`
//! renders the window.

use super::*;
use zonus_app_core::device_windows::panel_id_for;
use zonus_ui::{Point, PointerButton};

fn bundle() -> Option<PathBuf> {
    super::fx::device_bundle()
}

/// fx-chains open, its devices from the bundle when there is one, the FX panel on the track with
/// the most devices.
/// The corpus project opened, copied under `tag`: a tag per test, or tests running side by side
/// remove each other's copy.
fn open(tag: &str) -> Option<(Fixture, zonus_box::Uuid, PathBuf)> {
    let (dir, copy) = corpus_copy("fx-chains.zproj", tag)?;
    let mut f = Fixture::new();
    if let Some(b) = bundle() {
        f.app.audio.use_device_bundle(&b).expect("the bundle opens");
    }
    f.with(|a, _| a.open_path(&copy)).unwrap();
    if !f.app.model.layout.is_shown(zonus_app_core::dock_layout::FX) {
        f.command(commands::SHOW_FX_PANEL);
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
    Some((f, track, dir))
}

fn double_click_block(f: &mut Fixture, device: zonus_box::Uuid) {
    let graph = f.app.views[0].1.fx.as_ref().unwrap().graph();
    let o = f.h.ui.rect(graph).unwrap();
    let block = |f: &Fixture| {
        let scene = f.app.fx.panel.scene(&f.app.session.project);
        scene
            .graph
            .blocks
            .iter()
            .find(|b| b.device == device)
            .unwrap()
            .bounds
    };
    // Scrolled into view first, by the wheel, as a person would in a short panel.
    let b = block(f);
    if b.bottom() > o.h as i32 {
        let centre = Point::new(o.x + o.w / 2.0, o.y + o.h / 2.0);
        f.h.scroll_pixels(centre, 0.0, -(b.y as f32 - 8.0));
        f.deliver();
    }
    let b = block(f);
    assert!(
        b.y >= 0 && b.bottom() <= o.h as i32,
        "the block is in view: {b:?} in a graph {} high",
        o.h
    );
    let at = Point::new(o.x + (b.x + 10) as f32, o.y + (b.y + b.h / 2) as f32);
    f.h.double_click(at);
    f.deliver();
}

#[test]
fn a_double_click_opens_the_devices_window_pinned_and_another_keeps_it() {
    // Without the device library the blocks are stand-ins, which have no window.
    if bundle().is_none() {
        println!("SKIPPED: no device bundle");
        return;
    }
    let Some((mut f, _track, _dir)) = open("device-windows-1") else {
        return;
    };
    let blocks = f.app.fx.panel.scene(&f.app.session.project).graph.blocks;
    let (a, b) = (blocks[0].device, blocks[1].device);
    // The main window somewhere on the screen: the device's window stands beside the block.
    let main = f.app.main_window().unwrap();
    f.h.ui
        .set_window_position(main, Some(zonus_ui::Point::new(200.0, 150.0)));
    double_click_block(&mut f, a);
    let graph = f.app.views[0].1.fx.as_ref().unwrap().graph();
    let g = f.h.ui.rect(graph).unwrap();
    let block = f
        .app
        .fx
        .panel
        .scene(&f.app.session.project)
        .graph
        .blocks
        .into_iter()
        .find(|x| x.device == a)
        .unwrap()
        .bounds;
    let anchor = (
        200 + g.x as i32 + block.x + block.w / 2,
        150 + g.y as i32 + block.y + block.h / 2,
    );
    let id = zonus_app_core::device_windows::window_id_for(a);
    let win = f
        .app
        .model
        .layout
        .windows
        .iter()
        .find(|w| w.id == id)
        .unwrap();
    assert!(
        (win.x > anchor.0 || win.x + win.w < anchor.0)
            && (win.y > anchor.1 || win.y + win.h < anchor.1),
        "beside the block, never on it: window {:?} anchor {anchor:?}",
        (win.x, win.y, win.w, win.h)
    );
    assert!(win.always_on_top, "pinned above the others when it opened");
    let shown = |f: &Fixture, d| {
        f.app
            .model
            .layout
            .windows
            .iter()
            .any(|w| !w.is_main && w.root.contains_panel(&panel_id_for(d)))
    };
    assert!(shown(&f, a), "the first device's window is up");
    assert!(
        f.app.fx.devices.windows.is_open(&f.app.model.layout, a),
        "and the app knows it"
    );
    let owner = f.app.fx.devices.windows.owner(a).unwrap();
    assert!(
        f.app
            .audio
            .handle
            .track_params(owner)
            .is_some_and(|p| p.is_editor_open()),
        "its track renders live while the window is open"
    );
    double_click_block(&mut f, b);
    assert!(
        shown(&f, a) && shown(&f, b),
        "the pinned window stays while another opens: a {}, b {}",
        shown(&f, a),
        shown(&f, b)
    );

    // The window, for a look.
    if std::env::var_os("ZONUS_FX_SNAPSHOT").is_some() {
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
                    .any(|w| w.id == v.window && w.root.contains_panel(&panel_id_for(b)))
            })
            .map(|(k, _)| *k)
            .unwrap();
        f.h.set_window(win);
        f.h.frame();
        super::fx::snapshot_window_if_asked(&mut f, win, "-device");
    }
}

/// A device's window docked behind another panel's tab: a double click on its block shows its
/// tab again and raises its window, wherever it was put.
#[test]
fn a_double_click_on_a_device_whose_window_is_behind_a_tab_shows_it_again() {
    use zonus_app_core::dock_layout::{DockNode, MIXER};
    use zonus_app_core::dock_manager::DropZone;
    if bundle().is_none() {
        println!("SKIPPED: no device bundle");
        return;
    }
    let Some((mut f, _track, _dir)) = open("device-windows-reveal") else {
        return;
    };
    let device = f.app.fx.panel.scene(&f.app.session.project).graph.blocks[0].device;
    double_click_block(&mut f, device);
    let id = panel_id_for(device);
    assert!(
        f.app
            .fx
            .devices
            .windows
            .is_open(&f.app.model.layout, device)
    );
    // The mixer dropped onto the device's window as a tab: the editor is now behind it.
    assert!(
        f.app
            .model
            .layout
            .perform_drop(MIXER, &id, DropZone::Centre)
    );
    f.with(|a, h| a.sync_windows(h));
    f.deliver();
    let shows = |f: &Fixture| {
        (f.app.model.layout.windows.iter())
            .find_map(|w| {
                let mut ids = Vec::new();
                w.root.collect_panels(&mut ids);
                ids.contains(&id).then(|| front_tab(&w.root, &id))
            })
            .flatten()
    };
    println!("in front before: {:?}", shows(&f));
    assert_eq!(
        shows(&f).as_deref(),
        Some(MIXER),
        "the mixer in front of it"
    );
    let raised = f.s.raised.len();
    f.h.advance(std::time::Duration::from_millis(600));
    double_click_block(&mut f, device);
    println!("in front after: {:?}", shows(&f));
    assert_eq!(
        shows(&f).as_deref(),
        Some(id.as_str()),
        "its tab shown again"
    );
    assert!(
        f.app
            .fx
            .devices
            .windows
            .is_open(&f.app.model.layout, device),
        "the same window, not a new one"
    );
    let win = (f.app.views.iter())
        .find(|(_, v)| {
            (f.app.model.layout.windows.iter())
                .any(|w| w.id == v.window && w.root.contains_panel(&id))
        })
        .map(|(k, _)| *k);
    assert_eq!(f.s.raised.get(raised).copied(), win, "its window raised");

    /// The panel in front in the tab group holding `id`.
    fn front_tab(node: &DockNode, id: &str) -> Option<String> {
        match node {
            DockNode::Tabs { panels, active } => panels
                .iter()
                .any(|p| p == id)
                .then(|| panels[*active as usize].clone()),
            DockNode::Split { children, .. } => children.iter().find_map(|c| front_tab(c, id)),
        }
    }
}

#[test]
fn with_the_bundle_the_header_lists_the_devices_presets_and_one_applies_in_one_step() {
    if bundle().is_none() {
        println!("SKIPPED: no ZONUS_RUST_DEVICES_CLAP");
        return;
    }
    let Some((mut f, _track, _dir)) = open("device-windows-2") else {
        return;
    };
    let p = &f.app.session.project;
    let comp = f
        .app
        .fx
        .panel
        .scene(p)
        .graph
        .blocks
        .iter()
        .find(|b| b.name == "Compressor")
        .map(|b| b.device)
        .expect("a compressor in fx-chains");
    double_click_block(&mut f, comp);
    let header = f.app.device_header(comp);
    let label = header
        .preset_label
        .clone()
        .expect("a built-in device has a preset row");
    let first = header
        .preset_menu
        .iter()
        .find_map(|r| match r {
            zonus_app_core::menu_rows::MenuRow::Item { id, label, .. }
                if zonus_app_core::device_header::is_preset_item(*id)
                    && label != "Save current settings" =>
            {
                Some((*id, label.clone()))
            }
            _ => None,
        })
        .expect("a factory preset");
    let before = f.app.session.project.device_preset_name(comp);
    // Through the window, as a person does: its preset button, then the preset in its menu.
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
                .any(|w| w.id == v.window && w.root.contains_panel(&panel_id_for(comp)))
        })
        .map(|(k, _)| *k)
        .unwrap();
    f.h.set_window(win);
    f.h.frame();
    f.deliver();
    // Press, drag to the preset, release: one gesture, as a pop-up button's menu opens on the press.
    let button =
        f.h.access()
            .get(Role::Button, Some(label.as_str()))
            .centre();
    f.h.press(PointerButton::Primary, button);
    f.deliver();
    let held = |f: &mut Fixture| f.app.fx.devices.held_button(&mut f.h.ui, comp);
    let open = held(&mut f);
    assert!(
        open.is_some(),
        "the menu open and its button held on the press, before any release: {open:?}"
    );
    let item =
        f.h.access()
            .get(Role::MenuItem, Some(first.1.as_str()))
            .centre();
    f.h.move_to(item);
    f.h.release(PointerButton::Primary, item);
    f.deliver();
    let closed = held(&mut f);
    assert_eq!(closed, None, "let go once the menu closed");
    let after = f.app.session.project.device_preset_name(comp);
    assert_eq!(after, first.1, "the preset applied (was {label:?})");
    // The person's report (2026-10-25): the box took the preset, the running device did not.
    let preset = (f.app.fx.devices.presets.get(&comp))
        .and_then(|(factory, _)| factory.iter().find(|p| p.name == first.1).cloned())
        .expect("the preset's values");
    // The values reach it at its next blocks, through the audio thread.
    if let Some(id) = f.app.audio.device.as_ref().map(|d| d.id.clone()) {
        f.backend.pump(&id, 4);
    }
    f.app.audio.handle.collect();
    let rt = f.app.audio.handle.running_devices();
    let b = f.app.session.project.graph().get_box(comp).unwrap().clone();
    use zonus_model::project::DeviceRuntime;
    let off: Vec<_> = (preset.values.iter())
        .filter_map(|(k, v)| {
            let heard = rt.param_value(&b, k)?;
            ((heard - f64::from(*v)).abs() > 1e-4).then(|| (k.clone(), *v, heard))
        })
        .collect();
    assert!(
        off.is_empty(),
        "the running device plays the preset: (key, preset, running) {off:?}"
    );
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.device_preset_name(comp),
        before,
        "one undo step"
    );
}

#[test]
fn browse_in_a_device_window_shows_its_presets_in_the_browser() {
    if bundle().is_none() {
        println!("SKIPPED: no ZONUS_RUST_DEVICES_CLAP");
        return;
    }
    let Some((mut f, _track, _dir)) = open("device-windows-3") else {
        return;
    };
    let p = &f.app.session.project;
    let comp = f
        .app
        .fx
        .panel
        .scene(p)
        .graph
        .blocks
        .iter()
        .find(|b| b.name == "Compressor")
        .map(|b| b.device)
        .expect("a compressor in fx-chains");
    double_click_block(&mut f, comp);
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
                .any(|w| w.id == v.window && w.root.contains_panel(&panel_id_for(comp)))
        })
        .map(|(k, _)| *k)
        .unwrap();
    f.h.set_window(win);
    f.h.frame();
    f.h.click_on(Role::Button, Some("Browse"));
    f.deliver();
    assert!(
        f.app
            .model
            .layout
            .is_shown(zonus_app_core::dock_layout::BROWSER),
        "the Browser shown"
    );
    let rows = f.app.fx.preset_rows();
    let headers: Vec<_> = rows
        .iter()
        .filter(|(_, h)| *h)
        .map(|(t, _)| t.clone())
        .collect();
    assert_eq!(
        headers,
        ["Compressor"],
        "its device's presets alone: {headers:?}"
    );
    assert!(rows.len() > 2, "and they are listed: {}", rows.len());
}

#[test]
fn a_key_a_device_editor_hands_back_reaches_the_apps_keymap() {
    let mut f = Fixture::new();
    assert!(!super::transport_menu_ticks(&mut f, "Play / Pause"));
    // The space bar, as a device's editor forwards it when it has no use for it.
    let space = zonus_app_core::keys::forwarded_key(
        &zonus_app_core::keys::KeyPress::new(
            zonus_app_core::keys::Key::Space,
            zonus_app_core::keys::Mods::NONE,
        ),
        Some(' '),
    )
    .unwrap();
    f.app.fx.devices.forward_for_tests(space);
    f.with(|a, h| a.poll_lane_g(h, std::time::Instant::now()));
    f.deliver();
    assert!(
        super::transport_menu_ticks(&mut f, "Play / Pause"),
        "the space bar played, as if typed into the app"
    );
}

#[test]
fn the_devices_get_their_main_thread_turn_and_again_soon_while_an_editor_is_open() {
    if bundle().is_none() {
        println!("SKIPPED: no device bundle");
        return;
    }
    let Some((mut f, _track, _dir)) = open("device-windows-pump") else {
        return;
    };
    let now = std::time::Instant::now();
    assert!(
        f.with(|a, h| a.pump_device_turn(h, now)).is_none(),
        "no editor open: no hurry"
    );
    let blocks = f.app.fx.panel.scene(&f.app.session.project).graph.blocks;
    double_click_block(&mut f, blocks[0].device);
    f.deliver();
    let open_editors = f.app.fx.devices.windows.devices().len();
    let next = f.with(|a, h| a.pump_device_turn(h, now));
    // An editor opens in a native view only where the host makes one; then its timers run.
    if open_editors > 0
        && let Some(next) = next
    {
        assert!(next > now, "again soon, for the editor's timers");
    }
}

/// C++ `DeviceEditor`'s sidechain row: the Compressor's window opened from its block, its
/// Sidechain button pressed and another track chosen in the menu -- the device is fed from that
/// track, the button says so, one undo step.
#[test]
fn the_sidechain_menu_in_a_device_window_feeds_the_device_from_the_track_chosen() {
    if bundle().is_none() {
        println!("SKIPPED: no ZONUS_RUST_DEVICES_CLAP");
        return;
    }
    let Some((mut f, track, _dir)) = open("device-windows-sidechain") else {
        return;
    };
    let p = &f.app.session.project;
    let comp = (f.app.fx.panel.scene(p).graph.blocks.iter())
        .find(|b| b.name == "Compressor")
        .map(|b| b.device)
        .expect("a compressor in fx-chains");
    let _ = track;
    // The track that will feed it: a kick, as a ducking compressor's usually is.
    let other = f
        .app
        .session
        .project
        .add_track("Kick", zonus_box::Uuid::nil());
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let other_name = "Kick".to_string();
    double_click_block(&mut f, comp);
    let label =
        (f.app.device_header(comp).sidechain_label).expect("the Compressor takes a sidechain feed");
    assert_eq!(label, "Sidechain: None", "fed by nothing yet");
    let win = (f.app.views.iter())
        .find(|(_, v)| {
            (f.app.model.layout.windows.iter())
                .any(|w| w.id == v.window && w.root.contains_panel(&panel_id_for(comp)))
        })
        .map(|(k, _)| *k)
        .unwrap();
    f.h.set_window(win);
    f.h.frame();
    f.deliver();
    let depth = f.app.session.project.graph().history_mark().depth;
    // Press, drag to the track, release: one gesture, as a pop-up button's menu opens on the press.
    let button =
        f.h.access()
            .get(Role::Button, Some(label.as_str()))
            .centre();
    f.h.press(PointerButton::Primary, button);
    f.deliver();
    let item =
        (f.h.access()
            .get(Role::MenuItemCheckBox, Some(other_name.as_str())))
        .centre();
    f.h.move_to(item);
    f.h.release(PointerButton::Primary, item);
    f.deliver();
    let p = &f.app.session.project;
    assert_eq!(
        p.device_sidechain_source(comp, 0),
        other,
        "fed from {other_name}"
    );
    assert_eq!(p.graph().history_mark().depth, depth + 1, "one undo step");
    assert_eq!(
        f.app.device_header(comp).sidechain_label.as_deref(),
        Some(format!("Sidechain: {other_name}").as_str()),
        "the button says so"
    );
}

/// Hand-found (2026-11-13): on Linux no native view can hold an editor yet (`zonus-ui`'s X11
/// containers), so a device's window opened empty. Here, as there (the test host makes no native
/// view), a device with an editor of its own shows its parameters instead.
#[test]
fn an_editor_with_no_native_view_shows_the_devices_parameters_instead() {
    if bundle().is_none() {
        println!("SKIPPED: no device bundle");
        return;
    }
    let mut f = Fixture::new();
    f.app
        .audio
        .use_device_bundle(&bundle().unwrap())
        .expect("the bundle opens");
    // The project given the bundle's catalog, as an opened one is.
    f.with(|a, _| a.adopt_engine()).unwrap();
    if !f.app.model.layout.is_shown(zonus_app_core::dock_layout::FX) {
        f.command(commands::SHOW_FX_PANEL);
    }
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    let device = p.add_effect(t, "gain");
    assert!(!device.is_nil(), "the bundle has the gain");
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.fx_edited(h.ui()));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    for _ in 0..3 {
        f.deliver();
    }
    let has_editor = f.app.audio.handle.devices_mut().is_some_and(|mut set| {
        set.get_mut(device)
            .and_then(|d| d.instance_mut())
            .is_some_and(|i| i.editor().is_some())
    });
    assert!(has_editor, "the bundle's device has an editor of its own");
    double_click_block(&mut f, device);
    f.deliver();
    let (params, editor) = f.app.fx.devices.shows_params_or_editor(device);
    assert!(params, "its parameters are shown, not an empty window");
    assert!(!editor, "no editor was opened");
}
