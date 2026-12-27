//! Rendering ahead driven as the app is: Always Live
//! on a track reaches the engine as one undo step, a right click on its FX pad (header or mixer
//! strip) switches it and rings the pad, and a track with a device window open is kept live.

use super::*;

#[test]
fn always_live_reaches_the_engine_and_undoes() {
    let mut f = Fixture::new();
    f.with(|a, _| a.adopt_engine()).unwrap();
    let t = f
        .app
        .session
        .project
        .add_track("Guitar", zonus_box::Uuid::nil());
    f.with(|a, _| a.adopt_engine()).unwrap();
    f.app.view.select_track(Some(t));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    let stored = |f: &Fixture| {
        f.app
            .session
            .project
            .track_box(t)
            .is_some_and(|b| b.get(zonus_model::schema::key::ALWAYS_LIVE).to_bool())
    };
    let heard = |f: &Fixture| {
        f.app
            .audio
            .handle
            .track_params(t)
            .is_some_and(|p| p.is_always_live())
    };
    assert!(
        !stored(&f) && !heard(&f),
        "a new track may be rendered ahead"
    );
    f.command(commands::ALWAYS_LIVE_TRACK);
    assert!(
        stored(&f) && heard(&f),
        "(in the box, in the engine): ({}, {})",
        stored(&f),
        heard(&f)
    );
    f.command(commands::UNDO);
    assert!(
        !stored(&f) && !heard(&f),
        "one undo step: ({}, {})",
        stored(&f),
        heard(&f)
    );
}

#[test]
fn the_tracks_with_a_device_window_open_are_kept_live() {
    let mut f = Fixture::new();
    f.with(|a, _| a.adopt_engine()).unwrap();
    let p = &mut f.app.session.project;
    let (a, b) = (
        p.add_track("A", zonus_box::Uuid::nil()),
        p.add_track("B", zonus_box::Uuid::nil()),
    );
    f.with(|a, _| a.adopt_engine()).unwrap();
    let open = |f: &Fixture, t| {
        f.app
            .audio
            .handle
            .track_params(t)
            .is_some_and(|p| p.is_editor_open())
    };
    f.app.audio.handle.set_open_editors(&[a]);
    assert!(open(&f, a) && !open(&f, b), "A's window open, B's not");
    // A rebuild makes new parameters: the app tells them again.
    f.with(|a, _| a.adopt_engine()).unwrap();
    assert!(!open(&f, a), "no device window is open in the app");
}

/// The window as drawn, and whether a pixel near the always-live cyan is inside `(x, y, w, h)`
/// (logical pixels, widened by 2 for the ring's edge), with the closest one found.
fn ringed(f: &mut Fixture, area: (f32, f32, f32, f32)) -> (bool, u32) {
    let win = f.app.main_window().unwrap();
    let gpu = zonus_ui_wgpu::Gpu::headless().expect("a GPU");
    let now = f.h.now();
    let bg = f.h.ui.theme().window_background();
    let shot = zonus_ui_wgpu::Snapshot::take(&gpu, &mut f.h.ui, win, now, bg);
    let scale = f.h.ui.scale(win).unwrap_or(1.0);
    let want = 0x22d3ee_u32;
    let off = |c: u32, k: u32| ((c >> k) & 0xff).abs_diff((want >> k) & 0xff);
    let mut best = (u32::MAX, 0);
    let (x, y, w, h) = area;
    let px = |v: f32| ((v * scale).round().max(0.0)) as u32;
    for yy in px(y - 2.0)..px(y + h + 2.0).min(shot.height) {
        for xx in px(x - 2.0)..px(x + w + 2.0).min(shot.width) {
            let c = shot.pixel(xx, yy);
            let d = off(c, 16).max(off(c, 8)).max(off(c, 0));
            if d < best.0 {
                best = (d, c);
            }
        }
    }
    (best.0 <= 40, best.1)
}

fn always_live_of(f: &Fixture, t: zonus_box::Uuid) -> (bool, bool) {
    let stored = (f.app.session.project.track_box(t))
        .is_some_and(|b| b.get(zonus_model::schema::key::ALWAYS_LIVE).to_bool());
    let heard = (f.app.audio.handle.track_params(t)).is_some_and(|p| p.is_always_live());
    (stored, heard)
}

#[test]
fn a_right_click_on_a_headers_fx_pad_switches_always_live_and_rings_it() {
    let mut f = Fixture::new();
    f.with(|a, _| a.adopt_engine()).unwrap();
    let t = f
        .app
        .session
        .project
        .add_track("Guitar", zonus_box::Uuid::nil());
    f.with(|a, _| a.adopt_engine()).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let lane = *(f.app.arrangement.lanes().iter())
        .find(|l| f.app.arrangement.rows.tracks[l.index].id == t)
        .expect("the track's lane");
    let scroll = f.app.arrangement.scroll_y as f32;
    // The FX pad's extent, as the header's hit test answers it.
    let pad: Vec<(f32, f32)> = (0..300)
        .flat_map(|x| (lane.top..lane.top + lane.base).map(move |y| (x as f32, y as f32 - scroll)))
        .filter(|&(x, y)| {
            f.app
                .arrangement
                .slot_at(x, y)
                .is_some_and(|(id, s, _)| id == t && s == zonus_app_core::track_slots::Slot::Fx)
        })
        .collect();
    assert!(!pad.is_empty(), "the FX pad on screen");
    let (x0, y0) = pad
        .iter()
        .fold((f32::MAX, f32::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
    let (x1, y1) = pad
        .iter()
        .fold((0.0f32, 0.0f32), |m, p| (m.0.max(p.0), m.1.max(p.1)));
    let area = (o.x + x0, o.y + y0, x1 - x0 + 1.0, y1 - y0 + 1.0);
    let centre = zonus_ui::Point::new(area.0 + area.2 / 2.0, area.1 + area.3 / 2.0);
    let before = ringed(&mut f, area);
    println!("FX pad at {area:?}; before: closest {:06x}", before.1);
    assert!(!before.0, "no ring yet: {:06x}", before.1);

    f.h.right_click(centre);
    f.deliver();
    assert_eq!(
        always_live_of(&f, t),
        (true, true),
        "(in the box, in the engine)"
    );
    assert!(f.app.header_menu_target.is_none(), "and no menu");
    let after = ringed(&mut f, area);
    println!("after: closest {:06x}", after.1);
    assert!(after.0, "the pad ringed in cyan: closest {:06x}", after.1);
    let win = f.app.main_window().unwrap();
    snapshot_window_into(&mut f, win, "ZONUS_OVERLAY_SNAPSHOT", "-always-live");

    f.command(commands::UNDO);
    assert_eq!(always_live_of(&f, t), (false, false), "one undo step");
    f.h.right_click(centre);
    f.deliver();
    f.h.right_click(centre);
    f.deliver();
    assert_eq!(
        always_live_of(&f, t),
        (false, false),
        "a second right click switches it off"
    );
}

#[test]
fn a_right_click_on_a_strips_fx_pad_switches_always_live_but_not_the_masters() {
    let mut f = Fixture::new();
    f.with(|a, _| a.adopt_engine()).unwrap();
    let t = f
        .app
        .session
        .project
        .add_track("Keys", zonus_box::Uuid::nil());
    f.with(|a, _| a.adopt_engine()).unwrap();
    super::mixer::tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let Some(mixer) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        panic!("the default layout shows the mixer");
    };
    let o = f.h.ui.rect(mixer).unwrap();
    let fx_of = |f: &Fixture, master: bool| {
        (f.app.mixer.placed().into_iter())
            .find(|(s, _)| if master { s.master } else { s.id == t })
            .map(|(s, r)| (s.id, r.fx))
            .unwrap()
    };
    let (_, r) = fx_of(&f, false);
    let area = (o.x + r.x as f32, o.y + r.y as f32, r.w as f32, r.h as f32);
    let centre = zonus_ui::Point::new(area.0 + area.2 / 2.0, area.1 + area.3 / 2.0);
    let before = ringed(&mut f, area);
    assert!(!before.0, "no ring yet: {:06x}", before.1);
    f.h.press(zonus_ui::PointerButton::Secondary, centre);
    f.h.release(zonus_ui::PointerButton::Secondary, centre);
    f.deliver();
    assert_eq!(
        always_live_of(&f, t),
        (true, true),
        "(in the box, in the engine)"
    );
    let drawn = (f
        .app
        .mixer
        .scene(&f.app.view, &f.app.metering, Default::default(), None))
    .strips
    .iter()
    .any(|d| d.id == t && d.always_live);
    assert!(drawn, "the strip says it");
    let after = ringed(&mut f, area);
    println!("strip FX at {area:?}: closest {:06x}", after.1);
    assert!(after.0, "the pad ringed in cyan: closest {:06x}", after.1);
    super::mixer::snapshot_if_asked(&mut f, "-always-live");

    // The master has no chain of its own to render ahead: a right click leaves it as it is.
    let (m, r) = fx_of(&f, true);
    let at = zonus_ui::Point::new(o.x + (r.x + r.w / 2) as f32, o.y + (r.y + r.h / 2) as f32);
    f.h.press(zonus_ui::PointerButton::Secondary, at);
    f.h.release(zonus_ui::PointerButton::Secondary, at);
    f.deliver();
    let master = always_live_of(&f, m);
    assert!(!master.0, "the master is never always live: {master:?}");
}
