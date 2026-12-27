//! The view state kept in the project (C++ `MainComponent::persistViewStateIntoProject`, called
//! before every save, and the restore in `adoptCurrentProjectGraph`): the selected track, the
//! zoom, mono waveforms, and the machine's bus set so the project travels with it. All view
//! properties: nothing undoable, and a save takes its saved revision after writing them.

use zonus_model::project::Project;

use crate::audio_routing::snapshot_busses_into_project;
use crate::audio_settings::AudioSettings;
use crate::view_state::ViewState;

/// `view` and the machine's busses written into `project`, just before it is saved.
pub fn persist_view_state(project: &mut Project, view: &ViewState, audio: &AudioSettings) {
    project.set_view_selected_track(view.selected_track().unwrap_or_default());
    project.set_view_zoom(view.zoom_x(), view.zoom_y());
    project.set_view_waveform_mono(view.is_waveform_mono());
    snapshot_busses_into_project(audio, project);
}

/// The view as `project` kept it, on open: the last project's selection dropped (its tracks are
/// gone), the saved track selected if the project still has it.
pub fn restore_view_state(project: &Project, view: &mut ViewState) {
    view.clear_all_selection();
    let track = project.view_selected_track();
    if !track.is_nil() && project.tracks().contains(&track) {
        view.select_track(Some(track));
    }
    let (x, y) = project.view_zoom();
    view.set_zoom_x(x);
    view.set_zoom_y(y);
    view.set_waveform_mono(project.view_waveform_mono());
}
