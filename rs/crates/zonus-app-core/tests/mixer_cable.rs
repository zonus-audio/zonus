//! A send cable pulled from a strip and dropped on one (C++ `MixerViewCable.cpp`): which strip is
//! under the pointer, every strip saying at once whether it takes the cable, and the drop making
//! the send.

use zonus_app_core::meter_style::MeterConfig;
use zonus_app_core::metering_state::MeteringState;
use zonus_app_core::mixer::Mixer;
use zonus_app_core::send_cable::{CableDrag, Source};
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::project::Project;

fn fx() -> (Project, ViewState, Mixer, Uuid, Uuid, Uuid) {
    let mut p = Project::new();
    p.ensure_master_track();
    let vox = p.add_track("Vox", Uuid::nil());
    let verb = p.add_track("Verb", Uuid::nil());
    let vca = p.add_vca_track("Group");
    let v = ViewState::default();
    let mut m = Mixer::default();
    m.refresh(&p, &v);
    m.set_size(800, 500);
    (p, v, m, vox, verb, vca)
}

#[test]
fn the_strip_under_the_pointer_is_a_tracks_never_the_masters() {
    let (_, _, m, vox, verb, _) = fx();
    assert_eq!(m.strip_track_at(10, 300), Some(vox));
    assert_eq!(m.strip_track_at(104 + 10, 300), Some(verb));
    assert_eq!(
        m.strip_track_at(790, 300),
        None,
        "the master's column takes no cable"
    );
    assert_eq!(m.strip_track_at(10, 5), None, "the header band");
}

#[test]
fn every_strip_says_whether_it_takes_the_cable_and_the_hovered_one_says_what() {
    let (mut p, v, mut m, vox, verb, _) = fx();
    let mut c = CableDrag::arm(&p, Source::pulled_from(vox, false, &[]), 50.0, 120.0);
    assert!(!c.drag_to(&p, 52.0, 121.0, None), "inside the slack");
    assert!(c.drag_to(&p, 150.0, 300.0, m.strip_track_at(150, 300)));
    m.cable = Some(c.clone());
    let scene = m.scene(&v, &MeteringState::default(), MeterConfig::default(), None);
    let cable = scene.cable.expect("in the air");
    println!("{cable:?}");
    let target = |x: f32| cable.targets.iter().find(|t| t.x == x).copied().unwrap();
    let (own, theirs, group) = (target(0.0), target(104.0), target(208.0));
    assert!(!own.allowed, "not to itself");
    assert!(theirs.allowed && theirs.hovered);
    assert!(!group.allowed, "a VCA takes no send");
    assert_eq!(
        (theirs.y, theirs.width, theirs.height),
        (20.0, 104.0, 480.0)
    );
    assert_eq!(
        cable.label.as_deref(),
        Some(c.source.label(&p, verb).as_str())
    );
    assert_eq!(c.source.drop_on(&mut p, verb, false), 1);
    assert_eq!(p.sends(vox)[0].target, verb);
}
