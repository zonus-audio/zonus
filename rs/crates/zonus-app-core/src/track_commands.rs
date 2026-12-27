//! The track commands (the C++ `MainComponent::perform` track verbs): adding a track or a VCA,
//! and the verbs that act on the selected track -- rename, duplicate, delete (the whole selection),
//! move, mute, solo, exclusive solo, solo-safe, always live, arm, monitor, its master send, its
//! folder's fold, its height. One implementation: the keys, the menu bar, the track-list menu and the add-track
//! button all come here.
//!
//! Coalesce VCA through `vca_coalesce`. The track verbs that render or read files are the app's:
//! Add Click Track (`click_fill`), Freeze (`gui_freeze.rs`), Flatten Comps (`gui_clip_audio.rs`);
//! Save as Template is `track_template_commands`.

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::commands::{self, CommandId};
use crate::header_menu as hm;
use crate::track_layout::{DEFAULT_TRACK_HEIGHT, TrackRows};
use crate::view_state::ViewState;

/// What a track command did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrackOutcome {
    /// Tracks came, went or moved: the engine builds them again.
    Structure,
    /// A switch or a value changed: the engine takes the live values.
    Params,
    /// Open the selected track's name field.
    Rename(zonus_box::Uuid),
    /// Only the view.
    View,
    /// Refused, and why, in words for the person.
    Refused(String),
    Nothing,
}

/// A track command carried out; None for any other command.
pub fn perform(
    id: CommandId,
    project: &mut Project,
    view: &mut ViewState,
    rows: &TrackRows,
) -> Option<TrackOutcome> {
    let structural = |p: &mut Project, v: &ViewState, menu_id: u32| {
        let Some(t) = v.selected_track() else {
            return TrackOutcome::Nothing;
        };
        // Structural verbs only: no device envelopes are named here.
        match hm::perform_track(p, v, rows, t, menu_id, &[]) {
            hm::MenuOutcome::Nothing => TrackOutcome::Nothing,
            _ => TrackOutcome::Structure,
        }
    };
    match id {
        // The selected VCA's fader baked into its members, back at unity, one undo step; refused
        // with the reason when it cannot be (`vca_coalesce`, the mixer's VCA menu's too).
        commands::COALESCE_VCA => {
            return Some(
                match crate::vca_coalesce::coalesce(project, view.selected_track()) {
                    Ok(()) => TrackOutcome::Params,
                    Err(why) => TrackOutcome::Refused(why),
                },
            );
        }
        // C++ `createInstrumentOutputTracks`: a folder around the track, and a track per extra
        // output fed by a send of its channels, one undo step; refused with the model's reason.
        commands::CREATE_INSTRUMENT_OUTPUT_TRACKS => {
            let Some(t) = view.selected_track() else {
                return Some(TrackOutcome::Nothing);
            };
            return Some(match project.can_create_tracks_for_instrument_outputs(t) {
                Ok(()) => {
                    project.create_tracks_for_instrument_outputs(t);
                    TrackOutcome::Structure
                }
                Err(why) => TrackOutcome::Refused(why),
            });
        }
        commands::ADD_TRACK => {
            let t = project.add_track("", zonus_box::Uuid::nil());
            view.select_track(Some(t));
            return Some(TrackOutcome::Structure);
        }
        commands::ADD_VCA_TRACK => {
            let t = project.add_vca_track("");
            view.select_track(Some(t));
            return Some(TrackOutcome::Structure);
        }
        commands::DUPLICATE_TRACK => return Some(structural(project, view, hm::DUPLICATE)),
        commands::DELETE_TRACK => return Some(structural(project, view, hm::DELETE)),
        commands::MOVE_TRACK_UP => return Some(structural(project, view, hm::MOVE_UP)),
        commands::MOVE_TRACK_DOWN => return Some(structural(project, view, hm::MOVE_DOWN)),
        _ => {}
    }
    let all = [
        commands::RENAME_TRACK,
        commands::MUTE_SELECTED_TRACK,
        commands::SOLO_SELECTED_TRACK,
        commands::SOLO_EXCLUSIVE_TRACK,
        commands::SOLO_SAFE_TRACK,
        commands::ALWAYS_LIVE_TRACK,
        commands::ARM_SELECTED_TRACK,
        commands::MONITOR_SELECTED_TRACK,
        commands::TOGGLE_TRACK_MASTER_SEND,
        commands::CYCLE_FOLDER_FOLD,
        commands::RESET_TRACK_HEIGHT,
    ];
    if !all.contains(&id) {
        return None;
    }
    let Some(t) = view.selected_track() else {
        return Some(TrackOutcome::Nothing);
    };
    let Some(row) = rows.find(t).map(|i| &rows.tracks[i]) else {
        return Some(TrackOutcome::Nothing);
    };
    let st = row.state;
    let caps = project.caps(t);
    Some(match id {
        commands::RENAME_TRACK => TrackOutcome::Rename(t),
        commands::MUTE_SELECTED_TRACK => {
            project.set_track_muted(t, !st.muted);
            TrackOutcome::Params
        }
        commands::SOLO_SELECTED_TRACK => {
            project.set_track_soloed(t, !st.soloed);
            TrackOutcome::Params
        }
        commands::SOLO_EXCLUSIVE_TRACK => {
            project.set_track_solo_exclusive(t);
            TrackOutcome::Params
        }
        commands::SOLO_SAFE_TRACK => {
            project.set_track_solo_safe(t, !st.solo_safe);
            TrackOutcome::Params
        }
        commands::ALWAYS_LIVE_TRACK if toggle_always_live(project, t, st.always_live) => {
            TrackOutcome::Params
        }
        commands::ARM_SELECTED_TRACK if caps.is_some_and(|c| c.allows_arm()) => {
            project.set_track_armed(t, !st.armed);
            TrackOutcome::Params
        }
        commands::MONITOR_SELECTED_TRACK if caps.is_some_and(|c| c.allows_monitoring()) => {
            project.set_track_monitoring(t, !st.monitoring);
            TrackOutcome::Params
        }
        commands::TOGGLE_TRACK_MASTER_SEND => {
            let on = project
                .track_box(t)
                .is_none_or(|b| !b.has(key::MASTER_SEND) || b.get(key::MASTER_SEND).to_bool());
            project.set_master_send(t, !on);
            TrackOutcome::Structure
        }
        commands::CYCLE_FOLDER_FOLD if row.folder => {
            project.set_track_collapse(t, (row.collapse + 1) % 3);
            TrackOutcome::View
        }
        commands::RESET_TRACK_HEIGHT => {
            project.set_track_height(t, DEFAULT_TRACK_HEIGHT);
            TrackOutcome::View
        }
        _ => TrackOutcome::Nothing,
    })
}

/// The selected track's switches as their commands tick in the menus and on the toolbars (C++
/// `getCommandInfo`'s `setTicked`): Mute, Solo, Freeze (the flag with its render, C++
/// `isFrozen`), Solo Safe, Arm, Monitor and Master Send; none without a selected track.
pub fn ticks(project: &Project, selected: Option<Uuid>) -> Vec<(CommandId, bool)> {
    let Some(t) = selected else {
        return Vec::new();
    };
    let Some(b) = project.track_box(t) else {
        return Vec::new();
    };
    let flag = |k: &str| b.get(k).to_bool();
    vec![
        (commands::MUTE_SELECTED_TRACK, flag(key::MUTED)),
        (commands::SOLO_SELECTED_TRACK, flag(key::SOLOED)),
        (
            commands::FREEZE_SELECTED_TRACK,
            project.is_track_edit_locked(t),
        ),
        (commands::SOLO_SAFE_TRACK, flag(key::SOLO_SAFE)),
        (commands::ARM_SELECTED_TRACK, flag(key::ARMED)),
        (commands::MONITOR_SELECTED_TRACK, flag(key::MONITORING)),
        (commands::TOGGLE_TRACK_MASTER_SEND, project.master_send(t)),
    ]
}

/// Always Live switched on `track` from `on_now` (the command, the track menu, a right click on its
/// FX pad), one undo step. False, and nothing done, on the master and a VCA, which have no FX
/// chain of their own to render ahead.
pub fn toggle_always_live(project: &mut Project, track: Uuid, on_now: bool) -> bool {
    if !project
        .caps(track)
        .is_some_and(|c| !c.is_master() && !c.is_vca())
    {
        return false;
    }
    project.set_track_always_live(track, !on_now);
    true
}
