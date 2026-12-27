//! The user's command sections in the context menus, driven as the app is: a clip's menu and the
//! mixer's own end with "Commands" and the commands configured there, which run as from the menu
//! bar; an unconfigured menu has none.

use super::*;
use zonus_app_core::command_surfaces::CommandItem;

#[test]
fn a_clip_menu_and_the_mixer_menu_run_the_users_commands() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "sections") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let snap = f
        .app
        .model
        .command_name(commands::TOGGLE_SNAP, &f.app.ctx)
        .unwrap()
        .0;
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let c = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view)
        .clips
        .into_iter()
        .find(|c| c.w > 60.0)
        .expect("a clip on screen");
    let clip_at = zonus_ui::Point::new(o.x + c.x + 20.0, o.y + c.y + c.h * 0.6);

    // Unconfigured: no section.
    f.h.right_click(clip_at);
    f.deliver();
    assert!(
        f.h.access()
            .find(Role::MenuItem, Some("Split at Playhead"))
            .is_some()
    );
    assert!(
        f.h.access()
            .find(Role::MenuItem, Some(snap.as_str()))
            .is_none()
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();

    // Configured: the clip's section runs the command.
    let item = CommandItem::Command(commands::TOGGLE_SNAP.0 as i32);
    f.app.model.context_menus.clip = vec![item.clone()];
    f.app.model.context_menus.mixer = vec![item];
    let before = f.app.view.is_snap_enabled();
    f.h.right_click(clip_at);
    f.deliver();
    f.h.click_on(Role::MenuItemCheckBox, Some(snap.as_str()));
    f.deliver();
    assert_eq!(
        f.app.view.is_snap_enabled(),
        !before,
        "the clip menu's command ran"
    );

    // The mixer's own menu, away from any strip.
    let Some(mixer) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        return;
    };
    let m = f.h.ui.rect(mixer).unwrap();
    f.h.right_click(zonus_ui::Point::new(m.x + m.w - 4.0, m.y + m.h / 2.0));
    f.deliver();
    assert_eq!(f.app.mixer_menu_track, Some(None), "the mixer's own menu");
    f.h.click_on(Role::MenuItemCheckBox, Some(snap.as_str()));
    f.deliver();
    assert_eq!(
        f.app.view.is_snap_enabled(),
        before,
        "the mixer menu's command ran"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_fade_corners_menu_draws_each_shapes_curve() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "fade-icons") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let c = (f.app.arrangement)
        .lanes_scene(&f.app.session.project, &f.app.view)
        .clips
        .into_iter()
        .find(|c| c.w > 60.0)
        .expect("a clip on screen");
    // The fade-in corner: its shapes, each with its curve (C++ `addFadeCurveItems`).
    f.h.right_click(zonus_ui::Point::new(o.x + c.x + 3.0, o.y + c.y + 5.0));
    f.deliver();
    assert!(
        f.h.access()
            .find(Role::MenuItemCheckBox, Some("S-Curve"))
            .is_some(),
        "the fade-in corner's shapes"
    );
    let main = f.app.main_window().unwrap();
    snapshot_window_into(&mut f, main, "ZONUS_FX_SNAPSHOT", "-fade-icons");
    let _ = std::fs::remove_dir_all(dir);
}
