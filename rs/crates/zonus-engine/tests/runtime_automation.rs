//! The envelopes of a project reach the tracks the engine plays (C++ `reconcileAutomation`): a
//! volume lane in force becomes the track's gain, a switched-off or empty one does not, and the
//! curve heard is the one drawn. The signal is DC, so every sample IS the gain applied to it.

use zonus_box::Uuid;
use zonus_engine::audio_clip::AudioClip;
use zonus_engine::automation::Target;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::runtime::{BuildOptions, build_tracks};
use zonus_model::automation_curve::AutomationPoint;
use zonus_model::project::Project;
use zonus_model::schema::key;
use zonus_plugin_api::EventList;

const SR: f64 = 48000.0;
const BLOCK: usize = 512;

fn pt(pos: i64, value: f64) -> AutomationPoint {
    AutomationPoint::new(pos, value)
}

#[test]
fn a_volume_lane_in_force_plays_as_the_tracks_gain() {
    let mut p = Project::new();
    p.set_sample_rate(SR);
    let t = p.add_track("Vox", Uuid::nil());
    let volume = p.add_automation_lane(t, key::GAIN);
    let span = 8 * BLOCK as i64;
    p.set_automation_points(volume, vec![pt(0, 1.0), pt(span, 0.25)]);
    // A pan lane switched off and an empty width lane drive nothing.
    let pan = p.add_automation_lane(t, key::PAN);
    p.set_automation_points(pan, vec![pt(0, -1.0)]);
    p.set_automation_enabled(pan, false);
    let width = p.add_automation_lane(t, key::WIDTH);
    p.set_automation_points(width, Vec::new());

    let opts = BuildOptions {
        sample_rate: SR,
        block: BLOCK,
        final_quality: false,
    };
    let mut tracks = build_tracks(&mut p, &opts);
    let track = tracks.iter_mut().find(|x| x.box_id() == t).unwrap();
    let targets: Vec<Target> = track.automation().iter().map(|b| b.target).collect();
    assert_eq!(targets, [Target::TrackGain]);

    track.add_clip(AudioClip::from_channels(
        "dc",
        vec![vec![1.0; 16 * BLOCK]; 2],
        0,
    ));
    let mut midi = EventList::with_capacity(8);
    let mut out = Vec::new();
    for b in 0..8 {
        let start = (b * BLOCK) as i64;
        track.resolve_automation(start, BLOCK, false, true);
        let mut buf = AudioBuffer::new(2, BLOCK);
        track.process(&mut buf, BLOCK, &mut midi, start, true);
        out.extend_from_slice(buf.channel(0));
    }
    let curve = p.automation_curve(volume);
    for i in [0usize, BLOCK, 3 * BLOCK + 7, 8 * BLOCK - 1] {
        // Equal-power pan at the centre scales a channel by its law; compare against the curve
        // through the first sample's ratio, which is the law alone.
        let law = out[0] / curve.value_at(0) as f32;
        let want = law * curve.value_at(i as i64) as f32;
        assert!(
            (out[i] - want).abs() < 1e-4,
            "sample {i}: {} heard, {want} drawn",
            out[i]
        );
    }
    assert!(out[8 * BLOCK - 1] < out[0] * 0.3, "it fell towards 0.25");
}
