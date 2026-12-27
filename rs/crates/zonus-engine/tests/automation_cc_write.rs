//! A lane written by a hardware knob (`Tests_AutomationWrite`'s "a lane written by a hardware
//! knob"): a lane names the controller that writes it, the runtime track captures that controller
//! from the track's MIDI routing, and the frame's pump turns a turn of the knob into a write pass in
//! the lane's own units, committed by the stop.

use zonus_engine::live_midi::CONTROL_SURFACE;
use zonus_engine::runtime::{BuildOptions, build_tracks};
use zonus_model::automation_target::AutoMode;
use zonus_model::schema::key;

use crate::devices_fixture;
use devices_fixture::*;

#[test]
fn a_turn_of_the_knob_opens_a_pass_and_the_stop_commits_it() {
    let (mut p, t) = project("cc-write");
    p.set_track_midi_source(t, CONTROL_SURFACE);
    let lane = p.add_automation_lane(t, key::PAN);
    assert_eq!(
        p.automation_source_cc(lane),
        -1,
        "a lane starts bound to no controller"
    );
    p.set_automation_source_cc(lane, 74);
    assert_eq!(p.automation_source_cc(lane), 74);
    p.set_automation_mode(lane, AutoMode::Touch);

    let opts = BuildOptions {
        sample_rate: SR,
        block: BLOCK,
        final_quality: false,
    };
    let built = build_tracks(&mut p, &opts);
    assert!(
        built
            .iter()
            .find(|x| x.box_id() == t)
            .unwrap()
            .has_cc_captures(),
        "the runtime track knows a lane is listening for a controller"
    );

    let mut rig = live_rig(FakeFactory::default());
    let cs = rig.handle.virtual_midi_source(CONTROL_SURFACE).unwrap();
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    let pump = |rig: &mut LiveRig, p: &mut zonus_model::project::Project, blocks: usize| {
        for _ in 0..blocks {
            rig.play(1);
            let (pos, rolling) = (
                rig.handle.transport().position(),
                rig.handle.transport().is_playing(),
            );
            rig.handle.pump_cc_writes(p, pos, rolling);
        }
    };
    pump(&mut rig, &mut p, 2);
    assert!(
        !p.is_writing_automation(lane),
        "nothing is written while the knob is still"
    );

    // Turn it: pan's range is -1..1, so 127 is hard right.
    let now = (2.0 * BLOCK as f64 / SR * 1.0e9) as u64;
    assert!(rig.handle.inject_midi(cs, now, &[0xb0, 74, 127]));
    pump(&mut rig, &mut p, 2);
    assert!(
        p.is_writing_automation(lane),
        "a turn of the knob opens a write pass"
    );
    let written = p.open_write_points(lane).to_vec();
    assert!(!written.is_empty(), "points are being recorded");
    let last = written.last().unwrap().value;
    assert!(
        last > 0.9,
        "at the knob's value in the lane's own units: {last}"
    );

    rig.handle.transport().stop();
    let pos = rig.handle.transport().position();
    rig.handle.pump_cc_writes(&mut p, pos, false);
    assert!(!p.is_writing_automation(lane), "stopping commits the pass");
    assert!(
        !p.automation_points(lane).is_empty(),
        "what was turned is in the envelope"
    );
}
