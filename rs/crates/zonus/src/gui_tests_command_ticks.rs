//! The ticks beside the toggles the view and the transport do not own (C++ `getCommandInfo`'s
//! `setTicked`): the selected track's Mute, Solo, Freeze, Solo Safe, Arm, Monitor and Master
//! Send, the monitor's Mono and Dim -- which their commands now also switch -- and Record Macro
//! while a macro is recorded.

use super::*;
use zonus_box::Uuid;

fn tick(f: &Fixture, id: CommandId) -> Option<bool> {
    (f.app.ticked())(id)
}

#[test]
fn the_selected_tracks_switches_tick_their_commands() {
    let mut f = Fixture::new();
    let track = f.app.session.project.add_track("Vox", Uuid::nil());
    assert_eq!(
        tick(&f, commands::MUTE_SELECTED_TRACK),
        None,
        "no track selected: no tick"
    );
    f.app.view.select_track(Some(track));
    let all = [
        commands::MUTE_SELECTED_TRACK,
        commands::SOLO_SELECTED_TRACK,
        commands::SOLO_SAFE_TRACK,
        commands::ARM_SELECTED_TRACK,
        commands::MONITOR_SELECTED_TRACK,
    ];
    for id in all {
        assert_eq!(tick(&f, id), Some(false), "{id:?} off");
    }
    assert_eq!(
        tick(&f, commands::TOGGLE_TRACK_MASTER_SEND),
        Some(true),
        "it feeds the master"
    );
    assert_eq!(tick(&f, commands::FREEZE_SELECTED_TRACK), Some(false));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    for id in all.into_iter().chain([commands::TOGGLE_TRACK_MASTER_SEND]) {
        f.command(id);
    }
    for id in all {
        assert_eq!(
            tick(&f, id),
            Some(true),
            "{id:?} ticks once its command ran"
        );
    }
    assert_eq!(
        tick(&f, commands::TOGGLE_TRACK_MASTER_SEND),
        Some(false),
        "the feed cut"
    );
}

#[test]
fn mono_and_dim_switch_from_their_commands_and_tick_and_so_does_record_macro() {
    let mut f = Fixture::new();
    assert_eq!(tick(&f, commands::TOGGLE_MONO_MONITOR), Some(false));
    f.command(commands::TOGGLE_MONO_MONITOR);
    assert!(
        f.app.audio.handle.live().is_mono(),
        "the command reached the engine"
    );
    assert!(f.app.mixer.mono, "the mixer's Mono follows");
    assert_eq!(tick(&f, commands::TOGGLE_MONO_MONITOR), Some(true));
    f.command(commands::TOGGLE_DIM_MONITOR);
    assert!(f.app.audio.handle.live().is_dim() && f.app.mixer.dim);
    assert_eq!(tick(&f, commands::TOGGLE_DIM_MONITOR), Some(true));
    f.command(commands::TOGGLE_MONO_MONITOR);
    assert_eq!(
        tick(&f, commands::TOGGLE_MONO_MONITOR),
        Some(false),
        "and off again"
    );

    assert_eq!(tick(&f, commands::RECORD_MACRO), Some(false));
    f.command(commands::RECORD_MACRO);
    assert_eq!(
        tick(&f, commands::RECORD_MACRO),
        Some(true),
        "ticked while recording"
    );
}
