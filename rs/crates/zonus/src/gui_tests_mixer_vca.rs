//! The mixer's VCA marks driven as the app is (lane J): the routing corpus's VCA sits at -6 dB with
//! Kid 1 and Kid 2 in it, so their faders carry a second mark 6 dB under the cap and their slots
//! say so; a VCA fader held at unity takes the marks away before the release writes it.

use super::*;
use zonus_app_core::meter_style::MeterConfig;

use super::mixer::{snapshot_if_asked, tall};

#[test]
fn a_vca_members_fader_shows_what_is_heard_and_its_slot_the_groups_db() {
    let Some((dir, copy)) = corpus_copy("routing.zproj", "mixer-vca") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    snapshot_if_asked(&mut f, "-vca");
    let p = &f.app.session.project;
    let vca = p
        .tracks()
        .into_iter()
        .find(|t| p.caps(*t).is_some_and(|c| c.is_vca()))
        .expect("the corpus's VCA");
    let scene = |f: &Fixture, held| {
        f.app
            .mixer
            .scene(&f.app.view, &f.app.metering, MeterConfig::default(), held)
    };
    let s = scene(&f, None);
    let members: Vec<_> = s
        .strips
        .iter()
        .filter(|d| d.fader.heard.is_some())
        .map(|d| (d.name.clone(), d.vca_label.clone()))
        .collect();
    println!("marked: {members:?}");
    assert_eq!(members.len(), 2, "Kid 1 and Kid 2");
    assert!(
        members.iter().all(|(_, l)| l
            .as_ref()
            .is_some_and(|(t, lit)| *lit && t.ends_with("-6.0"))),
        "each slot names the group and its -6 dB"
    );
    let kid = s.strips.iter().find(|d| d.fader.heard.is_some()).unwrap();
    let (_, r) = f
        .app
        .mixer
        .placed()
        .into_iter()
        .find(|(st, _)| st.id == kid.id)
        .expect("the strip");
    let fader = zonus_ui::Rect::new(
        r.fader.x as f32,
        r.fader.y as f32,
        r.fader.w as f32,
        r.fader.h as f32,
    );
    let l = zonus_ui::fader_layout(fader, kid.fader.proportion, kid.fader.heard);
    let (cap, mark) = (l.cap, l.second.expect("a second mark").mark);
    assert!(
        mark.y > cap.y,
        "heard under the cap: cap {} mark {}",
        cap.y,
        mark.y
    );
    // The VCA's fader held at unity: nothing above the members moves them, so no mark.
    let held = scene(
        &f,
        Some((vca, zonus_app_core::mixer::MixerSlot::Fader, 1.0)),
    );
    assert!(
        held.strips.iter().all(|d| d.fader.heard.is_none()),
        "the members follow the held VCA fader"
    );
    let _ = std::fs::remove_dir_all(dir);
}
