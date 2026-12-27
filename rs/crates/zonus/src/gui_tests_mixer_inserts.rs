//! The mixer's insert positions driven as the app is (lane J): a click on a device's position opens
//! its window, a right-click opens its menu, and a click on an empty position opens the browser.

use super::*;
use zonus_app_core::mixer::MixerSlot;

use super::mixer::tall;

#[test]
fn an_insert_opens_its_device_and_its_menu_bypasses() {
    let Some((dir, copy)) = corpus_copy("fx-chains.zproj", "mixer-inserts") else {
        return;
    };
    let mut f = Fixture::new();
    // Without the device library every device is a stand-in, whose click is a notice instead.
    let bundle = super::fx::device_bundle();
    if let Some(b) = &bundle {
        f.app.audio.use_device_bundle(b).expect("the bundle opens");
    }
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let mixer = f.app.views[0].1.mixer.as_ref().map(|m| m.view).unwrap();
    let o = f.h.ui.rect(mixer).unwrap().origin();
    // A track with a device in its first position.
    let (track, r) = {
        let p = &f.app.session.project;
        f.app
            .mixer
            .placed()
            .into_iter()
            .filter(|(s, _)| !s.master)
            .filter(|(s, _)| !s.chain.is_empty())
            .map(|(s, r)| (s.id, r))
            .find(|(t, r)| !r.inserts.is_empty() && !p.effect_ids(*t).is_empty())
            .expect("a strip with a chain")
    };
    let device = f
        .app
        .mixer
        .strips
        .iter()
        .find(|s| s.id == track)
        .unwrap()
        .chain[0]
        .device;
    let mid = |r: zonus_app_core::geometry::Rect| {
        zonus_ui::Point::new(o.x + (r.x + r.w / 2) as f32, o.y + (r.y + r.h / 2) as f32)
    };
    assert_eq!(
        f.app
            .mixer
            .slot_at(r.inserts[0].x + 2, r.inserts[0].y + 2)
            .map(|(_, s, _)| s),
        Some(MixerSlot::Insert(0))
    );

    // A click on the device's position: its window, or a stand-in's notice (lane G).
    f.h.click(mid(r.inserts[0]));
    f.deliver();
    f.deliver();
    if bundle.is_some() {
        assert!(
            f.app
                .fx
                .devices
                .windows
                .is_open(&f.app.model.layout, device),
            "the device's window is up"
        );
    } else {
        let notice = f.s.alerts.last().map(|a| a.title.clone());
        assert!(
            notice
                .as_deref()
                .is_some_and(|t| t.ends_with("is not in this build's devices")),
            "a stand-in explains itself: {notice:?}"
        );
    }

    // Its menu: Bypass, one undo step.
    let bypassed = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(device)
            .unwrap()
            .get(zonus_model::schema::key::BYPASS)
            .to_bool()
    };
    f.h.right_click(mid(r.inserts[0]));
    f.deliver();
    f.h.click_on(Role::MenuItemCheckBox, Some("Bypass"));
    f.deliver();
    assert!(bypassed(&f), "bypassed");
    f.command(commands::UNDO);
    assert!(!bypassed(&f), "one undo step");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_empty_insert_opens_the_browser_and_appends_to_the_clicked_tracks_chain() {
    use zonus_app_core::mixer_columns::chain_of;
    use zonus_box::Uuid;
    use zonus_model::project::{FxPlacement, PathPoint};
    use zonus_plugin_api::{Format, PluginDescriptor};

    let mut f = Fixture::new();
    let name = "Mixer Test Effect";
    let plugin = PluginDescriptor {
        format: Format::Clap,
        id: "org.zonus.test.mixer-effect".into(),
        name: name.into(),
        vendor: String::new(),
        version: String::new(),
        description: String::new(),
        features: Vec::new(),
        path: PathBuf::from("mixer-test-effect.clap"),
    };
    let reference = zonus_engine::plugin_refs::stored_ref_of(&plugin);
    f.app.fx.plugins.known = vec![plugin];
    let p = &mut f.app.session.project;
    let track = p.add_track("Target", Uuid::nil());
    let selected = p.add_track("Selected", Uuid::nil());
    let first = p.add_plugin_effect(track, &reference);
    let tree = p.add_fx_tree(track, PathPoint::PostPan, PathPoint::PostPan, 1.0);
    let last = p.add_plugin_effect_at(
        track,
        &reference,
        Uuid::nil(),
        FxPlacement::SerialAfter,
        tree,
    );
    f.app.view.select_track(Some(selected));
    if f.app.model.layout.is_shown(zonus_app_core::dock_layout::FX) {
        f.command(commands::SHOW_FX_PANEL);
    }
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let mixer = f.app.views[0].1.mixer.as_ref().unwrap().view;
    let o = f.h.ui.rect(mixer).unwrap().origin();
    let (_, strip) = f
        .app
        .mixer
        .placed()
        .into_iter()
        .find(|(s, _)| s.id == track)
        .unwrap();
    let slot = strip.inserts[3];
    let at = zonus_ui::Point::new(
        o.x + (slot.x + slot.w / 2) as f32,
        o.y + (slot.y + slot.h / 2) as f32,
    );
    let chain = |f: &Fixture| {
        chain_of(&f.app.session.project, track, &[])
            .into_iter()
            .map(|s| s.device)
            .collect::<Vec<_>>()
    };

    f.h.click(at);
    f.deliver();
    assert!(f.h.access().find(Role::Dialog, None).is_some());
    f.h.shortcut("Escape");
    f.deliver();
    assert!(f.h.access().find(Role::Dialog, None).is_none());
    assert_eq!(chain(&f), [first, last]);

    f.h.click(at);
    f.deliver();
    f.h.type_text(name);
    f.deliver();
    f.h.shortcut("Enter");
    f.deliver();
    assert!(f.h.access().find(Role::Dialog, None).is_none());
    assert!(!f.app.model.layout.is_shown(zonus_app_core::dock_layout::FX));
    assert!(!f.app.fx.tracks.is_open(&f.app.model.layout, track));
    assert!(f.app.session.project.effect_ids(selected).is_empty());
    assert_eq!(f.app.session.project.effect_ids(track), [first]);
    let after = chain(&f);
    assert_eq!(after.len(), 3);
    assert_eq!(after[..2], [first, last]);
    assert_eq!(
        f.app
            .session
            .project
            .graph()
            .get_box(after[2])
            .and_then(zonus_model::plugin::PluginRef::of),
        Some(reference)
    );
    f.command(commands::UNDO);
    assert_eq!(chain(&f), [first, last]);
}
