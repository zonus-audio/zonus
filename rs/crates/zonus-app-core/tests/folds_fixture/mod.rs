//! The take-folder fixture the fold tests share.

#![allow(dead_code)]

use zonus_app_core::arrangement::Arrangement;
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::schema::key;
use zonus_model::timeline::CompSegment;

pub const SR: i64 = 48000;

/// At 120 BPM (56 px a second): a comp from 1 s to 5 s with two takes of a 10 s file, A on row 0
/// and B on row 1 slid a second later; A plays 1-3 s and B 3-5 s.
pub struct Fx {
    pub p: Project,
    pub v: ViewState,
    pub a: Arrangement,
    pub cg: Uuid,
    pub take_a: Uuid,
    pub take_b: Uuid,
}

pub fn fx() -> Fx {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    let t = p.add_track("Vocal", Uuid::nil());
    let cg = p.add_comp_group(t, SR, 4 * SR);
    let take_a = p.add_take(cg, "a.wav", 0, 10 * SR, "Take A", 0);
    let take_b = p.add_take(cg, "b.wav", 0, 10 * SR, "Take B", 1);
    for (take, media) in [(take_a, "a.wav"), (take_b, "b.wav")] {
        p.graph_mut().set(take, key::MEDIA, media);
        p.note_media_length(media, Some(10 * SR));
    }
    p.set_take_edit(take_b, SR, 0, 0);
    let seg = |from, to, lane| CompSegment { from, to, lane };
    p.set_comp_segments(cg, &[seg(SR, 3 * SR, 0), seg(3 * SR, 5 * SR, 1)]);
    let mut v = ViewState::default();
    v.set_meter_map(p.meter_map());
    let mut a = Arrangement::default();
    a.refresh(&p, &v);
    a.set_size(&v, 800.0, 600.0);
    Fx {
        p,
        v,
        a,
        cg,
        take_a,
        take_b,
    }
}
