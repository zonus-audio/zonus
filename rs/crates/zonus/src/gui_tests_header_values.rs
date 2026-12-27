//! The header's pan and dB numbers typed in place, and the header column resized at its edge.

use super::headers::{slot_rect, tall_first_track};
use super::*;
use crate::gui::clips::NameTarget;
use zonus_app_core::header_width as hw;
use zonus_app_core::strip_math::gain_db_label;
use zonus_app_core::track_slots::Slot;
use zonus_box::Uuid;
use zonus_model::schema::key;

/// Two tracks, "A" at -6 dB and "B", both tall; their headers' origin in the window.
fn two_tracks() -> (Fixture, Uuid, Uuid, zonus_ui::Point) {
    let mut f = Fixture::new();
    let p = &mut f.app.session.project;
    for t in p.tracks() {
        if p.track_name(t) != "Master" {
            p.remove_track(t);
        }
    }
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    p.set_track_gain(a, 0.4771);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap().origin();
    (f, a, b, o)
}

fn centre(f: &Fixture, o: zonus_ui::Point, track: Uuid, slot: Slot) -> zonus_ui::Point {
    let r = slot_rect(f, track, slot);
    zonus_ui::Point::new(
        o.x + (r.x + r.w / 2) as f32,
        o.y + (r.y + r.h / 2 + 3) as f32,
    )
}

fn click(f: &mut Fixture, at: zonus_ui::Point) {
    f.h.advance(std::time::Duration::from_millis(600));
    f.h.click(at);
    f.deliver();
}

fn typed(f: &mut Fixture, text: &str, end: zonus_ui::NamedKey) {
    f.h.type_text(text);
    f.h.key(end);
    f.deliver();
}

fn db(f: &Fixture, t: Uuid) -> String {
    gain_db_label(f.app.session.project.track_gain(t))
}

#[test]
fn a_click_on_a_number_types_the_volume_and_the_pan_each_one_undo_step() {
    let (mut f, a, _, o) = two_tracks();
    let at = centre(&f, o, a, Slot::GainValue);
    click(&mut f, at);
    assert_eq!(
        f.app.naming,
        Some(NameTarget::TrackValue(a, Slot::GainValue))
    );
    typed(&mut f, "-12,5", zonus_ui::NamedKey::Enter);
    assert_eq!(db(&f, a), "-12.5", "a comma is a decimal point");
    f.command(commands::UNDO);
    f.deliver();
    assert!(
        (f.app.session.project.track_gain(a) - 0.4771).abs() < 1e-6,
        "one step"
    );

    let at = centre(&f, o, a, Slot::PanValue);
    click(&mut f, at);
    typed(&mut f, "L25", zonus_ui::NamedKey::Enter);
    assert!((f.app.session.project.track_pan(a) + 0.25).abs() < 1e-6);
    // Escape and what is no number change nothing.
    for (text, end) in [
        ("R70", zonus_ui::NamedKey::Escape),
        ("loud", zonus_ui::NamedKey::Enter),
    ] {
        click(&mut f, at);
        typed(&mut f, text, end);
        assert!(
            (f.app.session.project.track_pan(a) + 0.25).abs() < 1e-6,
            "{text}"
        );
        assert_eq!(f.app.naming, None);
    }
}

#[test]
fn tab_walks_the_same_number_down_the_tracks_and_leaves_an_untouched_one_as_it_was() {
    let (mut f, a, b, o) = two_tracks();
    let at = centre(&f, o, a, Slot::GainValue);
    let before = f.app.session.project.graph().history_mark();
    click(&mut f, at);
    f.h.key(zonus_ui::NamedKey::Tab);
    f.deliver();
    assert_eq!(
        f.app.session.project.graph().history_mark(),
        before,
        "the rounded number was not written over the gain"
    );
    assert_eq!(
        f.app.naming,
        Some(NameTarget::TrackValue(b, Slot::GainValue))
    );
    typed(&mut f, "-3", zonus_ui::NamedKey::Enter);
    assert_eq!(db(&f, b), "-3.0");
}

#[test]
fn a_number_dragged_or_played_by_an_envelope_opens_no_field() {
    let (mut f, a, _, o) = two_tracks();
    let at = centre(&f, o, a, Slot::GainValue);
    f.h.press(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    let away = zonus_ui::Point::new(at.x + 12.0, at.y);
    f.h.move_to(away);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, away);
    f.deliver();
    assert_eq!(f.app.naming, None, "a drag is no click");

    let p = &mut f.app.session.project;
    let lane = p.add_automation_lane(a, key::GAIN);
    p.set_automation_points(
        lane,
        vec![zonus_model::automation_curve::AutomationPoint::new(0, 1.0)],
    );
    assert!(p.is_automation_reading_now(a, key::GAIN));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    click(&mut f, at);
    assert_eq!(f.app.naming, None, "the envelope plays it");
}

#[test]
fn the_right_click_types_the_pan_where_the_column_is_too_narrow_for_its_number() {
    let (mut f, a, _, o) = two_tracks();
    f.app.model.settings.track_header_width = hw::MIN;
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let number = f.app.arrangement.headers(&f.app.view).rows[0]
        .slots
        .get(Slot::PanValue);
    assert!(number.is_empty(), "no number at {}", hw::MIN);
    let at = centre(&f, o, a, Slot::Pan);
    f.h.right_click(at);
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    assert_eq!(
        f.app.header_menu_target,
        Some(crate::gui::header_menus::HeaderMenuTarget::Track(a))
    );
    f.with(|a, h| a.header_menu(h.ui(), zonus_app_core::header_menu::SET_PAN));
    f.deliver();
    assert_eq!(
        f.app.naming,
        Some(NameTarget::TrackValue(a, Slot::PanValue))
    );
    typed(&mut f, "R30", zonus_ui::NamedKey::Enter);
    assert!((f.app.session.project.track_pan(a) - 0.3).abs() < 1e-6);
}

#[test]
fn the_columns_edge_resizes_every_header_between_its_limits_and_the_width_is_kept() {
    let dir = std::env::temp_dir().join(format!("zonus-gui-headerwidth-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (mut f, a, b, _) = two_tracks();
    f.app.model.dir = Some(dir.clone());
    let history = f.app.session.project.graph().history_mark();
    let kept = || {
        zonus_app_core::ui_settings::UiSettings::load(&dir)
            .0
            .track_header_width
    };
    let (headers, lanes, corner, grip) = {
        let p = f.app.views[0].1.arrangement.as_ref().unwrap();
        (p.headers, p.lanes, p.corner, p.column_grip)
    };
    let width = |f: &Fixture, id| f.h.ui.rect(id).unwrap().w;
    assert_eq!(width(&f, headers), hw::DEFAULT as f32);
    let (name, fader) = (
        slot_rect(&f, a, Slot::Name).w,
        slot_rect(&f, a, Slot::Fader).w,
    );
    let lanes_w = width(&f, lanes);

    // Pressed at the ruler's corner: the grip runs the panel's whole height.
    let c = f.h.ui.rect(corner).unwrap();
    let panel = f.h.ui.rect(grip).unwrap();
    assert!(panel.y == c.y && panel.h > c.h * 3.0);
    let from = zonus_ui::Point::new(c.x + c.w - 3.0, c.y + 4.0);
    let drag = |f: &mut Fixture, from: zonus_ui::Point, dx: f32| {
        f.h.advance(std::time::Duration::from_millis(600));
        f.h.press(zonus_ui::PointerButton::Primary, from);
        f.deliver();
        let to = zonus_ui::Point::new(from.x + dx, from.y + 60.0);
        f.h.move_to(to);
        f.deliver();
        f.h.release(zonus_ui::PointerButton::Primary, to);
        f.deliver();
        f.deliver();
    };
    drag(&mut f, from, 50.0);
    for id in [headers, corner] {
        assert_eq!(width(&f, id), (hw::DEFAULT + 50) as f32);
    }
    assert_eq!(width(&f, lanes), lanes_w - 50.0, "the lanes give it");
    assert_eq!(f.app.arrangement.width, f64::from(lanes_w - 50.0));
    for t in [a, b] {
        assert_eq!(slot_rect(&f, t, Slot::Name).w, name + 50);
        assert_eq!(slot_rect(&f, t, Slot::Fader).w, fader + 50);
    }
    assert_eq!(kept(), hw::DEFAULT + 50);

    let edge = |f: &Fixture| {
        let r = f.h.ui.rect(corner).unwrap();
        r.x + r.w - 3.0
    };
    for (dx, want) in [(900.0, hw::MAX), (-900.0, hw::MIN)] {
        let at = zonus_ui::Point::new(edge(&f), from.y);
        drag(&mut f, at, dx);
        assert_eq!(width(&f, headers), want as f32);
        assert_eq!(kept(), want);
    }
    let at = zonus_ui::Point::new(edge(&f), from.y);
    f.h.advance(std::time::Duration::from_millis(600));
    f.h.double_click(at);
    f.deliver();
    // Laid out on the next frame.
    f.deliver();
    assert_eq!(width(&f, headers), hw::DEFAULT as f32, "a double click");
    assert_eq!(kept(), hw::DEFAULT);
    assert_eq!(
        f.app.session.project.graph().history_mark(),
        history,
        "no undo step"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// `ZONUS_HEADER_SNAPSHOT=<prefix>` renders the window at the three widths.
#[test]
fn the_headers_are_drawn_at_each_width() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "headerwidths") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let t = tall_first_track(&mut f);
    f.app.session.project.set_track_pan(t, -0.25);
    f.app.session.project.set_track_gain(t, 0.4771);
    let main = f.app.main_window().unwrap();
    for w in [hw::MIN, hw::DEFAULT, hw::MAX] {
        f.app.model.settings.track_header_width = w;
        f.with(|a, h| {
            a.refresh_arrangement(h.ui());
            if let Some(p) = a.main_arrangement() {
                p.set_header_width(h.ui(), w as f32);
            }
        });
        for _ in 0..3 {
            f.deliver();
        }
        snapshot_window_into(&mut f, main, "ZONUS_HEADER_SNAPSHOT", &format!("-{w}"));
        let row = &f.app.arrangement.headers(&f.app.view).rows[0];
        let fader = row.slots.get(Slot::Fader);
        assert!(fader.w >= 40 && fader.right() <= w, "at {w}: {fader:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
