//! The Inspector driven as the app is (lane G): it follows the selected track, and a name typed
//! into it renames the track in one undo step.

use super::*;

#[test]
fn the_inspector_follows_the_selected_track_and_renames_it() {
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::INSPECTOR)
    {
        f.command(commands::SHOW_INSPECTOR);
    }
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    assert!(
        f.app.views[0].1.inspector.is_some(),
        "the Inspector was registered"
    );
    let win = f.app.main_window().unwrap();
    snapshot_window_into(&mut f, win, "ZONUS_FX_SNAPSHOT", "-inspector");
    let field = f.h.access().find(Role::TextInput, None);
    assert!(field.is_some(), "the name row is shown for one track");
    f.h.click_on(Role::TextInput, None);
    f.key("Cmd+A");
    f.h.type_text("Lead");
    f.h.shortcut("Enter");
    f.deliver();
    assert_eq!(f.app.session.project.track_name(t), "Lead", "renamed");
    f.command(commands::UNDO);
    assert_eq!(f.app.session.project.track_name(t), "Vox", "one undo step");
}

#[test]
fn the_inspectors_input_button_offers_the_routing_menu() {
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::INSPECTOR)
    {
        f.command(commands::SHOW_INSPECTOR);
    }
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let before = f.app.session.project.track_input_bus(t);
    let button = f.app.views[0].1.inspector.as_ref().unwrap().input_button();
    let r = f.h.ui.rect(button).expect("the Input button is laid out");
    f.h.click(zonus_ui::Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
    f.deliver();
    let default =
        f.h.access()
            .find(Role::MenuItemCheckBox, Some("Default (first channels)"))
            .and_then(|n| n.bounds)
            .expect("the routing panel's input menu");
    f.h.click(zonus_ui::Point::new(
        default.x + 5.0,
        default.y + default.h / 2.0,
    ));
    f.deliver();
    assert_eq!(
        f.app.session.project.track_input_bus(t),
        "",
        "the default input chosen (was {before:?})"
    );
}

#[test]
fn the_inspectors_waveform_colours_button_opens_the_colours_editor() {
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::INSPECTOR)
    {
        f.command(commands::SHOW_INSPECTOR);
    }
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let popups = |f: &Fixture| f.app.colours_editors.len();
    let before = popups(&f);
    f.h.click_on(Role::Button, Some("Waveform colours\u{2026}"));
    f.deliver();
    assert_eq!(popups(&f), before + 1, "the editor opened for the track");
}

#[test]
fn the_inspectors_gain_slider_reaches_the_engine_while_it_drags() {
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::INSPECTOR)
    {
        f.command(commands::SHOW_INSPECTOR);
    }
    // Added as the app adds one, so the engine has it.
    f.command(commands::ADD_TRACK);
    let p = &f.app.session.project;
    let master = p.master_track();
    let t = p
        .tracks()
        .into_iter()
        .find(|t| Some(*t) != master)
        .expect("a track");
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let mark = f.app.session.project.graph().history_mark();
    let slider = f.app.views[0].1.inspector.as_ref().unwrap().gain_slider();
    let r = f.h.ui.rect(slider).expect("the Gain slider is laid out");
    let y = r.y + r.h / 2.0;
    let from = zonus_ui::Point::new(r.x + r.w / 2.0, y);
    let to = zonus_ui::Point::new(r.x + r.w * 0.9, y);
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.h.move_to(zonus_ui::Point::new(r.x + r.w * 0.7, y));
    f.h.move_to(to);
    f.deliver();
    let live = f.app.audio.handle.track_params(t).map(|p| p.gain());
    assert!(
        live.is_some_and(|g| g > 1.05),
        "the engine has the dragged gain before the release: {live:?}"
    );
    assert_eq!(
        f.app.session.project.graph().history_mark(),
        mark,
        "nothing committed while it drags"
    );
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let kept = f.app.session.project.track_gain(t);
    assert!(kept > 1.05, "the release commits the value: {kept}");
}

#[test]
fn a_clips_fade_curve_offers_every_shape_cpp_has() {
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::INSPECTOR)
    {
        f.command(commands::SHOW_INSPECTOR);
    }
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    let c = p.add_clip(
        t,
        &zonus_model::project::ClipInput {
            name: "Take 1".into(),
            length: 48000,
            source_rate: 48000.0,
            media: "vox.wav".into(),
            ..Default::default()
        },
        "/nowhere/vox.wav",
    );
    f.app.view.select_clip(c);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.h.click_on(Role::ComboBox, Some("Fade out curve"));
    f.deliver();
    f.h.click_on(Role::MenuItemCheckBox, Some("Logarithmic"));
    f.deliver();
    let what = zonus_app_core::inspector::inspected(&f.app.view, &f.app.session.project);
    let s = zonus_app_core::inspector::scene(&f.app.session.project, &f.app.view, what, &[]);
    assert_eq!(
        s.fade_out.map(|f| f.curve),
        Some(4),
        "the fifth shape (C++: Linear, Equal Power, S-Curve, Exponential, Logarithmic)"
    );
}

#[test]
fn the_inspectors_gain_read_out_takes_a_typed_value_in_db() {
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::INSPECTOR)
    {
        f.command(commands::SHOW_INSPECTOR);
    }
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let field = f.app.views[0].1.inspector.as_ref().unwrap().gain_field();
    let r = f.h.ui.rect(field).expect("the read-out is laid out");
    f.h.click(zonus_ui::Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
    f.key("Cmd+A");
    f.h.type_text("-6");
    f.h.shortcut("Enter");
    f.deliver();
    let g = f.app.session.project.track_gain(t);
    assert!((g - 0.501).abs() < 0.01, "-6 dB as typed: {g}");
    f.command(commands::UNDO);
    assert!(
        (f.app.session.project.track_gain(t) - 1.0).abs() < 1e-4,
        "one undo step"
    );
}

#[test]
fn the_inspectors_channels_offer_cpps_widths_and_other_asks_for_one() {
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::INSPECTOR)
    {
        f.command(commands::SHOW_INSPECTOR);
    }
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.h.click_on(Role::ComboBox, Some("Channels"));
    f.deliver();
    assert!(
        f.h.access()
            .find(Role::MenuItemCheckBox, Some("2 (stereo)"))
            .is_some(),
        "the stereo width named"
    );
    f.h.click_on(Role::MenuItemCheckBox, Some("6"));
    f.deliver();
    assert_eq!(f.app.session.project.track_channels(t), 6);

    f.h.click_on(Role::ComboBox, Some("Channels"));
    f.deliver();
    f.h.click_on(Role::MenuItemCheckBox, Some("Other\u{2026}"));
    f.deliver();
    f.key("Cmd+A");
    f.h.type_text("10");
    f.h.shortcut("Enter");
    f.deliver();
    assert_eq!(
        f.app.session.project.track_channels(t),
        10,
        "a typed width, from Other..."
    );
}

#[test]
fn the_inspectors_solo_with_the_exclusive_modifier_solos_the_track_alone() {
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::INSPECTOR)
    {
        f.command(commands::SHOW_INSPECTOR);
    }
    let p = &mut f.app.session.project;
    let a = p.add_track("A", zonus_box::Uuid::nil());
    let b = p.add_track("B", zonus_box::Uuid::nil());
    p.set_track_soloed(b, true);
    f.app.view.select_track(Some(a));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    // The exclusive role's default modifier: ⌘ on macOS, Ctrl elsewhere.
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
    f.h.click_on(Role::Button, Some("Solo"));
    // Delivered while ⌘ is held, as the shell delivers a click's actions before the next event:
    // the app reads the modifiers then, and a release (`Ui::set_modifiers`) comes after.
    f.deliver();
    f.h.release_modifiers();
    let soloed = |t| {
        f.app
            .session
            .project
            .graph()
            .get_box(t)
            .is_some_and(|b| b.get(zonus_model::schema::key::SOLOED).to_bool())
    };
    let (sa, sb) = (soloed(a), soloed(b));
    assert!(sa && !sb, "A alone (a {sa}, b {sb})");
}

#[test]
fn a_right_click_on_solo_makes_the_track_solo_safe_and_a_double_click_resets_the_gain() {
    let mut f = Fixture::new();
    if !f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::INSPECTOR)
    {
        f.command(commands::SHOW_INSPECTOR);
    }
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    p.set_track_gain(t, 0.5);
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let flag = |f: &Fixture, k: &str| {
        f.app
            .session
            .project
            .graph()
            .get_box(t)
            .is_some_and(|b| b.get(k).to_bool())
    };
    let solo = f.h.access().get(Role::Button, Some("Solo")).centre();
    f.h.press(zonus_ui::PointerButton::Secondary, solo);
    f.h.release(zonus_ui::PointerButton::Secondary, solo);
    f.deliver();
    assert!(
        flag(&f, zonus_model::schema::key::SOLO_SAFE),
        "solo-safe on a right click"
    );
    assert!(
        !flag(&f, zonus_model::schema::key::SOLOED),
        "and not soloed"
    );

    let slider = f.app.views[0].1.inspector.as_ref().unwrap().gain_slider();
    let r = f.h.ui.rect(slider).unwrap();
    f.h.double_click(zonus_ui::Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
    f.deliver();
    let g = f.app.session.project.track_gain(t);
    assert!((g - 1.0).abs() < 1e-4, "a double click back to unity: {g}");
}

#[test]
fn the_inspectors_colour_is_seen_while_it_is_picked_and_kept_in_one_step() {
    let mut f = Fixture::new();
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let colour = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(t)
            .unwrap()
            .get(zonus_model::schema::key::COLOUR)
            .to_int() as u32
    };
    let depth = f.app.session.project.graph().history_mark().depth;
    f.with(|a, h| a.inspector_colour(h.ui(), 0xff11_2233, false));
    assert_eq!(colour(&f), 0xff11_2233, "seen while the picker moves");
    f.with(|a, h| a.inspector_colour(h.ui(), 0xff44_5566, false));
    f.with(|a, h| a.inspector_colour(h.ui(), 0xff77_8899, true));
    assert_eq!(colour(&f), 0xff77_8899, "kept");
    assert_eq!(
        f.app.session.project.graph().history_mark().depth,
        depth + 1,
        "one undo step"
    );
}

#[test]
fn a_comps_colour_is_seen_while_it_is_picked_and_kept_in_one_step() {
    let mut f = Fixture::new();
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    let cg = p.add_comp_group(t, 48_000, 4 * 48_000);
    p.add_take(cg, "a.wav", 0, 10 * 48_000, "Take A", 0);
    f.app.view.select_comps(vec![cg]);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let colour = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(cg)
            .unwrap()
            .get(zonus_model::schema::key::COLOUR)
            .to_int() as u32
    };
    let depth = f.app.session.project.graph().history_mark().depth;
    let live = f.with(|a, h| a.inspector_colour(h.ui(), 0xff11_2233, false));
    assert!(live, "a comp's colour is previewed (C++ `previewColour`)");
    assert_eq!(colour(&f), 0xff11_2233, "seen while the picker moves");
    f.with(|a, h| a.inspector_colour(h.ui(), 0xff77_8899, true));
    assert_eq!(colour(&f), 0xff77_8899, "kept");
    assert_eq!(
        f.app.session.project.graph().history_mark().depth,
        depth + 1,
        "one undo step"
    );
}
