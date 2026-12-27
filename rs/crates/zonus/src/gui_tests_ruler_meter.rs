//! The meter on the ruler driven as the app is: a bar's double click opens its meter menu and a
//! signature chosen there starts at that bar; a plain click on the painted signature types it --
//! "7/8" sets it, the playhead stays where it was.

use super::*;
use zonus_model::timeline::TimeSignature;

#[test]
fn a_bars_double_click_sets_its_meter_and_a_click_on_its_signature_types_it() {
    let mut f = Fixture::new();
    let ruler = f.app.views[0].1.arrangement.as_ref().unwrap().ruler;
    let r = f.h.ui.rect(ruler).unwrap();
    let ppb = f.app.view.pixels_per_beat() as f32;
    // Bar 3 starts at beat 8.
    let bar3 = r.x + 8.0 * ppb - f.app.arrangement.scroll_x as f32;
    let meter_at = |f: &Fixture, bar: i32| {
        let m = f.app.session.project.meter_map();
        m.meter_at(m.bar_start_beat(bar))
    };
    f.h.double_click(zonus_ui::Point::new(bar3 + ppb, r.y + 5.0));
    f.deliver();
    assert_eq!(f.app.ruler_menu_bar, Some(2), "bar 3's menu");
    f.h.click_on(Role::MenuItemCheckBox, Some("3/4"));
    f.deliver();
    let three = TimeSignature {
        numerator: 3,
        denominator: 4,
    };
    assert_eq!(meter_at(&f, 2), three);
    assert_eq!(meter_at(&f, 1).numerator, 4, "the bars before keep theirs");

    // Its signature is painted now; a click on it types it.
    let playhead = f.app.audio.transport().position();
    f.h.click(zonus_ui::Point::new(bar3 + 10.0, r.y + r.h - 8.0));
    f.deliver();
    assert!(
        matches!(f.app.naming, Some(crate::gui::clips::NameTarget::Meter(2))),
        "the field over bar 3's signature"
    );
    assert_eq!(
        f.app.audio.transport().position(),
        playhead,
        "the playhead stays"
    );
    f.h.key(zonus_ui::NamedKey::Backspace);
    f.h.key(zonus_ui::NamedKey::Backspace);
    f.h.key(zonus_ui::NamedKey::Backspace);
    f.h.type_text("7/8");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let seven = TimeSignature {
        numerator: 7,
        denominator: 8,
    };
    assert_eq!(meter_at(&f, 2), seven, "typed");
}
