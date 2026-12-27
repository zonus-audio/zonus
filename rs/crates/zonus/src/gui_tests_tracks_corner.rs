//! The corner above the header column, driven as the app is: a right-click opens the layout
//! menu, a new layout's name is typed over the caption, and the hidden-tracks control peeks.

use super::*;
use zonus_app_core::track_layout_menu as tlm;
use zonus_app_core::tracks_corner::BASE;
use zonus_model::track_layouts::Scope;

#[test]
fn a_layout_is_saved_by_name_in_the_corner_and_hidden_tracks_are_peeked_at() {
    let mut f = Fixture::new();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let corner = f.app.views[0].1.arrangement.as_ref().unwrap().corner;
    let r = f.h.ui.rect(corner).unwrap();
    // A right-click there opens the layout menu.
    f.h.right_click(zonus_ui::Point::new(r.x + 20.0, r.y + r.h / 2.0));
    f.deliver();
    assert!(
        f.h.access()
            .find(Role::MenuItem, Some("Save as new layout"))
            .is_some(),
        "the layout menu"
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    // Save as new: its name typed over the caption, the layout made and shown.
    f.with(|a, h| a.corner_menu(h.ui(), BASE + tlm::SAVE_NEW));
    assert!(
        matches!(
            f.app.naming,
            Some(crate::gui::clips::NameTarget::Layout { new: true })
        ),
        "{:?}",
        f.app.naming
    );
    f.h.type_text("Overdubs");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let p = &f.app.session.project;
    assert_eq!(p.active_track_layout_name(Scope::Arrangement), "Overdubs");
    // A track hidden: the corner counts it, and a click on the count shows it in place.
    // Not the master: it is never counted among the hidden.
    let t = (p.tracks().into_iter())
        .find(|t| p.caps(*t).is_some_and(|c| c.can_be_deleted()))
        .unwrap_or_else(|| {
            f.app
                .session
                .project
                .add_track("One", zonus_box::Uuid::nil())
        });
    f.app.session.project.set_tracks_hidden(
        &[t],
        zonus_model::project::TrackView::Arrangement,
        true,
    );
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.arrangement.lanes().len();
    f.h.advance(std::time::Duration::from_millis(600));
    f.h.click(zonus_ui::Point::new(r.x + r.w - 30.0, r.y + r.h / 2.0));
    f.deliver();
    assert!(
        f.app
            .view
            .is_showing_hidden(zonus_app_core::view_state::View::Arrangement),
        "peeking"
    );
    assert_eq!(
        f.app.arrangement.lanes().len(),
        lanes + 1,
        "the hidden track shown in place"
    );
}

#[test]
fn show_hidden_tracks_is_kept_in_ui_json_and_comes_back_at_the_next_start() {
    use zonus_app_core::mixer_menu::SHOW_HIDDEN;
    use zonus_app_core::shell_model::ShellModel;
    use zonus_app_core::ui_settings::UiSettings;
    use zonus_app_core::view_state::View;
    let dir = std::env::temp_dir().join(format!("zonus-hidden-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Another program's key, there before: kept.
    std::fs::write(dir.join("ui.json"), r#"{"exportTailSeconds": 7.5}"#).unwrap();
    let mut f = Fixture::with_model(ShellModel::load(Some(&dir)));
    f.app.model.dir = Some(dir.clone());
    // A hidden track, so the corner has something to peek at.
    let t = f
        .app
        .session
        .project
        .add_track("One", zonus_box::Uuid::nil());
    f.app.session.project.set_tracks_hidden(
        &[t],
        zonus_model::project::TrackView::Arrangement,
        true,
    );
    // The arrangement's from the tracks corner, the mixer's from its menu.
    f.with(|a, h| a.corner_peek(h.ui()));
    let (on_disk, read) = UiSettings::load(&dir);
    assert!(read);
    println!(
        "after the corner: arrangement {} mixer {}",
        on_disk.show_hidden_arrangement, on_disk.show_hidden_mixer
    );
    assert!(on_disk.show_hidden_arrangement && !on_disk.show_hidden_mixer);
    f.app.mixer_menu_track = Some(None); // the mixer's menu, opened between the strips
    f.with(|a, h| a.mixer_menu_choice(h.ui(), SHOW_HIDDEN));
    let (on_disk, _) = UiSettings::load(&dir);
    assert!(on_disk.show_hidden_arrangement && on_disk.show_hidden_mixer);
    assert_eq!(
        on_disk.export_tail_seconds, 7.5,
        "another program's key left alone"
    );

    // The next start opens both as they were left.
    let next = Fixture::with_model(ShellModel::load(Some(&dir)));
    let shown = |v: View| next.app.view.is_showing_hidden(v);
    println!(
        "next start: arrangement {} mixer {}",
        shown(View::Arrangement),
        shown(View::Mixer)
    );
    assert!(shown(View::Arrangement) && shown(View::Mixer));
    let _ = std::fs::remove_dir_all(&dir);
}
