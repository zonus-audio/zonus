//! Devices this machine cannot make, as the app tells them (lane G, C++
//! `MainComponentMissingDevices`): Edit on a stand-in gives its notice, whose Remove takes it out
//! in one undo step; a project that opens with one says so.

use super::*;
use zonus_model::plugin::PluginRef;

/// A track with a plug-in no scan has found: a stand-in in the engine.
fn with_a_stand_in(f: &mut Fixture) -> Option<(zonus_box::Uuid, zonus_box::Uuid)> {
    let bundle = super::super::fx::device_bundle()?;
    f.app
        .audio
        .use_device_bundle(&bundle)
        .expect("the bundle opens");
    let p = &mut f.app.session.project;
    let t = p.add_track("Vox", zonus_box::Uuid::nil());
    let fx = p.add_plugin_effect(t, &PluginRef::new("vst3", "00", "Not Here"));
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.fx_edited(h.ui()));
    f.deliver();
    Some((t, fx))
}

#[test]
fn edit_on_a_stand_in_explains_it_and_remove_takes_it_out() {
    let mut f = Fixture::new();
    let Some((t, fx)) = with_a_stand_in(&mut f) else {
        println!("SKIPPED: no device bundle, so no device factory");
        return;
    };
    // Close first: nothing changes, and no window opens.
    f.s.answers.push_back(Some(2));
    f.with(|a, h| {
        a.request_device_window(fx);
        a.open_requested_devices(h)
    });
    let notice = f.s.alerts.last().expect("a notice").clone();
    assert_eq!(notice.title, "Not Here is not installed");
    assert_eq!(
        notice.buttons,
        ["Remove from Chain", "Scan for Plug-ins", "Close"]
    );
    assert!(notice.text.contains("chain on \"Vox\""), "{}", notice.text);
    assert_eq!(f.app.session.project.effect_ids(t), [fx], "kept on Close");
    assert!(
        f.app.fx.devices.windows.devices().is_empty(),
        "a stand-in has no editor window"
    );

    f.s.answers.push_back(Some(0));
    f.with(|a, h| {
        a.request_device_window(fx);
        a.open_requested_devices(h)
    });
    assert!(
        f.app.session.project.effect_ids(t).is_empty(),
        "removed from the chain"
    );
    f.command(commands::UNDO);
    assert_eq!(f.app.session.project.effect_ids(t), [fx], "one undo step");
}

#[test]
fn a_project_opened_with_a_stand_in_says_so() {
    let mut f = Fixture::new();
    if with_a_stand_in(&mut f).is_none() {
        println!("SKIPPED: no device bundle, so no device factory");
        return;
    }
    let dir = std::env::temp_dir().join(format!("zonus-missing-dev-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let folder = dir.join("lost.zproj");
    zonus_model::bundle::save_folder(&mut f.app.session.project, 48000.0, &folder).expect("saved");
    f.s.folders.push_back(folder);
    // Don't Save the changes made here, then Later.
    f.s.answers.push_back(Some(1));
    f.s.answers.push_back(Some(1));
    f.command(commands::OPEN_PROJECT);
    let report =
        f.s.alerts
            .iter()
            .find(|a| a.title == "1 device not installed")
            .unwrap_or_else(|| panic!("the report: {:?}", f.s.alerts));
    assert!(
        report.text.starts_with("Not Here  -  on Vox"),
        "{}",
        report.text
    );
    assert_eq!(report.buttons, ["Scan for Plug-ins", "Later"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_selected_missing_plug_in_offers_the_scan_in_its_strip() {
    let mut f = Fixture::new();
    if !f.app.model.layout.is_shown(zonus_app_core::dock_layout::FX) {
        f.command(commands::SHOW_FX_PANEL);
    }
    let Some((_t, fx)) = with_a_stand_in(&mut f) else {
        println!("SKIPPED: no device bundle, so no device factory");
        return;
    };
    for _ in 0..3 {
        f.deliver();
    }
    let scan = || Some("Scan for Plug-ins");
    assert!(
        f.h.access().find(Role::Button, scan()).is_none(),
        "nothing selected, no scan"
    );
    let graph = f.app.views[0].1.fx.as_ref().unwrap().graph();
    let o = f.h.ui.rect(graph).unwrap();
    let blocks = f.app.fx.panel.scene(&f.app.session.project).graph.blocks;
    let b = blocks.iter().find(|b| b.device == fx).expect("its block");
    f.h.click(zonus_ui::Point::new(
        o.x + (b.bounds.x + 8) as f32,
        o.y + (b.bounds.y + b.bounds.h / 2) as f32,
    ));
    f.deliver();
    f.deliver();
    assert!(
        f.app.fx.panel.scene(&f.app.session.project).strip.scan,
        "the stand-in selected"
    );
    assert!(
        f.h.access().find(Role::Button, scan()).is_some(),
        "the strip offers the scan"
    );
    f.h.click_on(Role::Button, scan());
    f.deliver();
    let said =
        f.h.access()
            .nodes()
            .into_iter()
            .any(|n| format!("{n:?}").contains("Scanning for plug-ins"));
    assert!(said, "the scan started (the status says so)");
}

#[test]
fn a_track_header_marks_a_missing_device_and_names_it() {
    let mut f = Fixture::new();
    let Some((t, _)) = with_a_stand_in(&mut f) else {
        println!("SKIPPED: no device bundle, so no device factory");
        return;
    };
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    let rows = f.app.arrangement.headers(&f.app.view).rows;
    let row = rows.iter().find(|r| r.id == t).expect("its header");
    assert!(row.fx.missing && row.fx.lit, "{:?}", row.fx);
    assert_eq!(
        row.fx_tip.as_deref(),
        Some("1 insert  -  1 device is not installed: Not Here"),
        "the mixer strip's words"
    );
}
