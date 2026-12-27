//! A VCA member's second mark and the slot's dB (C++ `MixerVcaMark.h`, the slot in
//! `MixerViewPaint.cpp`): the heard level is the fader times every VCA above it, nested ones
//! multiplied, a dragged VCA fader counted live.

use zonus_app_core::vca_mark::{VcaNodes, heard_gain, slot_db};
use zonus_box::Uuid;
use zonus_model::project::Project;

#[test]
fn a_mark_shows_where_the_vcas_put_the_level_and_none_when_they_leave_it_where_the_cap_is() {
    assert_eq!(heard_gain(0.8, 1.0), None);
    assert_eq!(heard_gain(0.8, 1.004), None, "under a twentieth of a dB");
    assert_eq!(heard_gain(0.8, 0.5), Some(0.4));
    assert_eq!(
        heard_gain(0.8, 0.0),
        Some(0.0),
        "pulled all the way down: at the bottom"
    );
    assert_eq!(slot_db(1.0), None);
    assert_eq!(slot_db(0.5).as_deref(), Some("-6.0"));
}

#[test]
fn nested_vcas_multiply_and_a_dragged_one_counts_at_its_live_gain() {
    let mut p = Project::new();
    p.ensure_master_track();
    let kick = p.add_track("Kick", Uuid::nil());
    let drums = p.add_vca_track("Drums");
    let mix = p.add_vca_track("Mix");
    p.assign_to_vca(kick, drums);
    p.assign_to_vca(drums, mix);
    p.set_track_gain(drums, 0.5);
    p.set_track_gain(mix, 0.5);
    let n = VcaNodes::of(&p);
    let c = n.contribution(kick, None);
    println!("kick: {c:?}");
    assert!((c.gain - 0.25).abs() < 1e-6, "0.5 × 0.5");
    assert_eq!(
        n.contribution(mix, None).gain,
        1.0,
        "nothing above the top group"
    );
    // Mix held at unity while it is dragged: the kick hears Drums alone.
    assert!((n.contribution(kick, Some((mix, 1.0))).gain - 0.5).abs() < 1e-6);
    // A plain track held moves no one.
    assert!((n.contribution(kick, Some((kick, 1.0))).gain - 0.25).abs() < 1e-6);
}
