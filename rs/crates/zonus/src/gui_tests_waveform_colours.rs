//! The waveform colours editor driven as the app is: opened for a track where its menu was, its
//! hue bar dragged and its brightness pressed, each written to the track at once, and gone from
//! the app's list once it closes.

use super::*;
use zonus_app_core::waveform_colours::ColoursTarget;
use zonus_box::Uuid;
use zonus_model::project::HueBrightness;
use zonus_ui::Point;

#[test]
fn the_track_editor_drags_its_hues_sets_its_brightness_and_closes() {
    let mut f = Fixture::new();
    let track = f.app.session.project.add_track("Bass", Uuid::nil());
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.main_arrangement().unwrap().lanes;
    let r = f.h.ui.rect(lanes).unwrap();
    f.app.menu_anchor = Some((lanes, zonus_ui::Rect::new(r.x + 20.0, r.y + 20.0, 1.0, 1.0)));
    f.with(|a, h| a.open_waveform_colours(h.ui(), ColoursTarget::Tracks(vec![track])));
    f.h.frame();
    let popup = f
        .app
        .colours_editors
        .first()
        .map(|(p, _)| *p)
        .expect("an editor open");
    let p = f.h.ui.rect(popup).unwrap();
    // The swap button draws its arrows: a font may lack the glyph, so it is an icon.
    let swap = f.app.views[0].1.icon(&mut f.h.ui, "svg:arrow-left-right");
    assert!(swap.is_some(), "the swap icon is bundled");
    assert_eq!(p.w, 330.0);

    // The hue bar: under the range rows and the hues list; its low end (0°) dragged to the middle.
    let bar_y = p.y + 8.0 + 20.0 + (22.0 + 2.0 + 34.0 + 6.0) + 22.0 + 2.0 + 4.0 + 7.0;
    let (bar_x, bar_w) = (p.x + 16.0, 330.0 - 16.0 - 26.0 - 4.0 - 16.0);
    f.h.drag(
        Point::new(bar_x, bar_y),
        Point::new(bar_x + bar_w / 2.0, bar_y),
        4,
    );
    f.deliver();
    let hues = f
        .app
        .session
        .project
        .track_colour_hues(track)
        .expect("its own hues");
    assert!(
        (hues.low_hue - 180.0).abs() < 2.0,
        "dragged to {}",
        hues.low_hue
    );
    assert_eq!(hues.high_hue, 270.0, "the other end stays");

    // Rising, the right half of the last row.
    let row_y = bar_y - 7.0 - 4.0 + 34.0 + 4.0 + 11.0;
    f.h.click(Point::new(p.x + 330.0 * 0.75, row_y));
    f.deliver();
    let hues = f.app.session.project.track_colour_hues(track).unwrap();
    assert_eq!(hues.brightness, HueBrightness::Rising);

    // The range strip: the pointer over it resizes sideways (C++ `LeftRightResizeCursor`).
    let range_y = p.y + 8.0 + 20.0 + 22.0 + 2.0 + 8.0 + 6.0;
    let (range_x, range_w) = (p.x + 16.0, 330.0 - 16.0 - 16.0);
    f.h.move_to(Point::new(range_x + 2.0, range_y));
    f.deliver();
    assert_eq!(
        f.h.ui.cursor(f.h.window),
        zonus_ui::CursorIcon::EwResize,
        "a handle's cursor over the strip"
    );
    // Its low edge, the nearer one to the strip's start, dragged a quarter of the way up.
    let before = f.app.session.project.track_colour_range(track);
    f.h.drag(
        Point::new(range_x + 1.0, range_y),
        Point::new(range_x + range_w / 4.0, range_y),
        4,
    );
    f.deliver();
    let after = f.app.session.project.track_colour_range(track);
    assert!(
        after.lo_hz > before.lo_hz && after.hi_hz == before.hi_hz,
        "the low edge moved up, the high one stayed: {before:?} -> {after:?}"
    );
    // A double click on the strip puts back Full.
    f.h.double_click(Point::new(range_x + range_w / 2.0, range_y));
    f.deliver();
    let full = zonus_model::project::colour_range_presets()[0].1;
    assert_eq!(
        f.app.session.project.track_colour_range(track),
        full,
        "a double click: Full again"
    );

    // Escape closes it; the app lets it go.
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    assert!(f.app.colours_editors.is_empty(), "closed");
}

/// The editor shown inside the popup the app opened, its press on the button named `name`.
fn press_in_editor(f: &mut Fixture, name: &str) {
    f.h.frame();
    f.h.click_on(Role::Button, Some(name));
    f.deliver();
}

/// A clip's editor (C++ `launchWaveformColoursCallout` from the clip's menu): opened by the clip
/// menu's Waveform Colours..., it writes the clip's own colours and leaves the project's; its
/// Project... opens the project's editor.
#[test]
fn a_clips_editor_from_its_menu_writes_the_clips_own_colours() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "clipcolours") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.main_arrangement().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let c = (scene.clips.iter())
        .find(|c| c.w > 60.0 && c.x >= 0.0)
        .unwrap()
        .clone();
    let body = Point::new(o.x + c.x + c.w / 2.0, o.y + c.y + c.h * 0.85);
    f.h.press(zonus_ui::PointerButton::Secondary, body);
    f.h.release(zonus_ui::PointerButton::Secondary, body);
    f.deliver();
    assert!(f.app.menu_hit.is_some(), "the clip's menu is open");
    f.with(|a, h| a.lane_menu(h.ui(), zonus_app_core::clip_waveform_menu::COLOURS_EDIT));
    assert!(
        matches!(f.app.colours_editors.first(), Some((_, ColoursTarget::Clips(v))) if v == &[c.id]),
        "the clip's editor"
    );
    let project_before = f.app.session.project.view_colour_hues();
    assert_eq!(
        f.app.session.project.clip_colour_hues(c.id),
        None,
        "none of its own yet"
    );
    press_in_editor(&mut f, "Rising");
    let own = f
        .app
        .session
        .project
        .clip_colour_hues(c.id)
        .expect("its own hues now");
    assert_eq!(own.brightness, HueBrightness::Rising);
    assert_eq!(
        f.app.session.project.view_colour_hues(),
        project_before,
        "the project's colours untouched"
    );

    press_in_editor(&mut f, "Project...");
    assert!(
        f.app
            .colours_editors
            .iter()
            .any(|(_, t)| *t == ColoursTarget::Project),
        "Project... opened the project's editor"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The project's editor (C++ `launchProjectColoursCallout`): View > Waveform Colours... opens it at
/// the top of the lanes, without a range row or a Project... button, and it writes the project's
/// colours -- a view property, no undo step.
#[test]
fn the_projects_editor_from_the_view_menu_writes_the_projects_colours() {
    let mut f = Fixture::new();
    f.app.session.project.add_track("Bass", Uuid::nil());
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.command(commands::WAVEFORM_COLOURS);
    assert!(
        matches!(
            f.app.colours_editors.first(),
            Some((_, ColoursTarget::Project))
        ),
        "the project's editor"
    );
    f.h.frame();
    assert!(
        f.h.access()
            .find(Role::Button, Some("Project..."))
            .is_none(),
        "it is the project's: no Project... in it"
    );
    let depth = f.app.session.project.graph().history_mark().depth;
    press_in_editor(&mut f, "Rising");
    assert_eq!(
        f.app.session.project.view_colour_hues().brightness,
        HueBrightness::Rising
    );
    assert_eq!(
        f.app.session.project.graph().history_mark().depth,
        depth,
        "a view property: no undo step"
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    assert!(f.app.colours_editors.is_empty(), "closed");
}
