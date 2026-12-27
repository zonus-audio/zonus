//! The cue mix driven as the app is (lane J): a strip's menu makes Reverb bus the mixer's master;
//! the bus takes the master column; Kid 1's fader is its send, heard while held and written once,
//! the track's own gain untouched; Folder, not in the mix, joins it pre-fader when its fader is let
//! go; the mixer's menu goes back to the main mix.

use super::*;
use crate::gui::mixer::{fader_gain_at, fader_pos};
use zonus_app_core::mixer_cue::StripCue;
use zonus_box::Uuid;

use super::mixer::{snapshot_if_asked, tall};

fn track(f: &Fixture, name: &str) -> Uuid {
    let p = &f.app.session.project;
    p.tracks()
        .into_iter()
        .find(|t| p.track_name(*t) == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

/// Where `id`'s strip's fader puts `gain`, in the window.
fn fader_at(f: &Fixture, o: zonus_ui::Point, id: Uuid, gain: f32) -> zonus_ui::Point {
    let (_, r) = f
        .app
        .mixer
        .placed()
        .into_iter()
        .find(|(s, _)| s.id == id)
        .expect("the strip");
    zonus_ui::Point::new(
        o.x + r.fader.x as f32 + r.fader.w as f32 * 0.66,
        o.y + fader_pos(r.fader, gain).round(),
    )
}

#[test]
fn a_cue_mix_puts_the_bus_in_the_master_column_and_the_faders_on_its_sends() {
    let Some((dir, copy)) = corpus_copy("routing.zproj", "mixer-cue") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let mixer = f.app.views[0].1.mixer.as_ref().map(|m| m.view).unwrap();
    let o = f.h.ui.rect(mixer).unwrap().origin();
    let (bus, kid, folder) = (
        track(&f, "Reverb bus"),
        track(&f, "Kid 1"),
        track(&f, "Folder"),
    );

    // The bus strip's menu: "Mix into Reverb bus".
    let (_, r) = f
        .app
        .mixer
        .placed()
        .into_iter()
        .find(|(s, _)| s.id == bus)
        .unwrap();
    f.h.right_click(zonus_ui::Point::new(
        o.x + (r.name.x + r.name.w / 2) as f32,
        o.y + (r.name.y + r.name.h / 2) as f32,
    ));
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Mix into Reverb bus"));
    f.deliver();
    assert_eq!(f.app.mixer.cue_bus(), Some(bus), "the mix is up");
    assert_eq!(
        f.app.mixer.master.as_ref().map(|m| m.id),
        Some(bus),
        "the master column"
    );
    assert!(
        f.app.mixer.strips.iter().all(|s| s.id != bus),
        "and no strip of its own"
    );
    snapshot_if_asked(&mut f, "-cue");

    // Kid 1 sends -6 dB into the bus: its fader shows that, not the track's 0 dB.
    let scene = f.app.mixer.scene(
        &f.app.view,
        &f.app.metering,
        zonus_app_core::meter_style::MeterConfig::default(),
        None,
    );
    let k = scene.strips.iter().find(|s| s.id == kid).unwrap();
    println!("Kid 1 shows {} ({:?})", k.gain_label, k.cue);
    assert_eq!(k.gain_label, "-6.0 dB");
    assert_eq!(
        k.cue,
        Some(StripCue::Send {
            tap: Some("post".into())
        })
    );
    let f_draw = scene.strips.iter().find(|s| s.id == folder).unwrap();
    assert_eq!(
        f_draw.cue,
        Some(StripCue::Send { tap: None }),
        "Folder: not in the mix"
    );

    // Kid 1's fader dragged to 0 dB: heard while held, written to the send once.
    let track_gain = f.app.session.project.track_gain(kid);
    let (from, to) = (fader_at(&f, o, kid, 0.5), fader_at(&f, o, kid, 1.0));
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    let index = zonus_model::cue::send_index_into(&f.app.session.project, kid, bus) as usize;
    let heard = f
        .app
        .audio
        .handle
        .track_params(kid)
        .map(|t| t.send_live(index).0)
        .expect("a playing track");
    assert_eq!(
        f.app.session.project.sends(kid)[index].gain,
        0.5,
        "not written while held"
    );
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let sent = f.app.session.project.sends(kid)[index].gain;
    println!("held {heard:?}, written {sent}");
    assert_eq!(heard, Some(sent), "heard what is written");
    assert!((sent - 1.0).abs() < 0.05, "near 0 dB: {sent}");
    assert_eq!(
        f.app.session.project.track_gain(kid),
        track_gain,
        "the track's own gain untouched"
    );

    // Folder joins the mix when its fader is let go: a pre-fader send at that level.
    let (from, to) = (fader_at(&f, o, folder, 0.0), fader_at(&f, o, folder, 0.5));
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let s = f
        .app
        .session
        .project
        .sends(folder)
        .into_iter()
        .find(|s| s.target == bus)
        .expect("joined");
    let want = {
        let (_, r) = f
            .app
            .mixer
            .placed()
            .into_iter()
            .find(|(s, _)| s.id == folder)
            .unwrap();
        fader_gain_at(r.fader, to.y - o.y)
    };
    println!("Folder joined at {} (want {want}), tap {}", s.gain, s.tap);
    assert!(
        (s.gain - want).abs() < 1e-4 && s.tap == 1,
        "at its level, pre-fader"
    );

    // The bus's own pan, in the master column where the correlation was: a knob, turned upwards.
    let (_, mr) = f
        .app
        .mixer
        .placed()
        .into_iter()
        .find(|(s, _)| s.id == bus)
        .expect("the bus's column");
    let k = zonus_app_core::mixer_cue::cue_pan_rect(&mr, f.app.mixer.skin.metrics.pan_h);
    println!("the bus's pan knob: {k:?}");
    assert!(k.w >= 20, "large enough to grab");
    let at = zonus_ui::Point::new(o.x + (k.x + k.w / 2) as f32, o.y + (k.y + k.h / 2) as f32);
    let up = zonus_ui::Point::new(at.x, at.y - 30.0);
    f.h.press(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    f.h.move_to(up);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, up);
    f.deliver();
    let pan = f.app.session.project.track_pan(bus);
    println!("bus pan {pan}");
    assert!(pan > 0.3, "turned right: {pan}");

    // The bus's read-outs under its fader: its gain and its pan, each typed into.
    let scene = f.app.mixer.scene(
        &f.app.view,
        &f.app.metering,
        zonus_app_core::meter_style::MeterConfig::default(),
        None,
    );
    let col = scene.strips.iter().find(|s| s.id == bus).unwrap();
    println!(
        "the bus's read-outs: {} | {:?}",
        col.gain_label, col.pan_label
    );
    assert_eq!(
        col.pan_label.as_deref(),
        Some("R50"),
        "its pan, as a strip's"
    );
    let (gain_ro, pan_ro) = zonus_app_core::mixer::readout_halves(mr.readouts, true);
    let mid = |r: zonus_app_core::geometry::Rect| {
        zonus_ui::Point::new(o.x + (r.x + r.w / 2) as f32, o.y + (r.y + r.h / 2) as f32)
    };
    // A real click wobbles: a pixel between the press and the release is still a click.
    f.h.press(zonus_ui::PointerButton::Primary, mid(gain_ro));
    f.deliver();
    let wobble = zonus_ui::Point::new(mid(gain_ro).x + 1.0, mid(gain_ro).y + 1.0);
    f.h.move_to(wobble);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, wobble);
    f.deliver();
    assert!(f.app.mixer_typing.is_some(), "the gain's field is open");
    f.h.type_text("-3");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let g = f.app.session.project.track_gain(bus);
    assert!(
        (20.0 * g.log10() + 3.0).abs() < 0.01,
        "the bus at -3 dB: {g}"
    );
    f.h.click(mid(pan_ro));
    f.deliver();
    assert!(f.app.mixer_typing.is_some(), "the pan's field is open");
    f.h.type_text("L20");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let pan = f.app.session.project.track_pan(bus);
    assert!((pan + 0.2).abs() < 1e-4, "the bus at L20: {pan}");

    // The mixer's menu: back to the main mix.
    f.h.right_click(zonus_ui::Point::new(o.x + 4.0, o.y + 4.0));
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Back to main mix"));
    f.deliver();
    assert_eq!(f.app.mixer.cue_bus(), None);
    assert!(
        f.app.mixer.strips.iter().any(|s| s.id == bus),
        "the bus is a strip again"
    );
    let _ = std::fs::remove_dir_all(dir);
}
