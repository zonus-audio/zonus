//! An FX block's D badge, clicked where it is drawn (C++ `FxChainPanel`'s Dry toggle): the block's
//! `dryMute` flips in one undo step, and the engine then leaves the block's dry out of what it
//! plays. Run with the device library (only a running built-in draws badges).

use super::rig::*;
use super::*;
use zonus_app_core::dock_layout::FX;
use zonus_app_core::fx_graph_layout::badges;
use zonus_model::schema::key;

#[test]
fn the_d_badge_clicked_mutes_the_blocks_dry_in_the_graph_and_in_what_is_played() {
    let Some(bundle) = super::fx::device_bundle() else {
        println!("SKIPPED: no device bundle, so no running device to draw a badge");
        return;
    };
    let dir = scratch("fx-dry");
    let mut f = Fixture::new();
    f.app
        .audio
        .use_device_bundle(&bundle)
        .expect("the bundle opens");
    let track = import_dc(&mut f, &dir, 0.5, 1.0);
    let blocks = 40;

    // Without a device the clip plays as it is: the reference.
    let reference = play_capture(&mut f, blocks, 0);
    let ref_peak = peak(&reference);

    // One block at mix 0: nothing of its wet, all of its dry.
    let device = f.app.session.project.add_effect(track, "eq");
    assert!(!device.is_nil(), "the eq was added");
    f.app.session.project.set_effect_mix(device, 0.0);
    f.app.adopt_engine().unwrap();
    f.app.view.select_track(Some(track));
    if !f.app.model.layout.is_shown(FX) {
        f.command(commands::SHOW_FX_PANEL);
    }
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    for _ in 0..3 {
        f.deliver();
    }
    let dry_passes = play_capture(&mut f, blocks, 0);
    let worst = reference
        .iter()
        .zip(&dry_passes)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    println!(
        "mix 0, D off: output peak {} against the clip alone {ref_peak}, worst difference {worst:e}",
        peak(&dry_passes)
    );
    assert!(ref_peak > 0.1, "the reference is audible: {ref_peak}");
    assert!(
        reference.len() == dry_passes.len() && worst < 1e-6,
        "the block's output is its input when only the dry is heard: worst {worst:e} over {} samples",
        dry_passes.len()
    );

    // The D badge, where it is drawn.
    let graph = f.app.views[0].1.fx.as_ref().expect("the FX panel").graph();
    let o = f.h.ui.rect(graph).expect("the graph is laid out");
    let index = f.app.session.project.fx_roles_of(track).devices[0];
    let scene = f.app.fx.panel.scene(&f.app.session.project);
    let block = scene
        .graph
        .blocks
        .iter()
        .find(|b| b.device == index)
        .expect("the block is drawn");
    assert!(block.missing.is_none(), "a running device, not a stand-in");
    let d = badges(block.bounds).dry;
    // Where the real-app tests will point: the probe's rectangle for this badge, which must be the
    // one the panel hit-tests (the window's own origin taken off).
    let win = f.app.main_window().unwrap();
    f.h.ui
        .set_window_position(win, Some(zonus_ui::Point::new(30.0, 50.0)));
    let probe = f.app.probe_scene(&f.h.ui);
    let id = zonus_box::uuid_to_string(block.device);
    let entry = (probe.get("fx").get("blocks").as_array().unwrap().iter())
        .find(|b| b.get("device").as_str() == Some(&id))
        .expect("the probe lists the block");
    let r: Vec<f32> = (entry.get("dry").as_array().unwrap().iter())
        .map(|v| v.to_double() as f32)
        .collect();
    let at = f.h.ui.window_position(win).unwrap_or_default();
    let (px, py) = (r[0] - at.x + r[2] / 2.0, r[1] - at.y + r[3] / 2.0);
    // The probe's rectangle is the badge the panel hit-tests, to the pixel; its centre is inside.
    let panel = [o.x + d.x as f32, o.y + d.y as f32, d.w as f32, d.h as f32];
    let probe_rect = [r[0] - at.x, r[1] - at.y, r[2], r[3]];
    println!("D badge: probe rect {probe_rect:?}, panel rect {panel:?}, click ({px}, {py})");
    assert!(
        probe_rect
            .iter()
            .zip(&panel)
            .all(|(a, b)| (a - b).abs() < 1e-3),
        "the probe's rectangle is the panel's badge: {probe_rect:?} against {panel:?}"
    );
    assert!(
        px > panel[0] && px < panel[0] + panel[2] && py > panel[1] && py < panel[1] + panel[3],
        "the click ({px}, {py}) lands inside the badge {panel:?}"
    );
    let flag = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(device)
            .unwrap()
            .get(key::DRY_MUTE)
            .to_bool()
    };
    assert!(!flag(&f), "dry is heard to begin with");
    let depth = f.app.session.project.graph().history_mark().depth;
    f.h.click(zonus_ui::Point::new(px, py));
    f.deliver();
    assert!(flag(&f), "the D badge sets the block's dryMute");
    assert_eq!(
        f.app.session.project.graph().history_mark().depth,
        depth + 1,
        "one undo step"
    );
    let muted = play_capture(&mut f, blocks, 0);
    println!("mix 0, D on: output peak {}", peak(&muted));
    assert!(
        peak(&muted) < 1e-6,
        "the dry muted at mix 0 leaves silence, peak {}",
        peak(&muted)
    );

    // And back: the same badge, then one undo.
    f.h.click(zonus_ui::Point::new(px, py));
    f.deliver();
    assert!(!flag(&f), "the badge again lets the dry through");
    let back = play_capture(&mut f, blocks, 0);
    println!("D off again: output peak {}", peak(&back));
    assert!((peak(&back) - ref_peak).abs() < 1e-6, "the dry is back");
    f.command(commands::UNDO);
    assert!(flag(&f), "undo takes the second click back");
    let _ = std::fs::remove_dir_all(dir);
}
