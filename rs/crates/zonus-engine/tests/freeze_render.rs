//! A freeze rendered from the live handle (C++ `MainComponent::toggleFreezeTrack`'s render): the
//! track's own content range, through an offline build of the whole project whose devices hold the
//! state the PLAYING ones hold -- a plug-in's own change, which no box records, included -- while
//! the live engine plays on.

use zonus_engine::freeze::sounding_span;
use zonus_model::plugin::PluginRef;
use zonus_plugin_api::fake::GAIN;

use crate::devices_fixture;
use devices_fixture::*;

/// A live rig playing the fixture's project with a hosted fake gain on its track; the device box.
fn rig_with_gain(
    name: &str,
) -> (
    LiveRig,
    zonus_model::project::Project,
    zonus_box::Uuid,
    zonus_box::Uuid,
) {
    let (mut p, t) = project(name);
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    rig.play(1);
    p.set_device_runtime(Some(Box::new(rig.handle.running_devices())));
    (rig, p, t, d)
}

#[test]
fn a_freeze_renders_through_the_state_the_playing_device_holds() {
    let (mut rig, mut p, t, d) = rig_with_gain("freeze-state");
    // The plug-in's own GUI turns it down: the instance knows, the box does not.
    rig.handle
        .devices_mut()
        .unwrap()
        .get_mut(d)
        .unwrap()
        .instance_mut()
        .unwrap()
        .set_param(GAIN, 0.25);
    let (audio, start) = rig
        .handle
        .render_track_freeze(&mut p, t, 2 * BLOCK as i64, &mut |_| true)
        .expect("renders")
        .expect("sounds");
    let got = (audio.num_channels(), audio.num_samples(), start);
    assert_eq!(
        got,
        (2, LEN, 0),
        "two channels, the clip's length, from its start"
    );
    for i in [0, LEN / 2, LEN - 1] {
        let v = (audio.channel(0)[i], audio.channel(1)[i]);
        assert!(
            (v.0 - 0.125).abs() < 1e-6 && (v.1 - 0.125).abs() < 1e-6,
            "sample {i}: {v:?}, want 0.5 * 0.25 -- the playing instance's gain"
        );
    }
    assert_eq!(
        sounding_span(&audio, 1e-5).length,
        LEN,
        "trimmed to what sounds: no tail of silence"
    );
    rig.handle.transport().play();
    let live = rig.play(2);
    assert!(
        live.iter().any(|s| (s - 0.125).abs() < 1e-6),
        "and the live engine plays on, through the same turned-down instance: {:?}",
        &live[live.len() - 4..]
    );
}

#[test]
fn a_freeze_starts_at_the_tracks_own_first_sound() {
    let (mut rig, mut p, t, _) = rig_with_gain("freeze-range");
    let clip = p.clip_ids(t)[0];
    p.move_clip(clip, 4 * BLOCK as i64);
    rig.handle.rebuild(&mut p).unwrap();
    let (audio, start) = rig
        .handle
        .render_track_freeze(&mut p, t, BLOCK as i64, &mut |_| true)
        .unwrap()
        .unwrap();
    assert_eq!(
        (start, audio.num_samples()),
        (4 * BLOCK as i64, LEN),
        "the capture starts at the clip, not at zero"
    );
}

#[test]
fn a_freeze_says_why_it_cannot_and_a_cancel_returns_nothing() {
    let (mut rig, mut p, t, _) = rig_with_gain("freeze-refusals");
    let master = p.master_track().unwrap();
    let e = rig
        .handle
        .render_track_freeze(&mut p, master, 0, &mut |_| true)
        .unwrap_err();
    assert!(e.contains("master"), "the master: {e}");
    let empty = p.add_track("Empty", zonus_box::Uuid::nil());
    let e = rig
        .handle
        .render_track_freeze(&mut p, empty, 0, &mut |_| true)
        .unwrap_err();
    assert!(e.contains("nothing on it"), "an empty track: {e}");
    let r = rig
        .handle
        .render_track_freeze(&mut p, t, 0, &mut |_| false)
        .unwrap();
    assert!(r.is_none(), "cancelled");
}

/// A freeze of a STREAMED project, beside live playback: the offline build reads its own sources
/// blocking, so the capture is the whole track, while the live engine's sources keep their
/// asynchronous reads -- a miss there is silence and a request, never a disk read on the audio
/// thread. (A process-wide offline switch turned the live ones synchronous for the render's
/// length, and let one render's end turn another's off.)
#[test]
fn a_freeze_of_a_streamed_project_reads_blocking_and_the_live_sources_do_not() {
    let (mut p, t) = project("freeze-streamed");
    let mut rig = live_rig(FakeFactory::default());
    rig.handle
        .set_stream_media(Some(zonus_engine::runtime_clips::StreamMedia {
            read_ahead: std::sync::Arc::new(zonus_media::source::ReadAhead::start()),
            window_frames: 1024, // the clip is eight windows; one is read at open
            blocking_reads: false,
        }));
    rig.handle.rebuild(&mut p).unwrap();
    let media = p
        .graph()
        .get_box(p.clip_ids(t)[0])
        .unwrap()
        .get(zonus_model::schema::key::MEDIA)
        .to_text();
    let live = rig.handle.kept_source(&p, &media).expect("the live source");

    let (audio, _) = rig
        .handle
        .render_track_freeze(&mut p, t, 0, &mut |_| true)
        .unwrap()
        .expect("sounds");
    let quiet = audio.channel(0).iter().filter(|v| v.abs() < 0.4).count();
    assert!(
        audio.num_samples() == LEN && quiet == 0,
        "the capture is the whole clip at its level: {} samples, {quiet} not",
        audio.num_samples()
    );
    assert_eq!(
        live.sample(0, (LEN - 10) as i64),
        0.0,
        "the live source, asked for a window it does not hold, answers silence at once"
    );
}
