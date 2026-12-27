//! Track templates driven as the app does it: Save Track as Template... and Insert Track from
//! Template.

use super::*;

/// Save Track as Template... on a folder track writes the folder and what is in it, the dialog
/// saying so; Insert Track from Template, from the menu under the last lane, puts it at the end,
/// selected, in one undo step, and the Track menu then lists it.
#[test]
fn a_folder_saved_as_a_template_is_inserted_at_the_end() {
    let dir = std::env::temp_dir().join(format!("zonus-gui-templates-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut f = Fixture::new();
    f.app.fx.templates.set_folder(dir.clone());
    let p = &mut f.app.session.project;
    let bus = p.add_track("Drums", zonus_box::Uuid::nil());
    let kick = p.add_track("Kick", zonus_box::Uuid::nil());
    p.set_track_parent(kick, bus);
    f.app.view.select_track(Some(bus));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let main = f.app.main_window().unwrap();

    f.command(commands::SAVE_TRACK_AS_TEMPLATE);
    f.deliver();
    let win = f
        .app
        .fx
        .templates
        .dialog_window()
        .expect("the dialog opened");
    f.h.set_window(win);
    f.h.frame();
    super::fx::snapshot_window_if_asked(&mut f, win, "-save-template");
    let texts: Vec<String> =
        f.h.access()
            .all(Role::Label)
            .into_iter()
            .filter_map(|n| n.node.value().map(str::to_string))
            .collect();
    assert!(
        texts
            .iter()
            .any(|t| t == "Saves Drums and the 1 track in it"),
        "it says what it saves: {texts:?}"
    );
    f.h.shortcut("Enter");
    f.deliver();
    f.h.set_window(main);
    f.deliver();
    let file = zonus_model::track_template::file_for(&dir, "Drums");
    assert!(file.is_file(), "written: {}", file.display());
    assert_eq!(f.app.model.template_names, vec!["Drums".to_string()]);

    let before = f.app.session.project.tracks().len();
    let depth = f.app.session.project.graph().history_mark().depth;
    f.command(CommandId(
        zonus_app_core::track_template_commands::TEMPLATE_END_BASE,
    ));
    f.deliver();
    let p = &f.app.session.project;
    let tracks = p.tracks();
    assert_eq!(tracks.len(), before + 2, "the folder and its track");
    let selected = f.app.view.selected_track().unwrap();
    assert_eq!(
        p.track_name(selected),
        "Drums",
        "the inserted folder is selected"
    );
    assert!(
        tracks.iter().position(|t| *t == selected) > tracks.iter().position(|t| *t == kick),
        "at the end"
    );
    assert_eq!(p.graph().history_mark().depth, depth + 1, "one undo step");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A right-click on a header that is one of several selected offers Save Tracks as Template...
/// (plural) and saves the selection, not just the clicked track (C++ `TrackHeaderColumn`'s item
/// 22); on a track outside the selection it is singular and selects that track.
#[test]
fn a_headers_template_item_saves_the_selection_it_is_part_of() {
    let dir = std::env::temp_dir().join(format!("zonus-gui-templates-sel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut f = Fixture::new();
    f.app.fx.templates.set_folder(dir.clone());
    let p = &mut f.app.session.project;
    let a = p.add_track("Gtr L", zonus_box::Uuid::nil());
    let b = p.add_track("Gtr R", zonus_box::Uuid::nil());
    let c = p.add_track("Bass", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(a));
    f.app.view.toggle_track_selection(b);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let main = f.app.main_window().unwrap();
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let lane_of = |f: &Fixture, t| {
        *f.app
            .arrangement
            .lanes()
            .iter()
            .find(|l| f.app.arrangement.rows.tracks[l.index].id == t)
            .unwrap()
    };
    let lane = lane_of(&f, b);
    f.h.right_click(zonus_ui::Point::new(
        o.x + 40.0,
        o.y + lane.top as f32 + 28.0,
    ));
    f.deliver();
    assert!(
        f.app.view.is_track_selected(a) && f.app.view.is_track_selected(b),
        "a right-click inside the selection keeps it"
    );
    f.h.click_on(Role::MenuItem, Some("Save Tracks as Template..."));
    f.deliver();
    let win = f
        .app
        .fx
        .templates
        .dialog_window()
        .expect("the dialog opened");
    f.h.set_window(win);
    f.h.frame();
    f.h.shortcut("Enter");
    f.deliver();
    f.h.set_window(main);
    f.deliver();
    assert!(
        f.app.view.is_track_selected(a) && f.app.view.is_track_selected(b),
        "the selection kept through the command"
    );
    let names = f.app.model.template_names.clone();
    assert_eq!(names.len(), 1, "one template: {names:?}");
    let file = zonus_model::track_template::file_for(&dir, &names[0]);
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    assert!(
        text.contains("Gtr L") && text.contains("Gtr R") && !text.contains("Bass"),
        "both selected tracks saved, the other not: {}",
        file.display()
    );

    // Outside the selection: singular, and the clicked track alone.
    let lane = lane_of(&f, c);
    f.h.right_click(zonus_ui::Point::new(
        o.x + 40.0,
        o.y + lane.top as f32 + 28.0,
    ));
    f.deliver();
    assert!(
        f.h.access()
            .all(Role::MenuItem)
            .iter()
            .any(|n| n.node.label() == Some("Save Track as Template...")),
        "singular on a track outside the selection"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
