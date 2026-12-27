//! The mixer's pads and send positions driven as the app is (lane J): S/R opens the send list
//! under the strip, a send position's menu mutes it, a drag moves its level and commits once, an
//! empty position adds a send, and the master's OUT picks its bus.

use super::*;
use zonus_app_core::mixer::MixerSlot;
use zonus_app_core::send_list::{ListKind, SendList};
use zonus_box::Uuid;

use super::mixer::tall;

/// The routing corpus project in a tall window: the first track with a send, and the mixer's
/// origin.
fn fixture(tag: &str) -> Option<(PathBuf, Fixture, Uuid, zonus_ui::Point)> {
    let (dir, copy) = corpus_copy("routing.zproj", tag)?;
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let mixer = f.app.views[0].1.mixer.as_ref().map(|m| m.view)?;
    let o = f.h.ui.rect(mixer)?.origin();
    let p = &f.app.session.project;
    let track = p.tracks().into_iter().find(|t| !p.sends(*t).is_empty())?;
    Some((dir, f, track, o))
}

/// Where `slot` is on `track`'s strip, in the window.
fn at(f: &Fixture, o: zonus_ui::Point, track: Uuid, slot: MixerSlot) -> zonus_ui::Point {
    let r = f
        .app
        .mixer
        .placed()
        .into_iter()
        .find(|(s, _)| s.id == track)
        .map(|(_, r)| match slot {
            MixerSlot::SendsPad => r.sends_pad,
            MixerSlot::OutPad => r.out_pad,
            MixerSlot::Send(i) => r.sends[i],
            _ => unreachable!(),
        })
        .expect("the strip");
    zonus_ui::Point::new(o.x + (r.x + r.w / 2) as f32, o.y + (r.y + r.h / 2) as f32)
}

#[test]
fn the_sr_pad_opens_the_send_list_and_a_send_positions_menu_mutes_it() {
    let Some((dir, mut f, track, o)) = fixture("mixer-sends-menu") else {
        return;
    };
    f.h.click(at(&f, o, track, MixerSlot::SendsPad));
    f.deliver();
    let (_, list) = f.app.send_list.clone().expect("the list is open");
    assert_eq!((list.track, list.kind), (track, ListKind::Sends));
    super::mixer::snapshot_if_asked(&mut f, "-sendlist");
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    f.app.send_list = None;

    f.h.right_click(at(&f, o, track, MixerSlot::Send(0)));
    f.deliver();
    assert!(
        matches!(
            f.app.mixer_menu_for,
            Some(crate::gui::mixer_sends::MixerMenuFor::SendSlot { index: 0, .. })
        ),
        "the send's own menu: {:?}",
        f.app.mixer_menu_for
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    f.with(|a, h| a.mixer_menu_choice(h.ui(), zonus_app_core::mixer_sends::MUTE));
    assert!(f.app.session.project.sends(track)[0].mute, "muted");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_double_click_on_a_send_lists_level_knob_puts_it_back_to_0_db() {
    let Some((dir, mut f, track, o)) = fixture("mixer-sends-reset") else {
        return;
    };
    f.h.click(at(&f, o, track, MixerSlot::SendsPad));
    f.deliver();
    let (_, list) = f.app.send_list.clone().expect("the list is open");
    // A double-click on a row's level knob puts it back to 0 dB (it opens at -6).
    let (popup, _) = f.app.send_list.clone().unwrap();
    let po = f.h.ui.rect(popup).expect("shown").origin();
    let k = list.rows[0].rects.level;
    // The popup pads its rows by 4 px.
    let knob = zonus_ui::Point::new(
        po.x + 4.0 + (k.x + k.w / 2) as f32,
        po.y + 4.0 + (k.y + k.h / 2) as f32,
    );
    let before = f.app.session.project.sends(track)[0].gain;
    f.h.double_click(knob);
    f.deliver();
    let after = f.app.session.project.sends(track)[0].gain;
    println!("double-click on the list's level knob: {before} -> {after}");
    assert_eq!(after, 1.0, "double-click: 0 dB");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_send_positions_drag_commits_once_and_an_empty_one_adds_a_send() {
    let Some((dir, mut f, track, o)) = fixture("mixer-sends-drag") else {
        return;
    };
    let before = f.app.session.project.sends(track)[0].gain;
    let from = at(&f, o, track, MixerSlot::Send(0));
    let to = zonus_ui::Point::new(from.x, from.y - 40.0);
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    assert_eq!(
        f.app.session.project.sends(track)[0].gain,
        before,
        "live, not yet written"
    );
    assert!(
        f.app.mixer.held_send.is_some(),
        "the strip shows the dragged level"
    );
    // ...and the engine plays it before the release writes the box.
    let heard = f
        .app
        .audio
        .handle
        .track_params(track)
        .map(|t| t.send_live(0).0)
        .expect("a playing track");
    let held = f.app.mixer.held_send.unwrap().2;
    println!("dragged {held}, the engine hears {heard:?}");
    assert_eq!(heard, Some(held), "heard while held");
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let after = f.app.session.project.sends(track)[0].gain;
    let want = zonus_app_core::send_level::dragged(before, 40, 150);
    println!("{before} -> {after} (want {want})");
    assert!((after - want).abs() < 1e-4, "committed: {after} vs {want}");
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.sends(track)[0].gain,
        before,
        "one undo step"
    );

    // The second position is empty: a click offers the tracks a send could go to.
    let n = f.app.session.project.sends(track).len();
    f.h.click(at(&f, o, track, MixerSlot::Send(1)));
    f.deliver();
    assert!(matches!(
        f.app.mixer_menu_for,
        Some(crate::gui::mixer_sends::MixerMenuFor::AddSend(_))
    ));
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    let rows = SendList::of(&f.app.session.project, track, ListKind::Sends)
        .add_menu(&f.app.session.project);
    let id = rows
        .iter()
        .find_map(|r| match r {
            zonus_app_core::menu_rows::MenuRow::Item {
                id, enabled: true, ..
            } => Some(*id),
            _ => None,
        })
        .expect("a track to send to");
    f.with(|a, h| a.mixer_menu_choice(h.ui(), id));
    assert_eq!(
        f.app.session.project.sends(track).len(),
        n + 1,
        "a send added"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_masters_out_pad_picks_the_bus_the_mix_leaves_on() {
    let Some((dir, mut f, _, o)) = fixture("mixer-master-out") else {
        return;
    };
    let master = f.app.mixer.master.as_ref().expect("a master").id;
    f.h.click(at(&f, o, master, MixerSlot::OutPad));
    f.deliver();
    assert_eq!(
        f.app.mixer_menu_for,
        Some(crate::gui::mixer_sends::MixerMenuFor::MasterOut)
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    f.with(|a, h| a.mixer_menu_choice(h.ui(), zonus_app_core::mixer_menu::MASTER_OUT));
    assert_eq!(f.app.session.project.master_output_bus_name(), "");
    assert_eq!(f.app.audio_settings.master_output_bus, "");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_cable_pulled_from_sr_onto_another_strip_makes_the_send_and_a_click_still_opens_the_list() {
    let Some((dir, mut f, track, o)) = fixture("mixer-cable") else {
        return;
    };
    let p = &f.app.session.project;
    let before = p.sends(track).len();
    // A strip the cable may land on: a track it does not send to yet, not a VCA.
    let target = f
        .app
        .mixer
        .strips
        .iter()
        .map(|s| s.id)
        .find(|t| {
            *t != track
                && zonus_app_core::send_cable::Source::pulled_from(track, false, &[]).verdict(p, *t)
                    == zonus_model::sendroute::Verdict::Ok
        })
        .expect("a strip that takes it");
    let r = f
        .app
        .mixer
        .placed()
        .into_iter()
        .find(|(s, _)| s.id == target)
        .map(|(_, r)| r.fader)
        .unwrap();
    let from = at(&f, o, track, MixerSlot::SendsPad);
    let to = zonus_ui::Point::new(o.x + (r.x + r.w / 2) as f32, o.y + (r.y + r.h / 2) as f32);
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    let c = f.app.mixer.cable.clone().expect("a cable in the air");
    assert!(c.started);
    assert_eq!(
        c.hover.as_ref().map(|h| h.0),
        Some(target),
        "over the target strip"
    );
    super::mixer::snapshot_if_asked(&mut f, "-cable");
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let sends = f.app.session.project.sends(track);
    assert_eq!(sends.len(), before + 1, "the cable made a send");
    assert_eq!(sends.last().unwrap().target, target);
    assert!(f.app.mixer.cable.is_none(), "let go");
    let _ = std::fs::remove_dir_all(dir);
}

/// A track the cable from `track` may land on: one it does not send to yet, not a VCA.
fn free_target(f: &Fixture, track: Uuid) -> Uuid {
    let p = &f.app.session.project;
    f.app
        .mixer
        .strips
        .iter()
        .map(|s| s.id)
        .find(|t| {
            *t != track
                && zonus_app_core::send_cable::Source::pulled_from(track, false, &[]).verdict(p, *t)
                    == zonus_model::sendroute::Verdict::Ok
        })
        .expect("a track that takes it")
}

/// The middle of `track`'s header row, in the window.
fn header_of(f: &Fixture, track: Uuid) -> zonus_ui::Point {
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let a = &f.app.arrangement;
    let lane = a
        .lanes()
        .iter()
        .find(|l| a.rows.tracks[l.index].id == track)
        .copied()
        .expect("a lane");
    zonus_ui::Point::new(o.x + 60.0, o.y + lane.top as f32 - a.scroll_y as f32 + 10.0)
}

#[test]
fn a_cable_from_a_strip_lands_on_a_track_header_and_both_views_show_it() {
    let Some((dir, mut f, track, o)) = fixture("mixer-cable-to-header") else {
        return;
    };
    let target = free_target(&f, track);
    let from = at(&f, o, track, MixerSlot::SendsPad);
    let to = header_of(&f, target);
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    let hover = |c: &Option<zonus_app_core::send_cable::CableDrag>| {
        c.as_ref().and_then(|c| c.hover.as_ref().map(|h| h.0))
    };
    super::mixer::snapshot_if_asked(&mut f, "-across");
    assert!(
        f.h.ui.screen_overlay_shown(),
        "the cable hangs over the screen"
    );
    let ends =
        f.h.ui
            .with_screen_overlay(|o: &mut zonus_app_ui::cable_paint::CableOverlay| (o.from, o.to));
    let (_, end) = ends.expect("the cable's painter");
    assert_eq!(end, to, "its end is the pointer, on the screen");
    assert_eq!(
        hover(&f.app.mixer.cable),
        Some(target),
        "the strips see the header's track"
    );
    assert_eq!(
        hover(&f.app.arrangement.cable),
        Some(target),
        "the headers show the same cable"
    );
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let sends = f.app.session.project.sends(track);
    assert_eq!(
        sends.last().map(|s| s.target),
        Some(target),
        "the send was made"
    );
    assert!(
        f.app.mixer.cable.is_none() && f.app.arrangement.cable.is_none(),
        "let go in both"
    );
    assert!(!f.h.ui.screen_overlay_shown(), "and off the screen");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_cable_from_a_header_lands_on_a_mixer_strip() {
    use zonus_app_core::track_slots::Slot;
    let Some((dir, mut f, track, o)) = fixture("header-cable-to-mixer") else {
        return;
    };
    let target = free_target(&f, track);
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let ho = f.h.ui.rect(headers).unwrap();
    let pad = (0..f.app.arrangement.width as i32)
        .step_by(2)
        .flat_map(|x| (0..600).step_by(2).map(move |y| (x, y)))
        .find_map(|(x, y)| {
            f.app
                .arrangement
                .slot_at(x as f32, y as f32)
                .filter(|(id, s, _)| *id == track && *s == Slot::SendsReceives)
                .map(|(_, _, r)| r)
        })
        .expect("the header's S/R pad");
    let from = zonus_ui::Point::new(ho.x + pad.x as f32 + 3.0, ho.y + (pad.y + pad.h / 2) as f32);
    let r = f
        .app
        .mixer
        .placed()
        .into_iter()
        .find(|(s, _)| s.id == target)
        .map(|(_, r)| r.fader)
        .unwrap();
    let to = zonus_ui::Point::new(o.x + (r.x + r.w / 2) as f32, o.y + (r.y + r.h / 2) as f32);
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    assert!(
        f.app.mixer.cable.as_ref().is_some_and(|c| c.started),
        "the mixer shows it"
    );
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let sends = f.app.session.project.sends(track);
    assert_eq!(
        sends.last().map(|s| s.target),
        Some(target),
        "the send was made"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_cable_from_a_floating_mixer_lands_on_the_header_under_the_pointer() {
    use zonus_app_core::dock_layout::MIXER;
    let Some((dir, mut f, track, _)) = fixture("floating-mixer-cable") else {
        return;
    };
    let target = free_target(&f, track);
    // The mixer floats in a window of its own, far from the main one on the screen.
    assert!(
        f.app
            .model
            .layout
            .toggle_panel_float(MIXER, "float-mixer", [0, 0, 900, 500])
    );
    f.with(|a, h| a.sync_windows(h));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    // The dock moves the mixer's widget into a window of its own.
    let mixer = f.app.views[0].1.mixer.as_ref().map(|m| m.view).unwrap();
    let float = f.h.ui.window_of(mixer).unwrap();
    let main = f.app.main_window().unwrap();
    assert_ne!(float, main);
    f.h.ui
        .set_window_position(main, Some(zonus_ui::Point::new(100.0, 50.0)));
    f.h.ui
        .set_window_position(float, Some(zonus_ui::Point::new(1600.0, 900.0)));
    f.h.set_window(float);
    // Laid out in its window, then its size taken by the app.
    f.deliver();
    f.deliver();
    let o = f.h.ui.rect(mixer).unwrap().origin();
    let from = at(&f, o, track, MixerSlot::SendsPad);
    // The header, as the floating window sees the pointer: its own pixels, far off its edge.
    let h = header_of(&f, target);
    let to = zonus_ui::Point::new(h.x + 100.0 - 1600.0, h.y + 50.0 - 900.0);
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    let hover = f
        .app
        .mixer
        .cable
        .as_ref()
        .and_then(|c| c.hover.as_ref().map(|h| h.0));
    assert_eq!(
        hover,
        Some(target),
        "the header under the pointer, across windows"
    );
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let sends = f.app.session.project.sends(track);
    assert_eq!(
        sends.last().map(|s| s.target),
        Some(target),
        "the send was made"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn every_cable_pulled_in_a_row_shows_over_the_screen() {
    use zonus_ui::OverlayChange;
    let Some((dir, mut f, track, o)) = fixture("cable-again") else {
        return;
    };
    let target = free_target(&f, track);
    let to = header_of(&f, target);
    // The project changes with each drop; the same strip can pull a cable again.
    for attempt in 0..4 {
        let from = at(&f, o, track, MixerSlot::SendsPad);
        let _ = f.h.ui.take_screen_overlay_change();
        f.h.press(zonus_ui::PointerButton::Primary, from);
        f.deliver();
        f.h.move_to(to);
        f.deliver();
        assert!(f.h.ui.screen_overlay_shown(), "attempt {attempt}: shown");
        assert_eq!(
            f.h.ui.take_screen_overlay_change(),
            Some(OverlayChange::Show),
            "attempt {attempt}"
        );
        f.h.release(zonus_ui::PointerButton::Primary, to);
        f.deliver();
        assert!(!f.h.ui.screen_overlay_shown(), "attempt {attempt}: hidden");
        assert_eq!(
            f.h.ui.take_screen_overlay_change(),
            Some(OverlayChange::Hide),
            "attempt {attempt}"
        );
        f.command(commands::UNDO);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A send's level dragged at its position while rolling writes its Touch lane (C++
/// `MixerViewSends`' `automationTouch` / `automationSample` on `sendGainKey`): the pass opens on
/// the first real move, not the press, and closes before the release commits.
#[test]
fn a_send_level_dragged_while_rolling_writes_its_touch_lane() {
    use zonus_model::automation_curve::AutomationPoint;
    use zonus_model::automation_target::{AutoMode, send_gain_key};
    let Some((dir, mut f, track, o)) = fixture("mixer-send-write") else {
        return;
    };
    let target = f.app.session.project.sends(track)[0].target;
    let p = &mut f.app.session.project;
    let lane = p.add_automation_lane(track, &send_gain_key(target));
    p.set_automation_points(lane, vec![AutomationPoint::new(0, 0.5)]);
    p.set_automation_mode(lane, AutoMode::Touch);
    let t = f.app.audio.transport().clone();
    let rate = t.sample_rate().max(1.0) as i64;
    t.set_position(rate);
    t.play();
    let at0 = at(&f, o, track, MixerSlot::Send(0));
    f.h.press(zonus_ui::PointerButton::Primary, at0);
    f.deliver();
    assert!(
        !f.app.session.project.is_writing_automation(lane),
        "a press is not a touch"
    );
    let up = zonus_ui::Point::new(at0.x, at0.y - 20.0);
    f.h.move_to(up);
    f.deliver();
    assert!(
        f.app.session.project.is_writing_automation(lane),
        "the move opened a pass"
    );
    let first = f.app.mixer.held_send.expect("held").2;
    t.set_position(2 * rate);
    let up = zonus_ui::Point::new(at0.x, at0.y - 21.0);
    f.h.move_to(up);
    f.deliver();
    let held = f.app.mixer.held_send.expect("held").2;
    f.h.release(zonus_ui::PointerButton::Primary, up);
    f.deliver();
    let p = &f.app.session.project;
    assert!(
        !p.is_writing_automation(lane),
        "Touch closed at the release"
    );
    let c = p.automation_curve(lane);
    for (pos, want) in [(rate, first), (2 * rate, held)] {
        let got = c.value_at(pos);
        assert!(
            (got - f64::from(want)).abs() < 1e-4,
            "the hand is in the envelope at {pos}: {got} vs {want}"
        );
    }
    t.stop();
    let _ = std::fs::remove_dir_all(dir);
}
