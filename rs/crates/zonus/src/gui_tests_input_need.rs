//! An input on another device than the output is opened only while a track wants input (C++
//! `reopenInputPool` on `onInputNeedChanged`): none at start, the microphone opened when a track
//! is armed, kept while one monitors, closed when none does.

use std::sync::Arc;

use super::*;
use crate::gui::audio_settings::Io;

#[test]
fn the_input_device_opens_only_while_a_track_wants_input() {
    let mut f = Fixture::with_device(FakeDevice::interface("speakers", 0, 2));
    let both = FakeAudioBackend::new(vec![
        FakeDevice::interface("speakers", 0, 2),
        FakeDevice::interface("mic", 2, 0),
    ]);
    f.app.settings_ui.audio.io = Some(Io {
        audio: vec![Arc::new(both)],
        midi: None,
    });
    f.app.audio_settings.output_device = "speakers".into();
    f.app.audio_settings.input_device = "mic".into();
    let open = |f: &Fixture| -> Vec<String> {
        (f.app.audio.handle.satellite_inputs())
            .map(|s| s.name.clone())
            .collect()
    };
    f.app.open_satellites();
    assert!(open(&f).is_empty(), "nothing wants input: {:?}", open(&f));

    let track = f
        .app
        .session
        .project
        .add_track("Vox", zonus_box::Uuid::nil());
    f.app.session.project.set_track_armed(track, true);
    f.app.follow_input_need();
    assert_eq!(open(&f), ["mic"], "armed: the microphone opened");

    f.app.session.project.set_track_monitoring(track, true);
    f.app.session.project.set_track_armed(track, false);
    f.app.follow_input_need();
    assert_eq!(open(&f), ["mic"], "monitoring still wants it");

    f.app.session.project.set_track_monitoring(track, false);
    f.app.follow_input_need();
    assert!(open(&f).is_empty(), "none wants it: closed {:?}", open(&f));
}
