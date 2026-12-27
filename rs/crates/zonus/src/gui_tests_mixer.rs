//! The mixer driven as the app is: a strip's fader dragged and committed, its mute flipped, its
//! name selecting the track, a skin picked from its menu.
//! `ZONUS_MIXER_SNAPSHOT=<file.ppm>` also renders the window in each skin, for a look.

use super::*;
use crate::gui::mixer::{fader_gain_at, fader_pos};
use zonus_app_core::mixer::MixerSlot;

/// A window tall enough for the strips' rows and a fader worth dragging: the routing row, four
/// insert and two send positions take what a short mixer would give its fader, as in C++.
pub(super) fn tall(f: &mut Fixture) {
    let win = f.app.main_window().unwrap();
    f.h.ui
        .resize_window(win, zonus_ui::Size::new(1400.0, 1300.0), 1.0);
    f.deliver();
    f.deliver();
    let m = &f.app.mixer;
    println!("the mixer: {} x {}", m.width, m.height);
}

/// The pixel a gain's cap centre falls on.
fn fader_y(r: zonus_app_core::geometry::Rect, gain: f32) -> i32 {
    fader_pos(r, gain).round() as i32
}

#[test]
fn a_mixer_fader_drags_live_and_commits_one_undo_step_and_mute_flips() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "mixer") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let Some(mixer_id) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        return; // no mixer in this layout
    };
    let o = f.h.ui.rect(mixer_id).unwrap();
    let (strip, r) = {
        let (s, r) = f.app.mixer.placed().into_iter().next().expect("a strip");
        (s.id, r)
    };
    let gain = |f: &Fixture| {
        let p = &f.app.session.project;
        let b = p.graph().get_box(strip).unwrap();
        if b.has(zonus_model::schema::key::GAIN) {
            b.get(zonus_model::schema::key::GAIN).to_double()
        } else {
            1.0
        }
    };
    let before = gain(&f);
    let x = o.x + r.fader.x as f32 + r.fader.w as f32 * 0.66;
    let at = |y: i32| zonus_ui::Point::new(x, o.y + y as f32);
    // From unity down to the -12 dB mark.
    let unity = fader_y(r.fader, 1.0);
    let target = fader_y(r.fader, 10f32.powf(-12.0 / 20.0));
    f.h.press(zonus_ui::PointerButton::Primary, at(unity));
    f.deliver();
    f.h.move_to(at(target));
    f.deliver();
    assert_eq!(gain(&f), before, "a drag is live, not yet committed");
    f.h.release(zonus_ui::PointerButton::Primary, at(target));
    f.deliver();
    // The value the pointer's pixel stands for: the -12 dB mark, as near as a pixel gets.
    let want = f64::from(fader_gain_at(r.fader, target as f32));
    assert!(
        (gain(&f) - want).abs() < 1e-4,
        "the fader holds its pixel's value: {} vs {want}",
        gain(&f)
    );
    let db = 20.0 * want.log10();
    assert!((db + 12.0).abs() < 1.0, "near the -12 mark: {db:.2} dB");
    f.command(commands::UNDO);
    assert_eq!(gain(&f), before, "one undo");

    let mute = r.buttons[2];
    assert_eq!(
        f.app.mixer.slot_at(mute.x + 2, mute.y + 2).map(|s| s.1),
        Some(MixerSlot::Mute)
    );
    f.h.click(zonus_ui::Point::new(
        o.x + (mute.x + mute.w / 2) as f32,
        o.y + (mute.y + mute.h / 2) as f32,
    ));
    f.deliver();
    let muted = f
        .app
        .session
        .project
        .graph()
        .get_box(strip)
        .unwrap()
        .get(zonus_model::schema::key::MUTED)
        .to_bool();
    assert!(muted, "M mutes it");
    f.h.click(zonus_ui::Point::new(
        o.x + (r.name.x + 10) as f32,
        o.y + (r.name.y + 5) as f32,
    ));
    f.deliver();
    assert!(
        f.app.view.is_sole_selected_track(strip),
        "the name selects it"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_gain_is_typed_into_its_read_out_a_strip_widens_by_its_edge_and_hides_by_its_menu() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "mixer4b") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let Some(mixer_id) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        return;
    };
    let o = f.h.ui.rect(mixer_id).unwrap();
    let (strip, r) = {
        let (s, r) = f.app.mixer.placed().into_iter().next().expect("a strip");
        (s.id, r)
    };
    let at = |x: i32, y: i32| zonus_ui::Point::new(o.x + x as f32, o.y + y as f32);
    let ro = r.readouts;
    f.h.click(at(ro.x + ro.w / 2, ro.y + 4));
    f.deliver();
    assert!(f.app.mixer_typing.is_some(), "the gain's field is open");
    f.h.type_text("-6");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let gain = f
        .app
        .session
        .project
        .graph()
        .get_box(strip)
        .unwrap()
        .get(zonus_model::schema::key::GAIN)
        .to_double();
    assert!((20.0 * gain.log10() + 6.0).abs() < 0.01, "-6 dB: {gain}");

    let edge = r.strip.right();
    let mid = r.strip.y + r.strip.h / 2;
    f.h.press(zonus_ui::PointerButton::Primary, at(edge, mid));
    f.deliver();
    f.h.move_to(at(edge + 30, mid));
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, at(edge + 30, mid));
    f.deliver();
    assert_eq!(
        f.app.session.project.track_mixer_width(strip),
        r.strip.w + 30
    );

    f.h.right_click(at(r.name.x + 5, r.name.y + 5));
    f.deliver();
    assert_eq!(
        f.app.mixer_menu_track,
        Some(Some(strip)),
        "the strip's menu"
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    f.with(|a, h| a.mixer_menu_choice(h.ui(), zonus_app_core::mixer_menu::HIDE));
    assert!(
        f.app.mixer.strips.iter().all(|s| s.id != strip),
        "hidden from the mixer"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_mixers_scrollbar_spans_the_strips_and_scrolls_them() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "mixerbar") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    // Ten more strips, every one at its widest, so they overflow the panel.
    for i in 0..10 {
        f.app
            .session
            .project
            .add_track(&format!("T{i}"), zonus_box::Uuid::nil());
    }
    let tracks = f.app.session.project.tracks();
    for t in tracks {
        f.app.session.project.set_track_mixer_width(t, 260);
    }
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let m = &f.app.mixer;
    assert!(m.content_width() > m.strips_width(), "they overflow");
    assert_eq!(
        m.strips_width(),
        m.width - m.master_width(),
        "the bar spans the strips' area, not the master's column"
    );
    f.with(|a, h| a.mixer_event(h.ui(), zonus_app_ui::mixer::MixerAction::ScrollTo(100.0)));
    assert_eq!(f.app.mixer.scroll_x, 100);
    let first = f.app.mixer.placed()[0].1.strip.x;
    assert_eq!(first, -100, "the strips moved left under it");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_fader_held_while_rolling_writes_its_touch_lane_and_write_mode_records_until_the_stop() {
    use zonus_model::automation_curve::AutomationPoint;
    use zonus_model::automation_target::AutoMode;
    use zonus_model::schema::key;
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "mixerwrite") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let Some(mixer_id) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        return;
    };
    let o = f.h.ui.rect(mixer_id).unwrap();
    let (strip, r) = {
        let (s, r) = f.app.mixer.placed().into_iter().next().expect("a strip");
        (s.id, r)
    };
    let p = &mut f.app.session.project;
    let lane = p.add_automation_lane(strip, key::GAIN);
    p.set_automation_points(lane, vec![AutomationPoint::new(0, 1.0)]);
    p.set_automation_mode(lane, AutoMode::Touch);

    let t = f.app.audio.transport().clone();
    let rate = t.sample_rate().max(1.0) as i64;
    let x = o.x + r.fader.x as f32 + r.fader.w as f32 * 0.66;
    let at = |y: i32| zonus_ui::Point::new(x, o.y + y as f32);
    let low = fader_y(r.fader, 10f32.powf(-12.0 / 20.0));
    t.set_position(rate);
    t.play();
    f.h.press(zonus_ui::PointerButton::Primary, at(low));
    f.deliver();
    assert!(
        f.app.session.project.is_writing_automation(lane),
        "the grab opened a pass"
    );
    t.set_position(2 * rate);
    f.h.move_to(at(low + 1));
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, at(low + 1));
    f.deliver();
    let p = &f.app.session.project;
    assert!(
        !p.is_writing_automation(lane),
        "Touch closed at the release"
    );
    let c = p.automation_curve(lane);
    // Each sample where the hand was, at the value its pixel stands for.
    let gain_at = |y: i32| f64::from(fader_gain_at(r.fader, y as f32));
    for (pos, y) in [(rate, low), (2 * rate, low + 1)] {
        let (got, want) = (c.value_at(pos), gain_at(y));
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

    // Write: the frame pump records the pan while nothing is touched, and the stop commits it.
    let p = &mut f.app.session.project;
    let pan = p.add_automation_lane(strip, key::PAN);
    p.set_automation_mode(pan, AutoMode::Write);
    if let Some(tp) = f.app.audio.handle.track_params(strip) {
        tp.set_pan(-0.5);
    }
    t.set_position(4 * rate);
    f.with(|a, h| a.pump_automation_writes(h.ui()));
    assert!(
        f.app.session.project.is_writing_automation(pan),
        "Write armed itself"
    );
    if let Some(tp) = f.app.audio.handle.track_params(strip) {
        tp.set_pan(-0.5); // the rebuilt engine took the box's value again
    }
    t.set_position(5 * rate);
    f.with(|a, h| a.pump_automation_writes(h.ui()));
    // While it writes: the band says WRITING, and the pass is drawn over the curve it replaces,
    // 2 px in the record colour (C++ `getOpenWritePoints`).
    f.deliver();
    let (scene, blocks) = (f.app.arrangement).envelopes(&f.app.session.project, &f.app.view);
    let e = (scene.envelopes.iter())
        .find(|e| e.lane == pan)
        .expect("the pan band on screen");
    println!("writing {}, pass {:?}", e.writing, e.write_pass);
    assert!(e.writing && e.write_pass.len() > 1, "the pass so far");
    assert!(
        blocks.iter().any(|b| b.mode == "WRITING"),
        "its block says so"
    );
    let layer = f.app.views[0].1.arrangement.as_ref().unwrap().envelopes;
    let strokes = (f.h.ui.display_list(layer).unwrap().items().iter())
        .filter(|p| matches!(p, zonus_ui::Primitive::Line { width, .. } if *width == 2.0))
        .count();
    assert!(strokes > 0, "the pass drawn");
    t.stop();
    f.with(|a, h| a.pump_automation_writes(h.ui()));
    let p = &f.app.session.project;
    assert!(p.open_write_lanes().is_empty(), "the stop closed it");
    let v = p.automation_curve(pan).value_at(4 * rate + rate / 2);
    assert!((v + 0.5).abs() < 1e-6, "Write recorded the live pan: {v}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The window into `ZONUS_MIXER_SNAPSHOT`, with `suffix` before its extension.
pub(super) fn snapshot_if_asked(f: &mut Fixture, suffix: &str) {
    let Some(path) = std::env::var_os("ZONUS_MIXER_SNAPSHOT") else {
        return;
    };
    let path = PathBuf::from(path);
    let path = path.with_file_name(format!(
        "{}{suffix}.ppm",
        path.file_stem().unwrap_or_default().to_string_lossy()
    ));
    let win = f.app.main_window().unwrap();
    let gpu = zonus_ui_wgpu::Gpu::headless().expect("a GPU");
    let now = f.h.now();
    let bg = f.h.ui.theme().window_background();
    let shot = zonus_ui_wgpu::Snapshot::take(&gpu, &mut f.h.ui, win, now, bg);
    shot.write_ppm(std::path::Path::new(&path)).unwrap();
}

#[test]
fn a_skin_picked_from_the_mixers_menu_lays_out_and_paints_its_strips() {
    use zonus_app_core::mixer_menu::SKIN;
    use zonus_app_core::mixer_skin::available;
    let Some((dir, copy)) = corpus_copy("routing.zproj", "mixer-skins") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    // Tall enough for a fader worth looking at.
    let win = f.app.main_window().unwrap();
    f.h.ui
        .resize_window(win, zonus_ui::Size::new(1400.0, 1300.0), 1.0);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.deliver();
    let Some(mixer_id) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        return;
    };
    let o = f.h.ui.rect(mixer_id).unwrap();
    println!("the mixer: {o:?}");
    snapshot_if_asked(&mut f, "-modern");
    for (i, skin) in available().iter().enumerate().skip(1) {
        // The mixer's own menu: a right-click on its header band.
        f.h.right_click(zonus_ui::Point::new(o.x + o.w - 40.0, o.y + 8.0));
        f.deliver();
        assert_eq!(f.app.mixer_menu_track, Some(None), "the mixer's own menu");
        f.h.key(zonus_ui::NamedKey::Escape);
        f.deliver();
        f.with(|a, h| a.mixer_menu_choice(h.ui(), SKIN + i as u32));
        f.deliver();
        assert_eq!(f.app.model.settings.mixer_skin, skin.id);
        assert_eq!(f.app.mixer.skin.id, skin.id);
        for (s, r) in f.app.mixer.placed() {
            if s.width == 0 {
                assert_eq!(r.strip.w, 116, "{}: the console module's width", skin.id);
            }
            // A VCA has no meter: nothing passes through one.
            assert!(
                s.vca || r.meter.w >= 48,
                "{}: the bargraph column of {}: {:?}",
                skin.id,
                s.name,
                r.meter
            );
            assert_eq!(r.strip.y, 22, "{}: under its taller header", skin.id);
        }
        snapshot_if_asked(&mut f, &format!("-{}", skin.id));
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The mixer's gestures read the keymap's roles: ⌘ on a solo solos the track alone and ⌘ on a name
/// adds to the selection, by default; given ⌥, `solo.exclusive` moves there and ⌘ on a solo is a
/// plain one.
#[test]
fn a_strips_modifier_clicks_are_the_keymaps_roles() {
    let Some((dir, copy)) = corpus_copy("routing.zproj", "mixer-roles") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let Some(mixer_id) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        return;
    };
    let o = f.h.ui.rect(mixer_id).unwrap();
    let placed = f.app.mixer.placed();
    let strip = |name: &str| {
        let p = &f.app.session.project;
        placed
            .iter()
            .find(|(s, _)| p.track_name(s.id) == name)
            .map(|(s, r)| (s.id, r.clone()))
            .unwrap()
    };
    let ((kid1, r1), (kid2, r2)) = (strip("Kid 1"), strip("Kid 2"));
    let centre = |r: zonus_app_core::geometry::Rect| {
        zonus_ui::Point::new(o.x + (r.x + r.w / 2) as f32, o.y + (r.y + r.h / 2) as f32)
    };
    let solo = |r: &zonus_app_core::mixer_strip_layout::StripRects| r.buttons[3];
    assert_eq!(
        f.app
            .mixer
            .slot_at(solo(&r1).x + 2, solo(&r1).y + 2)
            .map(|s| s.1),
        Some(MixerSlot::Solo)
    );
    let soloed = |f: &Fixture, t| {
        let b = f.app.session.project.graph().get_box(t).unwrap();
        b.get(zonus_model::schema::key::SOLOED).to_bool()
    };
    let click_with = |f: &mut Fixture, m: zonus_ui::Modifiers, at| {
        f.h.hold(m);
        f.h.click(at);
        f.h.release_modifiers();
        f.deliver();
    };
    let cmd = zonus_ui::Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Default::default()
    };
    let alt = zonus_ui::Modifiers {
        alt: true,
        ..Default::default()
    };

    f.h.click(centre(solo(&r2)));
    f.deliver();
    click_with(&mut f, cmd, centre(solo(&r1)));
    assert_eq!(
        (soloed(&f, kid1), soloed(&f, kid2)),
        (true, false),
        "⌘ solos Kid 1 alone"
    );
    f.h.click(zonus_ui::Point::new(
        o.x + (r1.name.x + 10) as f32,
        o.y + (r1.name.y + 5) as f32,
    ));
    f.deliver();
    click_with(
        &mut f,
        cmd,
        zonus_ui::Point::new(o.x + (r2.name.x + 10) as f32, o.y + (r2.name.y + 5) as f32),
    );
    assert!(
        f.app.view.is_track_selected(kid1) && f.app.view.is_track_selected(kid2),
        "⌘ on a name adds to the selection"
    );

    use zonus_app_core::keymap_defaults::role;
    let km = &mut f.app.model.keymap;
    km.set_gesture(role::SOLO_EXCLUSIVE, zonus_app_core::keys::Mods::ALT);
    click_with(&mut f, cmd, centre(solo(&r2)));
    assert_eq!(
        (soloed(&f, kid1), soloed(&f, kid2)),
        (true, true),
        "⌘ is a plain solo now"
    );
    click_with(&mut f, alt, centre(solo(&r2)));
    assert_eq!(
        (soloed(&f, kid1), soloed(&f, kid2)),
        (false, true),
        "⌥ solos Kid 2 alone"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The width knob (C++ `MixerView`'s `s.width`): shown from the Sections menu, dragged up it widens
/// the track live and writes it once on the release; a double click puts it back to 100 %.
#[test]
fn the_width_knob_drags_live_commits_once_and_a_double_click_is_100_percent() {
    let Some((dir, copy)) = corpus_copy("routing.zproj", "mixer-width") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.app.model.settings.mixer_show_width = true;
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let Some(mixer_id) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        return;
    };
    let o = f.h.ui.rect(mixer_id).unwrap();
    let (kid, r) = {
        let p = &f.app.session.project;
        f.app
            .mixer
            .placed()
            .into_iter()
            .find(|(s, _)| p.track_name(s.id) == "Kid 1")
            .map(|(s, r)| (s.id, r))
            .unwrap()
    };
    let k = r.width;
    assert!(k.w > 0, "the width row is shown: {k:?}");
    assert_eq!(
        f.app
            .mixer
            .slot_at(k.x + k.w / 2, k.y + k.h / 2)
            .map(|s| s.1),
        Some(MixerSlot::Width)
    );
    let at = zonus_ui::Point::new(o.x + (k.x + k.w / 2) as f32, o.y + (k.y + k.h / 2) as f32);
    let up = zonus_ui::Point::new(at.x, at.y - 30.0);
    let width = |f: &Fixture| f.app.session.project.track_width(kid);
    assert_eq!(width(&f), 1.0);
    f.h.press(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    f.h.move_to(up);
    f.deliver();
    assert_eq!(width(&f), 1.0, "held, not written");
    assert_eq!(f.app.mixer.held_width, Some((kid, 1.5)), "shown while held");
    f.h.release(zonus_ui::PointerButton::Primary, up);
    f.deliver();
    assert_eq!(width(&f), 1.5, "a quarter of the way up: 150 %");
    assert_eq!(f.app.mixer.held_width, None);
    f.command(commands::UNDO);
    assert_eq!(width(&f), 1.0, "one undo step");
    f.command(commands::REDO);
    f.h.double_click(at);
    f.deliver();
    assert_eq!(width(&f), 1.0, "a double click: 100 %");
    let _ = std::fs::remove_dir_all(dir);
}

/// C++ `SoloButton`: a right-click on a strip's S switches solo-safe, one undo step, and the strip
/// draws S ringed while it is.
#[test]
fn a_right_click_on_a_strips_solo_switches_solo_safe() {
    let Some((dir, copy)) = corpus_copy("routing.zproj", "mixer-solo-safe") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let Some(mixer_id) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        return;
    };
    let o = f.h.ui.rect(mixer_id).unwrap();
    let (kid, s) = {
        let p = &f.app.session.project;
        f.app
            .mixer
            .placed()
            .into_iter()
            .find(|(s, _)| p.track_name(s.id) == "Kid 1")
            .map(|(s, r)| (s.id, r.buttons[3]))
            .unwrap()
    };
    let at = zonus_ui::Point::new(o.x + (s.x + s.w / 2) as f32, o.y + (s.y + s.h / 2) as f32);
    let safe = |f: &Fixture| {
        let b = f.app.session.project.graph().get_box(kid).unwrap();
        b.get(zonus_model::schema::key::SOLO_SAFE).to_bool()
    };
    let ringed = |f: &Fixture| {
        f.app
            .mixer
            .scene(&f.app.view, &f.app.metering, Default::default(), None)
            .strips
            .iter()
            .find(|d| d.id == kid)
            .is_some_and(|d| d.solo_safe)
    };
    assert!(!safe(&f) && !ringed(&f));
    f.h.press(zonus_ui::PointerButton::Secondary, at);
    f.h.release(zonus_ui::PointerButton::Secondary, at);
    f.deliver();
    assert!(safe(&f), "solo-safe");
    assert!(ringed(&f), "S ringed");
    snapshot_if_asked(&mut f, "-solosafe");
    assert!(
        !f.app
            .session
            .project
            .graph()
            .get_box(kid)
            .unwrap()
            .get(zonus_model::schema::key::SOLOED)
            .to_bool(),
        "not soloed by it"
    );
    f.command(commands::UNDO);
    assert!(!safe(&f), "one undo step");
    let _ = std::fs::remove_dir_all(dir);
}

/// The person's report (2026-10-26): the mixer's settings were not kept. A choice in its menu is
/// written over `ui.json` at once, another program's key left alone, and the next start opens the
/// mixer as it was left.
#[test]
fn the_mixers_menu_settings_are_kept_in_ui_json_and_come_back_at_the_next_start() {
    use zonus_app_core::mixer_menu as mm;
    use zonus_app_core::shell_model::ShellModel;
    use zonus_app_core::ui_settings::UiSettings;
    let dir = std::env::temp_dir().join(format!("zonus-mixer-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ui.json"), r#"{"exportTailSeconds": 7.5}"#).unwrap();
    let mut f = Fixture::with_model(ShellModel::load(Some(&dir)));
    f.app.model.dir = Some(dir.clone());
    let skins = zonus_app_core::mixer_skin::available();
    let (i, skin) = (skins.iter().enumerate())
        .find(|(_, s)| s.id != f.app.model.settings.mixer_skin)
        .map(|(i, s)| (i as u32, s.id))
        .unwrap();
    let before = f.app.model.settings.clone();
    for id in [
        mm::SKIN + i,
        mm::SHOW_PAN,
        mm::SHOW_WIDTH,
        mm::MASTER_ON_LEFT,
        mm::METER_STYLE + 1,
        mm::METER_SCALE + 2,
        mm::METER_MODE + 1,
        mm::METER_TAP + 1,
        mm::INSERT_SLOTS + 8,
    ] {
        f.app.mixer_menu_track = Some(None); // the mixer's menu, opened between the strips
        f.with(|a, h| a.mixer_menu_choice(h.ui(), id));
    }
    let (on_disk, read) = UiSettings::load(&dir);
    assert!(read, "ui.json reads");
    let keys = |s: &UiSettings| {
        (
            s.mixer_skin.clone(),
            s.mixer_show_pan,
            s.mixer_show_width,
            s.mixer_master_on_left,
            (s.mixer_meter_style, s.mixer_meter_scale),
            (s.mixer_meter_mode, s.mixer_meter_tap),
            s.mixer_insert_slots,
        )
    };
    let want = (
        skin.to_string(),
        !before.mixer_show_pan,
        !before.mixer_show_width,
        !before.mixer_master_on_left,
        (1, 2),
        (1, 1),
        8,
    );
    println!("on disk: {:?}", keys(&on_disk));
    assert_eq!(keys(&on_disk), want, "every choice written");
    assert_eq!(
        on_disk.export_tail_seconds, 7.5,
        "another program's key left alone"
    );

    // The next start: the settings, and the mixer drawn in the skin chosen.
    let next = Fixture::with_model(ShellModel::load(Some(&dir)));
    println!(
        "next start: {:?}, skin {}",
        keys(&next.app.model.settings),
        next.app.mixer.skin.id
    );
    assert_eq!(keys(&next.app.model.settings), want);
    assert_eq!(next.app.mixer.skin.id, skin, "the mixer opens in it");
    let _ = std::fs::remove_dir_all(&dir);
}
