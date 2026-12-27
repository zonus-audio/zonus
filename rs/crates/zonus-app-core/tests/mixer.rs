//! The mixer strip's arithmetic (the C++ `Tests_MixerStrip`, `Tests_SendLevel` and
//! `Tests_MixerSendLayout`): the read-outs, the fader law, the ballistics, one law for every send
//! control, and the send section's geometry.

use zonus_app_core::geometry::Rect;
use zonus_app_core::mixer_send_layout::*;
use zonus_app_core::send_level as sl;
use zonus_app_core::strip_math::*;
use zonus_app_core::typed_number::{double_value, int_value, round_to_int};
use zonus_app_core::ui_settings::UiSettings;

#[test]
fn read_outs_and_their_parsers() {
    assert_eq!(gain_db_label(1.0), "0.0");
    assert_eq!(gain_db_label(0.0), "-inf");
    assert_eq!(gain_db_label(0.5), "-6.0");
    assert_eq!(gain_db_label(2.0), "+6.0");
    assert_eq!(gain_db_label(0.999), "0.0", "no -0.0");
    assert_eq!(gain_db_label(1.4), "+2.9");
    assert_eq!(gain_db_label(fader_top_gain()), "+6.0");

    for (pan, label) in [
        (0.0, "C"),
        (-0.5, "L50"),
        (0.3, "R30"),
        (1.0, "R100"),
        (-1.0, "L100"),
        (0.004, "C"),
    ] {
        assert_eq!(pan_label(pan), label, "pan {pan}");
    }

    let close = |a: f32, b: f32, tol: f32| (a - b).abs() < tol;
    assert!(close(parse_db_to_gain("0.0").unwrap(), 1.0, 1e-3));
    assert!(close(
        parse_db_to_gain("+6.0").unwrap(),
        db_to_gain(6.0),
        1e-3
    ));
    assert!(close(
        parse_db_to_gain("-6").unwrap(),
        db_to_gain(-6.0),
        1e-3
    ));
    assert!(close(
        parse_db_to_gain("-3.0 dB").unwrap(),
        db_to_gain(-3.0),
        1e-3
    ));
    assert_eq!(parse_db_to_gain("-inf"), Some(0.0));
    assert_eq!(
        (parse_db_to_gain("abc"), parse_db_to_gain("")),
        (None, None)
    );
    for g in [0.25, 0.5, 1.0, fader_top_gain()] {
        let back = parse_db_to_gain(&gain_db_label(g)).unwrap();
        assert!(close(back, g, 0.02 * g + 1e-4), "{g} -> {back}");
    }

    assert_eq!(parse_pan_label("C"), Some(0.0));
    assert!(close(parse_pan_label("L50").unwrap(), -0.5, 1e-4));
    assert!(close(parse_pan_label("R30").unwrap(), 0.3, 1e-4));
    assert!(close(parse_pan_label("-50").unwrap(), -0.5, 1e-4));
    assert!(close(parse_pan_label("25").unwrap(), 0.25, 1e-4));
    assert_eq!(parse_pan_label("R200"), Some(1.0));
    assert_eq!(parse_pan_label("L"), None);
    // A decimal comma, and text that only holds a digit somewhere.
    assert_eq!(parse_db_to_gain("-6,5"), parse_db_to_gain("-6.5"));
    assert!(close(parse_pan_label("L12,5").unwrap(), -0.125, 1e-4));
    assert_eq!(
        (parse_db_to_gain("x5"), parse_pan_label("x5")),
        (None, None)
    );
    for pan in [-1.0, -0.5, 0.0, 0.3, 1.0] {
        assert!(close(parse_pan_label(&pan_label(pan)).unwrap(), pan, 1e-4));
    }

    assert_eq!(
        (width_label(0.0), width_label(1.0), width_label(2.0)),
        ("mono".into(), "100%".into(), "200%".into())
    );
    assert_eq!(parse_width_label("mono"), Some(0.0));
    assert_eq!(parse_width_label("150 %"), Some(1.5));
    assert_eq!(parse_width_label("900"), Some(2.0));
    assert_eq!(parse_width_label("wide"), None);

    assert_eq!(
        (lufs_label(-14.0), lufs_label(-100.0)),
        ("-14.0".into(), "-inf".into())
    );
}

#[test]
fn the_fader_law_and_the_ballistics() {
    assert!((db_to_gain(0.0) - 1.0).abs() < 1e-4);
    assert!((db_to_gain(6.0) - 1.99526).abs() < 1e-3);
    assert!(fader_mid_gain() > 0.0 && fader_mid_gain() < 1.0);
    let r = fader_range();
    assert!(
        (r.convert_from_0to1(0.5) - fader_mid_gain()).abs() < 1e-5,
        "the mid-gain sits at mid-travel"
    );
    assert_eq!(
        (r.convert_to_0to1(0.0), r.convert_to_0to1(99.0)),
        (0.0, 1.0)
    );

    assert_eq!(decay_bar(0.5, 0.8), 0.8);
    assert!((decay_bar(1.0, 0.0) - BAR_DECAY).abs() < 1e-6);
    assert_eq!(update_hold(0.5, 0.9), 0.9);
    assert!(update_hold(0.9, 0.0) > decay_bar(0.9, 0.0) && update_hold(0.9, 0.0) < 0.9);
    let (mut bar, mut hold) = (0.0, 0.0);
    for _ in 0..8 {
        bar = decay_bar(bar, 0.6);
        hold = update_hold(hold, 0.6);
    }
    assert_eq!((bar, hold), (0.6, 0.6), "a steady level holds still");
}

#[test]
fn one_law_for_every_send_control() {
    assert!((sl::max_gain() - fader_top_gain()).abs() < 1e-6);
    assert!(
        sl::clamp_gain(db_to_gain(6.0)) > 1.4,
        "+6 dB survives the clamp"
    );
    let unity = sl::to_proportion(1.0);
    assert!((unity - fader_range().convert_to_0to1(1.0)).abs() < 1e-5);
    assert!(unity > 0.6 && unity < 0.85, "{unity}");

    assert_eq!(sl::to_proportion(0.0), 0.0);
    assert!((sl::to_proportion(sl::max_gain()) - 1.0).abs() < 1e-6);
    assert!((sl::to_proportion(5.0) - 1.0).abs() < 1e-6);
    for db in [-40.0, -12.0, -6.0, 0.0, 3.0, 6.0] {
        let g = db_to_gain(db);
        let back = sl::from_proportion(sl::to_proportion(g));
        assert!((back - g).abs() < 1e-4, "{db} dB: {g} -> {back}");
    }

    assert!((sl::dragged(0.5, 0, 120) - 0.5).abs() < 1e-5);
    assert!(sl::dragged(1.0, 10, 120) > 1.0 && sl::dragged(1.0, -10, 120) < 1.0);
    assert_eq!(sl::dragged(0.2, -1000, 120), 0.0);
    assert!((sl::dragged(0.2, 1000, 120) - sl::max_gain()).abs() < 1e-5);
    assert!((sl::dragged(0.0, 120, 120) - sl::max_gain()).abs() < 1e-4);
    assert!(
        sl::dragged(db_to_gain(6.0), -1, 120) > 1.4,
        "moves from +6 dB, no snap to 1.4"
    );
}

#[test]
fn the_send_sections_geometry() {
    assert_eq!(content_at(0, 2, 1), Content::Send(0));
    assert_eq!(content_at(1, 2, 1), Content::Empty);
    assert_eq!(content_at(1, 2, 2), Content::Send(1));
    assert_eq!(content_at(1, 2, 5), Content::More(4));
    assert_eq!(content_at(0, 2, 5), Content::Send(0));
    assert_eq!(content_at(0, 1, 3), Content::More(3));
    assert_eq!(
        (content_at(-1, 2, 1), content_at(2, 2, 1)),
        (Content::Empty, Content::Empty)
    );

    assert_eq!(section_height(0), 0);
    assert_eq!(section_height(2), GAP_ABOVE + 2 * SLOT_HEIGHT);
    assert_eq!(section_height(99), section_height(MAX_SLOTS));

    let area = Rect::new(0, 100, 96, section_height(3));
    let slots = layout_slots(area, 3);
    assert_eq!(slots.len(), 3);
    assert!(slots[0].y >= area.y + GAP_ABOVE);
    assert!(slots[2].bottom() <= area.bottom());
    assert_eq!(slots[1].y - slots[0].y, SLOT_HEIGHT);
    assert_eq!(
        layout_slots(Rect::new(0, 0, 96, GAP_ABOVE + SLOT_HEIGHT + 5), 3).len(),
        1
    );
    assert!(layout_slots(Rect::new(0, 0, 96, SLOT_HEIGHT), 3).is_empty());

    let slot = Rect::new(10, 20, 94, 16);
    let plain = parts_of(slot, 0);
    assert!(plain.tag.is_empty());
    assert_eq!((plain.edge.x, plain.edge.w), (slot.x, EDGE_W));
    assert!(!plain.db.is_empty() && plain.db.right() <= slot.right());
    assert!(plain.name.right() <= plain.db.x);
    assert!(plain.bar.bottom() <= slot.bottom() && plain.bar.h == BAR_H);
    assert!(plain.name.bottom() <= plain.bar.y);
    let tagged = parts_of(slot, tag_width_for(3));
    assert!(!tagged.tag.is_empty() && tagged.name.x > tagged.tag.right());
    assert!(
        parts_of(slot.with_width(MIN_WIDTH_FOR_DB - 1), 0)
            .db
            .is_empty()
    );
    assert_eq!(
        (bar_fill(&plain.bar, 0.0), bar_fill(&plain.bar, 1.0)),
        (0, plain.bar.w)
    );
    assert_eq!(bar_fill(&plain.bar, 2.0), plain.bar.w);

    // The settings that drive it.
    let fresh = UiSettings::default();
    assert!(fresh.mixer_show_sends && fresh.mixer_send_slots == DEFAULT_SLOTS);
    let zonus_box::Value::Object(o) = fresh.to_value() else {
        panic!("ui.json is an object")
    };
    let v: zonus_box::Value = (*o).clone().with("mixerSendSlots", 99).into();
    let mut c = UiSettings::default();
    c.from_value(&v);
    assert_eq!(c.mixer_send_slots, MAX_SLOTS);
}

#[test]
fn typed_numbers_and_rectangles() {
    assert_eq!(
        (
            int_value("42abc"),
            int_value("-7"),
            int_value("--3"),
            int_value("x")
        ),
        (42, -7, 0, 0)
    );
    assert_eq!(
        (
            double_value(" +2.5 dB"),
            double_value("-.5"),
            double_value("1e3x"),
            double_value("e5")
        ),
        (2.5, -0.5, 1000.0, 0.0)
    );
    assert_eq!(double_value("3e"), 3.0);
    assert_eq!(
        (round_to_int(2.5), round_to_int(3.5), round_to_int(-2.5)),
        (2, 4, -2),
        "ties to even"
    );

    let mut r = Rect::new(0, 0, 100, 50);
    assert_eq!(
        r.cut_top(80),
        Rect::new(0, 0, 100, 50),
        "never more than there is"
    );
    assert_eq!(r, Rect::new(0, 50, 100, 0));
    let mut r = Rect::new(0, 0, 100, 50);
    assert_eq!(r.cut_right(30), Rect::new(70, 0, 30, 50));
    assert_eq!(r.cut_left(10), Rect::new(0, 0, 10, 50));
    assert_eq!(r, Rect::new(10, 0, 60, 50));
    assert_eq!(Rect::new(0, 0, 4, 4).reduced(3, 3), Rect::new(3, 3, 0, 0));
    assert_eq!(
        Rect::new(0, 0, 10, 10).without_left(4),
        Rect::new(4, 0, 6, 10)
    );
}
