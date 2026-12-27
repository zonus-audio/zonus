//! The View menu's toggles (the C++ `MainComponent::perform` cases for them and their ticks in
//! `getCommandInfo`): auto-scroll, snap, the marker lane, the automation lanes, mono waveforms, the
//! grid over the clips, the master's lane and the project's waveform display, the envelope lanes'
//! height; and the view's starting state from `ui.json`
//! (`MainComponent`'s constructor). Where C++ keeps a toggle -- the settings, the view state or the
//! project's view properties -- it is kept here too.

use zonus_model::project::{Project, WaveformDisplay};

use crate::commands::{self, CommandId};
use crate::snap_grid::SnapGrid;
use crate::track_layout::{AUTO_LANE_HEIGHT_DEFAULT, AUTO_LANE_HEIGHT_MAX, AUTO_LANE_HEIGHT_MIN};
use crate::ui_settings::UiSettings;
use crate::view_state::{View, ViewState};

/// What a toggle changed, for the app to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewOutcome {
    /// The lanes again (envelopes, the master's lane, waveforms, the grid).
    Arrangement,
    /// The strips under the ruler: the marker lane came or went.
    Strips,
    /// Only a tick changed.
    Tick,
    /// The project's waveform display: the lanes again, and the analysis it needs asked for.
    Waveforms,
}

/// Taller / Shorter Envelope Lanes: a whole small lane's worth, so a few presses take them from
/// readable to out of the way and back.
pub const LANE_STEP: i32 = 12;

/// The display mode a View > Waveforms command chooses.
pub fn waveform_mode(id: CommandId) -> Option<WaveformDisplay> {
    Some(match id {
        commands::WAVEFORM_PLAIN => WaveformDisplay::Plain,
        commands::WAVEFORM_COLOURED => WaveformDisplay::Coloured,
        commands::WAVEFORM_SPECTROGRAM => WaveformDisplay::Spectrogram,
        _ => return None,
    })
}

/// The view as `ui.json` left it: snap, its resolution and targets, the grid over the clips.
pub fn view_from_settings(st: &UiSettings, view: &mut ViewState) {
    view.set_snap_enabled(st.snap_enabled);
    view.set_snap_grid(SnapGrid::from_int(st.snap_grid));
    view.set_snap_targets(
        st.snap_to_grid,
        st.snap_to_events,
        st.snap_to_markers,
        st.snap_to_playhead,
    );
    view.set_magnetic_snap(st.magnetic_snap);
    view.set_grid_over_clips(st.grid_over_clips);
    view.set_showing_hidden(View::Arrangement, st.show_hidden_arrangement);
    view.set_showing_hidden(View::Mixer, st.show_hidden_mixer);
}

/// Show Hidden Tracks as the view has it now, put into the settings: true when either panel's
/// differs from what they held, so the caller writes `ui.json`. Both the tracks corner and the
/// mixer's menu flip it, so the app asks after either (C++ `MainComponent` keeps it on its one
/// ViewState listener, written only when it differs).
pub fn take_hidden_from_view(st: &mut UiSettings, view: &ViewState) -> bool {
    let now = (
        view.is_showing_hidden(View::Arrangement),
        view.is_showing_hidden(View::Mixer),
    );
    if now == (st.show_hidden_arrangement, st.show_hidden_mixer) {
        return false;
    }
    (st.show_hidden_arrangement, st.show_hidden_mixer) = now;
    true
}

/// The view's keys -- snap, the ripple mode, the View toggles, the strips' heights, the
/// header column's width, Show Hidden Tracks -- copied from `from` onto `to`:
/// what the app writes over `ui.json` as it is now (`UiSettings::update_file`), leaving every other
/// key as another program left it.
pub fn take_view_keys(to: &mut UiSettings, from: &UiSettings) {
    to.autoscroll = from.autoscroll;
    to.snap_enabled = from.snap_enabled;
    to.snap_grid = from.snap_grid;
    to.snap_to_grid = from.snap_to_grid;
    to.snap_to_events = from.snap_to_events;
    to.snap_to_markers = from.snap_to_markers;
    to.snap_to_playhead = from.snap_to_playhead;
    to.magnetic_snap = from.magnetic_snap;
    to.ripple_mode = from.ripple_mode;
    to.grid_over_clips = from.grid_over_clips;
    to.marker_lane_visible = from.marker_lane_visible;
    to.automation_lane_visible = from.automation_lane_visible;
    to.take_row_height = from.take_row_height;
    to.track_header_width = from.track_header_width;
    to.tempo_lane_height = from.tempo_lane_height;
    to.marker_lane_height = from.marker_lane_height;
    to.show_hidden_arrangement = from.show_hidden_arrangement;
    to.show_hidden_mixer = from.show_hidden_mixer;
}

/// A View toggle carried out; None for any other command.
pub fn perform(
    id: CommandId,
    st: &mut UiSettings,
    view: &mut ViewState,
    project: &mut Project,
) -> Option<ViewOutcome> {
    if let Some(mode) = waveform_mode(id) {
        // A view property kept with the project: no undo step. A clip with a mode of its own
        // keeps it.
        project.set_view_waveform_display(mode);
        return Some(ViewOutcome::Waveforms);
    }
    Some(match id {
        commands::AUTOSCROLL => {
            st.autoscroll = !st.autoscroll;
            ViewOutcome::Tick
        }
        commands::TOGGLE_SNAP => {
            let on = !view.is_snap_enabled();
            view.set_snap_enabled(on);
            st.snap_enabled = on;
            ViewOutcome::Tick
        }
        commands::SHOW_MARKERS => {
            st.marker_lane_visible = !st.marker_lane_visible;
            ViewOutcome::Strips
        }
        commands::SHOW_AUTOMATION => {
            st.automation_lane_visible = !st.automation_lane_visible;
            ViewOutcome::Arrangement
        }
        commands::MONO_WAVEFORM => {
            // The view's, kept with the project as C++ keeps it (a view property: no undo step).
            let mono = !view.is_waveform_mono();
            view.set_waveform_mono(mono);
            project.set_view_waveform_mono(mono);
            ViewOutcome::Arrangement
        }
        commands::SHOW_GENERATED_WARP => {
            // The markers follow-tempo places: off by default, they restate the tempo map.
            let on = !view.show_generated_warp();
            view.set_show_generated_warp(on);
            ViewOutcome::Arrangement
        }
        commands::GRID_OVER_CLIPS => {
            let on = !view.is_grid_over_clips();
            view.set_grid_over_clips(on);
            st.grid_over_clips = on;
            ViewOutcome::Arrangement
        }
        commands::TOGGLE_MASTER_LANE => {
            let shown = project.is_master_lane_shown();
            project.set_show_master_lane(!shown);
            ViewOutcome::Arrangement
        }
        // What a drag snaps to, each target on its own (C++ `snapTarget*`).
        commands::SNAP_TARGET_GRID
        | commands::SNAP_TARGET_EVENTS
        | commands::SNAP_TARGET_MARKERS
        | commands::SNAP_TARGET_PLAYHEAD => {
            let mut t = [
                view.snap_to_grid(),
                view.snap_to_events(),
                view.snap_to_markers(),
                view.snap_to_playhead(),
            ];
            let i = match id {
                commands::SNAP_TARGET_GRID => 0,
                commands::SNAP_TARGET_EVENTS => 1,
                commands::SNAP_TARGET_MARKERS => 2,
                _ => 3,
            };
            t[i] = !t[i];
            view.set_snap_targets(t[0], t[1], t[2], t[3]);
            (st.snap_to_grid, st.snap_to_events) = (t[0], t[1]);
            (st.snap_to_markers, st.snap_to_playhead) = (t[2], t[3]);
            ViewOutcome::Tick
        }
        // Snap only when close (within 10 px).
        commands::TOGGLE_MAGNETIC_SNAP => {
            let on = !view.is_magnetic_snap();
            view.set_magnetic_snap(on);
            st.magnetic_snap = on;
            ViewOutcome::Tick
        }
        // The grid's resolution, the next of the nine, wrapping; the grid lines follow.
        commands::CYCLE_SNAP_RESOLUTION => {
            let g = view.snap_grid().next();
            view.set_snap_grid(g);
            st.snap_grid = g.to_int();
            ViewOutcome::Arrangement
        }
        // Every shown lane of the selected tracks, one step; with nothing selected every track's,
        // so the command always does something. A view property: no undo step.
        commands::AUTOMATION_LANES_TALLER | commands::AUTOMATION_LANES_SHORTER => {
            let step = if id == commands::AUTOMATION_LANES_TALLER {
                LANE_STEP
            } else {
                -LANE_STEP
            };
            project.nudge_automation_lane_heights(
                view.selected_tracks(),
                step,
                AUTO_LANE_HEIGHT_MIN,
                AUTO_LANE_HEIGHT_MAX,
                AUTO_LANE_HEIGHT_DEFAULT,
            );
            ViewOutcome::Arrangement
        }
        _ => return None,
    })
}

/// Whether a View toggle is on; None for any other command.
pub fn ticked(id: CommandId, st: &UiSettings, view: &ViewState, project: &Project) -> Option<bool> {
    if let Some(mode) = waveform_mode(id) {
        return Some(project.view_waveform_display() == mode);
    }
    Some(match id {
        commands::AUTOSCROLL => st.autoscroll,
        commands::TOGGLE_SNAP => view.is_snap_enabled(),
        commands::SHOW_MARKERS => st.marker_lane_visible,
        commands::SHOW_AUTOMATION => st.automation_lane_visible,
        commands::MONO_WAVEFORM => view.is_waveform_mono(),
        commands::GRID_OVER_CLIPS => view.is_grid_over_clips(),
        commands::SHOW_GENERATED_WARP => view.show_generated_warp(),
        commands::TOGGLE_MASTER_LANE => project.is_master_lane_shown(),
        commands::SNAP_TARGET_GRID => view.snap_to_grid(),
        commands::SNAP_TARGET_EVENTS => view.snap_to_events(),
        commands::SNAP_TARGET_MARKERS => view.snap_to_markers(),
        commands::SNAP_TARGET_PLAYHEAD => view.snap_to_playhead(),
        commands::TOGGLE_MAGNETIC_SNAP => view.is_magnetic_snap(),
        _ => return None,
    })
}
