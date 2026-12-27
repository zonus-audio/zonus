//! A write pass from a track header (C++ `TrackHeaderColumn`'s `automationTouchInline`): its fader
//! held while the transport rolls opens a Touch pass on the volume lane, every move is a sample of
//! it where the hand was, and the release closes it and gives the fader back to the envelope.

use super::headers::{slot_rect, tall_first_track};
use super::*;
use zonus_app_core::track_slots::Slot;
use zonus_model::automation_curve::AutomationPoint;
use zonus_model::automation_target::AutoMode;
use zonus_model::schema::key;

#[test]
fn a_header_fader_held_while_rolling_writes_its_touch_lane() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "headerwrite") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let track = tall_first_track(&mut f);
    let p = &mut f.app.session.project;
    let lane = p.add_automation_lane(track, key::GAIN);
    p.set_automation_points(lane, vec![AutomationPoint::new(0, 1.0)]);
    p.set_automation_mode(lane, AutoMode::Touch);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();

    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let r = slot_rect(&f, track, Slot::Fader);
    // The fader's value at a fraction of its slot, as the header reads x.
    let at = |frac: f32| {
        let x = r.x as f32 + r.w as f32 * frac;
        (
            zonus_ui::Point::new(o.x + x, o.y + (r.y + r.h / 2) as f32),
            f64::from(crate::gui::arrangement::fader_value(r, x)),
        )
    };
    let ((first, v1), (second, v2)) = (at(0.3), at(0.5));

    let t = f.app.audio.transport().clone();
    let rate = t.sample_rate().max(1.0) as i64;
    t.set_position(rate);
    t.play();
    f.h.press(zonus_ui::PointerButton::Primary, first);
    f.deliver();
    assert!(
        f.app.session.project.is_writing_automation(lane),
        "the grab opened a pass"
    );
    t.set_position(2 * rate);
    f.h.move_to(second);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, second);
    f.deliver();
    t.stop();
    let p = &f.app.session.project;
    assert!(
        !p.is_writing_automation(lane),
        "Touch closed at the release"
    );
    let c = p.automation_curve(lane);
    for (pos, want) in [(rate, v1), (2 * rate, v2)] {
        let got = c.value_at(pos);
        assert!(
            (got - want).abs() < 1e-4,
            "the hand is in the envelope at {pos}: {got} vs {want}"
        );
    }
    let back = c.value_at(3 * rate);
    assert!(
        (back - 1.0).abs() < 1e-6,
        "and gives the fader back: {back}"
    );
    let _ = std::fs::remove_dir_all(dir);
}
