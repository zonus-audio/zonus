//! Tracks mute or solo keeps silent are greyed in the lanes, the headers and the mixer.
//! `ZONUS_MIXER_SNAPSHOT=<file.ppm>` also renders the window, for a look.

use super::headers::slot_rect;
use super::mixer::{snapshot_if_asked, tall};
use super::*;
use zonus_app_core::meter_style::MeterConfig;
use zonus_app_core::track_slots::Slot;
use zonus_box::Uuid;

/// The names greyed in the headers, the lanes' count, and the names greyed in the mixer.
fn greyed(f: &mut Fixture) -> (Vec<String>, usize, Vec<String>) {
    let headers = f.app.arrangement.headers(&f.app.view);
    let lanes = (f.app.arrangement).lanes_scene(&f.app.session.project, &f.app.view);
    let a = &f.app;
    let mixer = (a.mixer).scene(&a.view, &a.metering, MeterConfig::default(), None);
    (
        (headers.rows.iter().filter(|r| r.silenced))
            .map(|r| r.name.clone())
            .collect(),
        lanes.silenced.len(),
        (mixer.strips.iter().filter(|s| s.silenced))
            .map(|s| s.name.clone())
            .collect(),
    )
}

#[test]
fn a_click_on_mute_or_solo_greys_the_silent_tracks_everywhere() {
    let mut f = Fixture::new();
    let p = &mut f.app.session.project;
    for t in p.tracks() {
        if p.track_name(t) != "Master" {
            p.remove_track(t);
        }
    }
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    p.add_track("C", Uuid::nil());
    for t in [a, b] {
        let clip = zonus_model::project::ClipInput {
            name: "Clip".into(),
            length: 192_000,
            source_rate: 48000.0,
            media: "none.wav".into(),
            ..Default::default()
        };
        p.add_clip(t, &clip, "/nowhere/none.wav");
    }
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    assert_eq!(greyed(&mut f), (vec![], 0, vec![]));

    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap().origin();
    let click = |f: &mut Fixture, slot| {
        let r = slot_rect(f, a, slot);
        let at = zonus_ui::Point::new(o.x + (r.x + r.w / 2) as f32, o.y + (r.y + r.h / 2) as f32);
        f.h.advance(std::time::Duration::from_millis(600));
        f.h.click(at);
        f.deliver();
    };
    let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    click(&mut f, Slot::Mute);
    snapshot_if_asked(&mut f, "-muted");
    assert_eq!(greyed(&mut f), (names(&["A"]), 1, names(&["A"])));
    click(&mut f, Slot::Mute);
    assert_eq!(greyed(&mut f), (vec![], 0, vec![]));
    click(&mut f, Slot::Solo);
    snapshot_if_asked(&mut f, "-solo");
    // Drawn: the lanes' ground at half strength over each silent track's lane.
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let ground = f.h.ui.theme().colour(
        zonus_app_ui::theme::tokens::LANE,
        zonus_ui::WidgetState::default(),
    );
    let veil: zonus_ui::Paint = ground.with_alpha(128).into();
    let veils = (f.h.ui.display_list(lanes).unwrap().items().iter())
        .filter(|p| matches!(p, zonus_ui::Primitive::Rect { fill, .. } if *fill == veil))
        .count();
    assert_eq!(veils, 2, "B's and C's lanes");
    assert_eq!(greyed(&mut f), (names(&["B", "C"]), 2, names(&["B", "C"])));
    click(&mut f, Slot::Solo);
    assert_eq!(greyed(&mut f), (vec![], 0, vec![]));
}
