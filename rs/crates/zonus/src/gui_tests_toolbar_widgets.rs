//! The transport toolbar's live controls as the app keeps them (C++ `MainComponentToolbarWidgets`):
//! each in a room as wide as its widest reading, so nothing beside it moves as the numbers change;
//! the beat indicator lighting the beat the click reached; the IN and OUT meters following the
//! input and the program.

use super::*;
use zonus_io_api::fake::InputSignal;

/// The toolbar's meters, as an assistive technology finds them: caption, bounds and widget.
fn meters(f: &mut Fixture) -> Vec<(String, zonus_ui::Rect, zonus_ui::WidgetId)> {
    (f.h.access().all(Role::Meter).into_iter())
        .filter_map(|n| Some((n.label()?.to_string(), n.bounds?, n.widget())))
        .filter(|(l, _, _)| l == "IN" || l == "OUT")
        .collect()
}

/// The position read-out's text and width as laid out.
fn position(f: &mut Fixture) -> (String, f32) {
    (f.h.access().all(Role::Label).into_iter())
        .find_map(|n| {
            let v = n.node.value()?.to_string();
            (v.contains("  |  ")).then(|| (v, n.bounds.map_or(0.0, |b| b.w)))
        })
        .expect("the position read-out")
}

/// The beat indicator's value ("4 beats", "Beat 2 of 4").
fn beat(f: &mut Fixture) -> String {
    (f.h.access().all(Role::Label).into_iter())
        .filter_map(|n| n.node.value().map(str::to_string))
        .find(|v| v.starts_with("Beat ") || v.ends_with(" beats"))
        .expect("the beat indicator")
}

#[test]
fn the_readouts_keep_their_rooms_the_beat_lights_and_the_in_meter_follows_the_input() {
    let tone = InputSignal::Generator(Box::new(|_, t| (t as f32 * 0.05).sin() * 0.5));
    let mut f = Fixture::with_device(FakeDevice::interface("speakers", 2, 2).with_input(tone));
    // A monitored track: the input's tone reaches the output.
    let p = &mut f.app.session.project;
    let track = p.add_track("Vox", zonus_box::Uuid::nil());
    p.set_track_input_bus(track, "");
    p.set_track_monitoring(track, true);
    f.app.adopt_engine().unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let before = meters(&mut f);
    let (_, still_w) = position(&mut f);
    assert_eq!(
        before.len(),
        2,
        "IN and OUT on the transport bar: {before:?}"
    );
    assert_eq!(
        beat(&mut f),
        "4 beats",
        "stopped: the bar's shape, nothing lit"
    );

    assert!(f.key("Space"));
    let device = zonus_io_api::DeviceId("speakers".into());
    let block = f.app.audio.config.as_ref().unwrap().max_frames as usize;
    f.backend
        .pump(&device, (1.3 * f.app.audio.rate()) as usize / block + 1);
    f.with(|a, h| a.idle(h.ui(), std::time::Instant::now()));
    f.h.frame();
    let (pos, moving_w) = position(&mut f);
    assert!(pos.contains("|  00:01."), "the position moved on: {pos}");
    // Tabular digits: other numbers of the same form are exactly as wide.
    assert_eq!(moving_w, still_w, "{pos} as wide as at the start");
    let lit = beat(&mut f);
    assert!(lit.starts_with("Beat ") && lit.ends_with(" of 4"), "{lit}");

    // The position grew from 00:00.000 to 00:01.3..; the meters after it did not move.
    let after = meters(&mut f);
    let at = |m: &[(String, zonus_ui::Rect, zonus_ui::WidgetId)]| {
        m.iter()
            .map(|(l, r, _)| (l.clone(), r.x))
            .collect::<Vec<_>>()
    };
    assert_eq!(at(&after), at(&before), "fixed rooms");

    for caption in ["IN", "OUT"] {
        let (_, _, meter) = after.iter().find(|(l, _, _)| l == caption).unwrap().clone();
        let levels = (f.h.ui)
            .with_widget::<zonus_app_ui::toolbar_widgets::ToolbarMeter, _>(meter, |m, _| m.levels())
            .expect("a meter widget");
        assert!(levels[0] > 0.01, "{caption} shows the tone: {levels:?}");
    }
}

/// The face toolbar button `label` is painted in, as its widget's first primitive draws it.
fn button_face(f: &mut Fixture, label: &str) -> zonus_ui::Colour {
    let node = (f.h.access().all(Role::Button).into_iter())
        .find(|n| n.label() == Some(label))
        .unwrap_or_else(|| panic!("no {label:?} button"));
    let list = f.h.ui.display_list(node.widget()).expect("painted");
    list.items()
        .iter()
        .find_map(|p| match p {
            zonus_ui::Primitive::Rect {
                fill: zonus_ui::Paint::Solid(c),
                ..
            } => Some(*c),
            _ => None,
        })
        .expect("a face")
}

#[test]
fn a_toolbar_button_is_lit_in_its_commands_colour_while_the_command_is_on() {
    use zonus_app_ui::theme::tokens as t;
    let mut f = Fixture::new();
    let colour = |f: &mut Fixture, token: &str| {
        f.h.ui
            .theme()
            .colour(token, zonus_ui::WidgetState::default())
    };
    let (metro, play) = (colour(&mut f, t::METRO), colour(&mut f, t::TRANSPORT_PLAY));
    let idle_metro = button_face(&mut f, "Metronome");
    let was_on = f.app.audio.handle.metronome_settings().is_enabled();
    assert_eq!(
        idle_metro == metro,
        was_on,
        "lit only while the click is on"
    );

    f.command(commands::TOGGLE_METRONOME);
    f.with(|a, h| a.idle(h.ui(), std::time::Instant::now()));
    f.h.frame();
    let face = button_face(&mut f, "Metronome");
    assert_eq!(face == metro, !was_on, "{face:?} against {metro:?}");

    assert_ne!(button_face(&mut f, "Play / Pause"), play, "stopped: unlit");
    assert!(f.key("Space"));
    f.with(|a, h| a.idle(h.ui(), std::time::Instant::now()));
    f.h.frame();
    assert_eq!(button_face(&mut f, "Play / Pause"), play, "playing: green");
}

/// The Play button's face, its icon and that icon's ink, as painted.
fn play_paint(f: &mut Fixture) -> (zonus_ui::Colour, zonus_ui::ImageId, zonus_ui::Colour) {
    f.with(|a, h| a.idle(h.ui(), std::time::Instant::now()));
    f.h.frame();
    let face = button_face(f, "Play / Pause");
    let node = (f.h.access().all(Role::Button).into_iter())
        .find(|n| n.label() == Some("Play / Pause"))
        .expect("Play");
    let list = f.h.ui.display_list(node.widget()).expect("painted");
    let (image, tint) = (list.items().iter())
        .find_map(|p| match p {
            zonus_ui::Primitive::Image { image, tint, .. } => Some((*image, tint.unwrap())),
            _ => None,
        })
        .expect("an icon");
    (face, image, tint)
}

#[test]
fn play_is_drawn_as_pause_while_it_rolls_and_a_paused_play_flashes_its_glyph() {
    use zonus_app_ui::theme::tokens as t;
    let mut f = Fixture::new();
    let play = (f.h.ui)
        .theme()
        .colour(t::TRANSPORT_PLAY, zonus_ui::WidgetState::default());
    let (face, play_icon, _) = play_paint(&mut f);
    assert_ne!(face, play, "stopped: unlit");

    assert!(f.key("Space"));
    let (face, icon, _) = play_paint(&mut f);
    assert_eq!(face, play, "rolling: lit");
    assert_ne!(icon, play_icon, "drawn as Pause");

    assert!(f.key("Space"));
    assert!(f.app.audio.transport().is_paused());
    let (face, icon, ink) = play_paint(&mut f);
    assert_eq!(face, play, "paused: still lit");
    assert_eq!(icon, play_icon, "drawn as Play again");
    assert_ne!(ink, face, "the glyph shown first");
    // The pulse flips after 450 ms: the glyph takes the face's colour and vanishes.
    std::thread::sleep(
        zonus_app_core::transport_pulse::PULSE + std::time::Duration::from_millis(30),
    );
    let (face, _, ink) = play_paint(&mut f);
    assert_eq!(ink, face, "the glyph vanishes into the face");

    f.command(commands::TRANSPORT_STOP);
    let (face, _, _) = play_paint(&mut f);
    assert_ne!(face, play, "stopped: unlit again");
}

/// The click's on/off and the count-in come back as they were left: both kept in `ui.json` (C++
/// `toggleMetronome`, `cycleCountIn`), and Count-In names the bars it will count.
#[test]
fn the_metronome_switch_and_the_count_in_are_kept_in_ui_json() {
    use zonus_app_core::ui_settings::UiSettings;
    let dir = std::env::temp_dir().join(format!("zonus-metronome-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ui.json"), r#"{"exportTailSeconds": 7.5}"#).unwrap();
    let mut f = Fixture::new();
    f.app.model.dir = Some(dir.clone());

    let was_on = f.app.audio.handle.metronome_settings().is_enabled();
    f.command(commands::TOGGLE_METRONOME);
    let (on_disk, read) = UiSettings::load(&dir);
    assert!(read);
    assert_eq!(
        (
            on_disk.metronome_enabled,
            f.app.model.settings.metronome_enabled
        ),
        (!was_on, !was_on),
        "the switch kept as the engine has it"
    );

    let start = f.app.model.settings.metronome_count_in_bars;
    let mut seen = Vec::new();
    for _ in 0..3 {
        f.command(commands::CYCLE_COUNT_IN);
        let (on_disk, _) = UiSettings::load(&dir);
        let (name, _) = commands::display(commands::CYCLE_COUNT_IN, &f.app.ctx).unwrap();
        seen.push((on_disk.metronome_count_in_bars, name));
    }
    let want: Vec<(i32, String)> = (1..=3)
        .map(|i| (start + i) % 3)
        .map(|b| (b, format!("Count-In: {b} bar(s)")))
        .collect();
    assert_eq!(
        seen, want,
        "from {start}: 0, 1, 2 bars and round again, each kept"
    );
    assert_eq!(
        UiSettings::load(&dir).0.export_tail_seconds,
        7.5,
        "other keys left alone"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// C++ `ReadoutWidget`'s click: the latency read-out opens Audio Settings, where the latency
/// comes from.
#[test]
fn a_click_on_the_latency_read_out_opens_audio_settings() {
    let mut f = Fixture::new();
    f.h.frame();
    let at = (f.h.access().all(Role::Label).into_iter())
        .find(|n| (n.node.value()).is_some_and(|v| v.starts_with("Lat") || v.ends_with(" ms")))
        .and_then(|n| n.bounds)
        .expect("the latency read-out on the toolbar");
    assert!(f.app.settings_ui.audio.window().is_none());
    f.h.click(zonus_ui::Point::new(at.x + at.w / 2.0, at.y + at.h / 2.0));
    f.deliver();
    assert!(
        f.app.settings_ui.audio.window().is_some(),
        "the Audio Settings window"
    );
}

/// A thicker toolbar draws bigger icons, and its meters grow only across the bar: in a row they
/// keep their 32 px width and get taller; standing, they are turned, keep 32 px of height and get
/// wider (the person's rule, 2026-10-26).
#[test]
fn a_thicker_toolbar_grows_its_icons_and_its_meters_only_across_it() {
    let mut f = Fixture::new();
    let i = (f.app.model.toolbars.iter())
        .position(|t| t.id == "transport")
        .expect("the transport toolbar");
    f.app.model.toolbars[i].height = 40;
    f.with(|a, h| {
        for (_, v) in &mut a.views {
            v.rebuild_toolbars(h.ui(), &a.model, &a.ctx);
        }
    });
    f.deliver();
    f.h.frame();
    let control = 40.0 - 6.0;
    let sizes: Vec<(f32, f32)> = meters(&mut f).iter().map(|m| (m.1.w, m.1.h)).collect();
    assert_eq!(
        sizes,
        [(32.0, control), (32.0, control)],
        "in a row: as wide as ever, as tall as the bar's controls"
    );
    // The icons: 6 px inside the bar's controls, as 16 px is inside 22 on the default bar.
    let strip = f.h.ui.dock_panel("toolbar:transport").unwrap();
    let icons: Vec<f32> = (f.h.ui.children(strip).iter())
        .filter_map(|&c| f.h.ui.display_list(c))
        .flat_map(|l| {
            l.items()
                .iter()
                .filter_map(|p| match p {
                    zonus_ui::Primitive::Image { rect, .. } => Some(rect.w),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        !icons.is_empty() && icons.iter().all(|w| *w == control - 6.0),
        "every icon {} px: {icons:?}",
        control - 6.0
    );

    // Standing beside the arrangement: turned, 32 px tall, as wide as the bar's controls.
    let grip =
        f.h.access()
            .get(Role::Splitter, Some("Move Transport"))
            .centre();
    let arr =
        f.h.ui
            .rect(
                f.h.ui
                    .dock_panel(zonus_app_core::dock_layout::ARRANGEMENT)
                    .unwrap(),
            )
            .unwrap();
    let to = zonus_ui::Point::new(arr.x + 60.0, arr.y + arr.h / 2.0);
    f.h.press(zonus_ui::PointerButton::Primary, grip);
    for k in 1..=8 {
        let t = k as f32 / 8.0;
        f.h.move_to(zonus_ui::Point::new(
            grip.x + (to.x - grip.x) * t,
            grip.y + (to.y - grip.y) * t,
        ));
    }
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    f.h.frame();
    let sizes: Vec<(f32, f32)> = meters(&mut f).iter().map(|m| (m.1.w, m.1.h)).collect();
    assert_eq!(
        sizes,
        [(control, 32.0), (control, 32.0)],
        "standing: turned, as wide as the bar's controls"
    );
    let win = f.h.window;
    super::fx::snapshot_window_if_asked(&mut f, win, "-thick-standing-transport");
}

/// C++ `commandBadge`: the toolbar's Count-In draws how many bars it counts on its ring -- a
/// button merely lit could not say which of 1 and 2 -- and nothing at 0.
#[test]
fn the_count_in_button_carries_its_bar_count_on_its_icon() {
    let mut f = Fixture::new();
    let badge = |f: &mut Fixture| {
        f.with(|a, h| a.idle(h.ui(), std::time::Instant::now()));
        f.h.frame();
        let node = (f.h.access().all(Role::Button).into_iter())
            .find(|n| n.label().is_some_and(|l| l.starts_with("Count-In")))
            .expect("the Count-In button on the main toolbar");
        let w = node.widget();
        f.h.ui
            .widget::<zonus_ui::Button>(w)
            .unwrap()
            .badge()
            .to_string()
    };
    let mut seen = Vec::new();
    for _ in 0..3 {
        f.command(commands::CYCLE_COUNT_IN);
        seen.push((f.app.model.settings.metronome_count_in_bars, badge(&mut f)));
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            (0, String::new()),
            (1, "1".to_string()),
            (2, "2".to_string())
        ],
        "the bars on the icon, none at 0"
    );
}
