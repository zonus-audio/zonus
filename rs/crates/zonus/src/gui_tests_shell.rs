//! The shell and the project driven as a person drives them: the menu bar, the toolbars and
//! floating windows, a project opened, played, saved and saved as, and the header column's
//! switches, drags and meters. Moved out of `gui_tests.rs` when it passed 1000 lines.

use super::*;

#[test]
fn show_mixer_from_the_view_menu_hides_and_shows_the_mixer() {
    let mut f = Fixture::new();
    assert!(f.app.model.layout.is_shown(MIXER));
    f.h.click_on(Role::MenuItem, Some("View"));
    f.deliver();
    f.h.click_on(Role::MenuItemCheckBox, Some("Show Mixer"));
    f.deliver();
    assert!(
        !f.app.model.layout.is_shown(MIXER),
        "the menu's choice reached the app"
    );

    f.h.click_on(Role::MenuItem, Some("View"));
    f.deliver();
    f.h.click_on(Role::MenuItemCheckBox, Some("Show Mixer"));
    f.deliver();
    assert!(f.app.model.layout.is_shown(MIXER), "and shows it again");
}

#[test]
fn a_toolbar_button_and_a_key_reach_the_same_command() {
    let mut f = Fixture::new();
    // Asked for as an assistive technology would: at 1280 px the main toolbar, icons and names,
    // runs past the window's edge and this button is off it.
    f.h.access_action(
        Role::Button,
        Some("Show Mixer"),
        zonus_ui::accesskit::Action::Click,
        None,
    );
    f.deliver();
    assert!(!f.app.model.layout.is_shown(MIXER));
    // Its key: option + command + M.
    assert!(f.key("Cmd+Alt+M"));
    assert!(f.app.model.layout.is_shown(MIXER));
}

#[test]
fn a_pinned_floating_window_opens_where_the_layout_puts_it_and_on_top() {
    let mut f = Fixture::new();
    let detached =
        f.app
            .model
            .layout
            .detach_to_new_window(ROUTING, "pinned-test", [120, 80, 400, 300], true);
    assert!(detached);
    f.with(|a, h| a.sync_windows(h));
    let spec = f.s.opened.last().expect("a window opened").clone();
    assert_eq!(
        (spec.position, spec.size, spec.always_on_top),
        (
            Some(zonus_ui::Point::new(120.0, 80.0)),
            Size::new(400.0, 300.0),
            true
        ),
        "the layout's place, size and pin"
    );
    assert_eq!(
        spec.title, "Zonus",
        "named as C++ names it, not by its layout id"
    );
    assert!(!spec.decorations, "a floating window has no frame");
    assert!(main_has_frame(&f), "the main window keeps its frame");

    // The pin in its header lets it go: the layout, the live window and the button follow.
    let (win, view) = f
        .app
        .views
        .iter()
        .enumerate()
        .find(|(_, (_, v))| v.window == "pinned-test")
        .map(|(i, (w, _))| (*w, i))
        .expect("its view");
    let pin = DockAction::Pin {
        dock: "pinned-test".into(),
        on: false,
    };
    f.with(|a, h| a.dock(h, view, &pin));
    let layout = f
        .app
        .model
        .layout
        .windows
        .iter()
        .find(|w| w.id == "pinned-test")
        .map(|w| w.always_on_top);
    assert_eq!(layout, Some(false), "the layout keeps it");
    assert_eq!(f.s.pinned, vec![(win, false)], "the live window follows");

    // A layout from another machine names a place off this screen: moved the least to fit.
    f.s.work_area = Some(zonus_ui::Rect::new(0.0, 25.0, 1440.0, 875.0));
    let detached = f.app.model.layout.detach_to_new_window(
        ROUTING,
        "offscreen-test",
        [3000, 2000, 400, 300],
        false,
    );
    assert!(detached);
    f.with(|a, h| a.sync_windows(h));
    let spec = f.s.opened.last().unwrap();
    assert_eq!(
        (spec.position, spec.size),
        (
            Some(zonus_ui::Point::new(1040.0, 600.0)),
            Size::new(400.0, 300.0)
        ),
        "inside the work area's lower right corner"
    );
    let main = &f.s.opened[0];
    assert_eq!(
        (main.position, main.always_on_top),
        (None, false),
        "the main window: where the platform puts it"
    );
}

#[test]
fn a_floated_panel_gets_a_window_and_closing_it_closes_the_panel() {
    let mut f = Fixture::new();
    let routing_float =
        f.app
            .model
            .layout
            .toggle_panel_float(ROUTING, "float-test", [0, 0, 400, 300]);
    assert!(routing_float);
    f.with(|a, h| a.sync_windows(h));
    assert_eq!(f.app.views.len(), 2);
    let float = f
        .app
        .views
        .iter()
        .find(|(_, v)| v.window == "float-test")
        .unwrap()
        .0;
    // A step lighter than the main window: the theme's floating variant.
    let main = f.app.views[0].0;
    let panel = |f: &Fixture, w| {
        f.h.ui
            .window_theme(w)
            .colour(zonus_ui::tokens::PANEL, Default::default())
    };
    assert_ne!(
        panel(&f, float),
        panel(&f, main),
        "the floating window's own panel colour"
    );
    f.with(|a, h| a.close_requested(h, float));
    assert_eq!(f.app.views.len(), 1);
    assert!(!f.app.model.layout.is_shown(ROUTING));
    let main = f.app.views[0].0;
    f.with(|a, h| a.close_requested(h, main));
    assert!(f.s.exited, "closing the main window ends the app");
}

#[test]
fn a_menu_opens_on_the_press_and_moves_along_the_bar_under_the_pointer() {
    let mut f = Fixture::new();
    let view = f.h.access().get(Role::MenuItem, Some("View")).centre();
    f.h.press(zonus_ui::PointerButton::Primary, view);
    f.deliver();
    assert!(
        f.h.access()
            .find(Role::MenuItemCheckBox, Some("Show Mixer"))
            .is_some(),
        "open on the press"
    );
    f.h.release(zonus_ui::PointerButton::Primary, view);
    f.deliver();
    assert!(
        f.h.access()
            .find(Role::MenuItemCheckBox, Some("Show Mixer"))
            .is_some(),
        "still open after the release"
    );

    let edit = f.h.access().get(Role::MenuItem, Some("Edit")).centre();
    f.h.move_to(edit);
    f.deliver();
    assert!(
        f.h.access()
            .find(Role::MenuItemCheckBox, Some("Show Mixer"))
            .is_none(),
        "View's menu closed"
    );
    assert!(
        f.h.access().find(Role::MenuItem, Some("Undo")).is_some(),
        "Edit's menu open"
    );
    assert!(f.h.ui.popups(f.h.window).len() == 1, "one menu at a time");
}

#[test]
fn a_toolbar_is_moved_by_its_grip_and_the_layout_keeps_it() {
    use zonus_app_core::dock_layout::DockNode;
    let mut f = Fixture::new();
    let grip = f.h.access().get(Role::Splitter, Some("Move Main")).centre();
    let size = f.h.ui.window_size(f.h.window).unwrap();
    let bottom = zonus_ui::Point::new(size.w / 2.0, size.h - 40.0);
    f.h.press(zonus_ui::PointerButton::Primary, grip);
    for k in 1..=8 {
        let t = k as f32 / 8.0;
        f.h.move_to(zonus_ui::Point::new(
            grip.x + (bottom.x - grip.x) * t,
            grip.y + (bottom.y - grip.y) * t,
        ));
    }
    f.h.release(zonus_ui::PointerButton::Primary, bottom);
    f.deliver();
    let root = &f.app.model.layout.windows[0].root;
    let DockNode::Split { children, .. } = root else {
        panic!("{root:?}")
    };
    assert!(
        children
            .last()
            .is_some_and(|c| c.contains_panel("toolbar:main")),
        "the main toolbar now runs along the bottom: {root:?}"
    );
    assert_eq!(f.app.model.layout.count_panel("toolbar:main"), 1);
    // And it is still a bar there: as tall as its buttons, not a share of the window.
    let main = f.h.ui.dock_panel("toolbar:main").unwrap();
    assert_eq!(f.h.ui.rect(main).unwrap().h, 28.0);
}

#[test]
fn the_transport_shows_icons_named_for_assistive_technologies() {
    let mut f = Fixture::new();
    let play = f.h.access().get(Role::Button, Some("Play / Pause"));
    let r = play.bounds.unwrap();
    assert!(r.w <= 28.5, "an icon-only button: {r:?}");
    // The main toolbar shows its icons beside the names, so its buttons are wider.
    let undo = f.h.access().get(Role::Button, Some("Undo")).bounds.unwrap();
    assert!(undo.w > 50.0, "{undo:?}");
    // Every bundled key the defaults name exists -- but two the C++ defaults name were never
    // bundled; those commands show their names.
    const NOT_BUNDLED: [&str; 2] = ["svg:chevrons-down-up", "svg:chevrons-up-down"];
    for id in zonus_app_core::commands::ALL {
        if let Some(k) = zonus_app_core::command_icons::default_icon_key(*id) {
            let name = k.strip_prefix("svg:").unwrap();
            let bundled = zonus_app_ui::icons::bundled(name).is_some();
            assert_eq!(bundled, !NOT_BUNDLED.contains(&k), "{k}");
        }
    }
}

#[test]
fn an_opened_project_plays_and_the_readouts_follow_the_transport() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "play") else {
        return;
    };
    let mut f = Fixture::new();
    assert_eq!(
        f.s.titles.last().map(String::as_str),
        Some("Untitled  \u{2014}  Zonus")
    );
    f.s.folders.push_back(copy.clone());
    f.command(commands::OPEN_PROJECT);
    assert!(f.s.alerts.is_empty(), "{:?}", f.s.alerts);
    assert_eq!(
        f.s.titles.last().map(String::as_str),
        Some("song  \u{2014}  Zonus")
    );
    assert!(f.app.session.content_end > 0, "the engine has its tracks");
    assert_eq!(f.readout("001:"), "001:1:000  |  00:00.000");
    assert!(!transport_menu_ticks(&mut f, "Play / Pause"));

    // Space plays; the device runs two seconds; the readout follows on the next idle.
    assert!(f.key("Space"));
    assert!(f.app.audio.transport().is_playing());
    let block = f.app.audio.config.as_ref().unwrap().max_frames as usize;
    let blocks = (2.0 * f.app.audio.rate()) as usize / block + 1;
    f.backend
        .pump(&zonus_io_api::DeviceId("speakers".into()), blocks);
    let now = Instant::now();
    let wake = f.app.idle(&mut f.h.ui, now);
    f.h.frame();
    assert_eq!(
        wake,
        Some(now + READOUT_INTERVAL),
        "a running transport is followed"
    );
    let pos = f.readout("00");
    assert!(pos.contains("|  00:02."), "two seconds on: {pos}");
    assert!(transport_menu_ticks(&mut f, "Play / Pause"));

    assert!(f.key("Space"));
    // Paused, Play pulses: the app is woken for each flip.
    assert!(f.app.audio.transport().is_paused());
    assert!(
        f.app.idle(&mut f.h.ui, Instant::now()).is_some(),
        "a paused Play pulses"
    );
    f.command(commands::TRANSPORT_STOP);
    // Stopped, it is followed only while the meters fall, and then the CPU load alone is read
    // again -- once the status bar's report ("Opened ...") has gone, which wakes the app when it expires.
    let now = Instant::now() + zonus_app_core::status_bar::MESSAGE_TIME;
    let wakes = (0..200)
        .take_while(|_| f.app.idle(&mut f.h.ui, now) == Some(now + READOUT_INTERVAL))
        .count();
    assert!(wakes < 200, "the meters come to rest after {wakes} frames");
    assert_eq!(
        f.app.idle(&mut f.h.ui, now),
        Some(now + zonus_app_core::status_bar::CPU_INTERVAL),
        "a still one is not"
    );

    // Loop from the menu ticks, and the project keeps the region.
    assert!(!transport_menu_ticks(&mut f, "Loop / Cycle"));
    f.command(commands::TOGGLE_LOOP);
    assert!(transport_menu_ticks(&mut f, "Loop / Cycle"));
    assert!(f.app.session.project.view_loop_region().2);
    let _ = std::fs::remove_dir_all(dir);
}

/// As C++: Save writes the opened project where it was opened from, without asking; Save As
/// proposes its own name beside it, and Save then writes where Save As put it.
#[test]
fn save_writes_the_opened_project_in_place_and_save_as_beside_it_under_its_name() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "save") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let tracks = |p: &Path| {
        let mut s = zonus_app_core::session::Session::open(p).unwrap();
        let names: Vec<String> = (s.project.tracks().into_iter())
            .map(|t| s.project.track_name(t))
            .collect();
        s.project.graph_mut().clear_history();
        names
    };
    assert!(!tracks(&copy).contains(&"Added".to_string()));

    f.app
        .session
        .project
        .add_track("Added", zonus_box::Uuid::nil());
    f.app.session.mark_dirty();
    assert!(f.key("Cmd+S"));
    assert!(
        f.s.save_dialogs.is_empty(),
        "no dialog: {:?}",
        f.s.save_dialogs
    );
    assert!(f.s.alerts.is_empty(), "{:?}", f.s.alerts);
    assert!(
        tracks(&copy).contains(&"Added".to_string()),
        "written where it was opened"
    );
    assert!(!f.app.session.is_dirty());
    assert_eq!(
        f.s.titles.last().map(String::as_str),
        Some("song  \u{2014}  Zonus"),
        "the same name, no suffix"
    );

    // Save As: its own name offered, in its own folder.
    let beside = dir.join("song copy.zproj");
    f.s.saves.push_back(beside.clone());
    f.command(commands::SAVE_PROJECT_AS_FOLDER);
    let asked = f.s.save_dialogs.last().expect("Save As asks").clone();
    assert_eq!(asked.file_name.as_deref(), Some("song.zproj"));
    assert_eq!(asked.directory.as_deref(), Some(dir.as_path()));
    f.with(|a, h| a.finish_saving(h)); // its media copied in ahead first (`gui_save_ahead.rs`)
    assert!(beside.join("project.json").is_file());
    // From now on Save writes there without asking.
    std::fs::remove_file(beside.join("project.json")).unwrap();
    let asked_before = f.s.save_dialogs.len();
    assert!(f.key("Cmd+S"));
    assert_eq!(f.s.save_dialogs.len(), asked_before, "no dialog");
    assert!(beside.join("project.json").is_file());

    // Unsaved changes: Cancel keeps the project, Don't Save lets New go on.
    f.app.session.mark_dirty();
    f.s.answers.push_back(Some(2));
    f.command(commands::NEW_PROJECT);
    assert_eq!(f.s.alerts.last().unwrap().title, "Save changes?");
    assert_eq!(f.app.session.name(), "song copy");
    f.s.answers.push_back(Some(1));
    f.command(commands::NEW_PROJECT);
    assert_eq!(f.app.session.name(), "Untitled");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_header_switches_and_drags_its_track_and_one_undo_takes_the_drag_back() {
    use zonus_app_core::track_slots::Slot;
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "header") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let origin = f.h.ui.rect(headers).unwrap();
    let scene = f.app.arrangement.headers(&f.app.view);
    let row = scene
        .rows
        .iter()
        .find(|r| !r.slots.get(Slot::Fader).is_empty())
        .expect("a track with its controls")
        .clone();
    let id = row.id;
    let at = |slot: Slot, fx: f32| {
        let r = row.slots.get(slot);
        zonus_ui::Point::new(
            origin.x + r.x as f32 + r.w as f32 * fx,
            origin.y + r.y as f32 + r.h as f32 / 2.0,
        )
    };
    let params = |f: &Fixture| f.app.audio.handle.track_params(id).unwrap().clone();

    // M mutes the track in the project and in the engine; the title takes its dot.
    f.h.click(at(Slot::Mute, 0.5));
    f.deliver();
    assert!(params(&f).is_muted(), "the engine hears the mute");
    assert!(f.app.session.is_dirty());
    assert!(
        f.s.titles.last().unwrap().starts_with('\u{2022}'),
        "{:?}",
        f.s.titles
    );

    // The fader: pressed at its left end and dragged to the right; live while held, one commit.
    let gain_box = |f: &Fixture| {
        let r = f.app.arrangement.rows.find(id).unwrap();
        f.app.arrangement.rows.tracks[r].state.gain
    };
    let before = gain_box(&f);
    f.h.press(zonus_ui::PointerButton::Primary, at(Slot::Fader, 0.0));
    f.deliver();
    assert!(
        params(&f).gain() < 1e-3,
        "jumped to the bottom: {}",
        params(&f).gain()
    );
    assert_eq!(gain_box(&f), before, "nothing committed while held");
    f.h.move_to(at(Slot::Fader, 0.5));
    f.deliver();
    let held = params(&f).gain();
    assert!(held > 0.0, "follows the pointer: {held}");
    f.h.release(zonus_ui::PointerButton::Primary, at(Slot::Fader, 0.5));
    f.deliver();
    assert_eq!(gain_box(&f), held, "committed where it was let go");

    // One undo takes the whole drag back, in the engine too.
    f.command(commands::UNDO);
    assert_eq!(gain_box(&f), before);
    assert_eq!(params(&f).gain(), before);

    // A double click on the pan knob centres it.
    f.app.session.project.set_track_pan(id, 0.5);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.h.double_click(at(Slot::Pan, 0.5));
    f.deliver();
    assert_eq!(params(&f).pan(), 0.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_header_selects_its_track_moves_by_a_drag_and_meters_what_plays() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "select") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    // Two more tracks to move between.
    for name in ["Spare 1", "Spare 2"] {
        f.app
            .session
            .project
            .add_track(name, zonus_box::Uuid::nil());
    }
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let origin = f.h.ui.rect(headers).unwrap();
    let lanes = f.app.arrangement.lanes().to_vec();
    assert!(lanes.len() >= 3, "{lanes:?}");
    let ids: Vec<_> = lanes
        .iter()
        .map(|l| f.app.arrangement.rows.tracks[l.index].id)
        .collect();
    // On a lane's body, below its controls' first row, left of them.
    let body = |l: &zonus_app_core::track_layout::LaneRow, dy: i32| {
        zonus_ui::Point::new(origin.x + 30.0, origin.y + (l.top + dy) as f32)
    };

    // A click selects; ⌘ adds; ⇧ runs from the first to the third.
    f.h.click(body(&lanes[0], 4));
    f.deliver();
    assert!(f.app.view.is_sole_selected_track(ids[0]));
    f.h.hold(zonus_ui::Modifiers {
        meta: true,
        ..Default::default()
    });
    f.h.click(body(&lanes[1], 4));
    f.h.release_modifiers();
    f.deliver();
    assert!(f.app.view.is_track_selected(ids[0]) && f.app.view.is_track_selected(ids[1]));
    f.h.click(body(&lanes[0], 4));
    f.deliver();
    f.h.hold(zonus_ui::Modifiers {
        shift: true,
        ..Default::default()
    });
    f.h.click(body(&lanes[2], 4));
    f.h.release_modifiers();
    f.deliver();
    assert_eq!(
        f.app.view.selected_tracks().len(),
        3,
        "{:?}",
        f.app.view.selected_tracks()
    );

    // The lowest lane on screen dragged above the first: the drop line shows while dragging, and
    // the release moves the track there, in the project and in the engine's tracks. (The last lane
    // may be under the bottom edge, past the strips under the ruler.)
    let height = f.app.arrangement.height as i32;
    let below = lanes
        .iter()
        .rposition(|l| l.top + 4 < height)
        .filter(|&i| i > 0)
        .expect("a lane below the first on screen");
    let last = &lanes[below];
    let moving = ids[below];
    f.h.press(zonus_ui::PointerButton::Primary, body(last, 4));
    f.deliver();
    let mid = body(&lanes[0], 2);
    f.h.move_to(zonus_ui::Point::new(mid.x - 25.0, mid.y));
    f.deliver();
    assert!(
        f.app.arrangement.drop.is_some(),
        "a drop line while dragging"
    );
    f.h.release(
        zonus_ui::PointerButton::Primary,
        zonus_ui::Point::new(mid.x - 25.0, mid.y),
    );
    f.deliver();
    assert!(f.app.arrangement.drop.is_none());
    let first = f.app.arrangement.lanes()[0];
    assert_eq!(
        f.app.arrangement.rows.tracks[first.index].id, moving,
        "moved to the top"
    );
    assert!(
        f.app
            .audio
            .handle
            .track_infos()
            .iter()
            .any(|t| t.box_id == moving),
        "the engine has its tracks again"
    );

    // Played, the tracks with audio meter it.
    f.command(commands::RETURN_TO_START);
    f.key("Space");
    let block = f.app.audio.config.as_ref().unwrap().max_frames as usize;
    f.backend
        .pump(&zonus_io_api::DeviceId("speakers".into()), 48000 / block);
    f.app.idle(&mut f.h.ui, Instant::now());
    let meters = f.app.arrangement.header_meters(&f.app.metering);
    assert!(
        meters.iter().any(|m| m.bars.iter().any(|(n, _)| *n > 0.3)),
        "a meter moves: {meters:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}
