//! The commands that place a marker where a cursor is (the C++ `addMarkerAtPlayhead` case and
//! `ArrangementView::addMarkerAtMouse`, `addRegionMouseToPlayhead`, `addTempoPointAtMouse`,
//! `addMeterPointAtMouse`): each turns "where the playhead is" or "where the mouse is" -- a
//! timeline sample -- into the domain its marker lives in and hands it to the model. One undo step
//! each; the new marker is selected.

use zonus_model::project::Project;

use crate::arrangement::Arrangement;
use crate::view_state::ViewState;

/// The timeline sample under the mouse line at viewport x; None without one.
pub fn mouse_sample(
    a: &Arrangement,
    project: &Project,
    view: &ViewState,
    mouse_x: Option<f32>,
) -> Option<i64> {
    let x = mouse_x?;
    Some(
        a.sample_at_x(project, view, f64::from(x) + a.scroll_x)
            .max(0),
    )
}

/// A marker at `at`, named as the next one is, and selected.
pub fn add_marker(project: &mut Project, view: &mut ViewState, at: i64) {
    let name = project.markers().suggest_name();
    let index = project.add_marker(at, &name, 0, 0);
    view.select_marker(index);
}

/// A region from the mouse to the playhead, whichever is first; none when they meet. True when one
/// was made.
pub fn add_region(project: &mut Project, view: &mut ViewState, mouse: i64, playhead: i64) -> bool {
    if mouse == playhead {
        return false;
    }
    let (from, to) = (mouse.min(playhead), mouse.max(playhead));
    let name = project.markers().suggest_name();
    let index = project.add_marker(from, &name, 0, to - from);
    view.select_marker(index);
    true
}

/// A tempo point at `at`, at the tempo already in force there and of the kind of its run, so
/// adding it changes nothing until it is dragged.
pub fn add_tempo_point(project: &mut Project, at: i64) {
    let seconds = project.time_conv().to_seconds(at);
    project.add_tempo_point_at_time(seconds);
}

/// A meter change on the bar holding `at`, in the signature already in force there: a change
/// belongs to a bar, never to the middle of one.
pub fn add_meter_point(project: &mut Project, at: i64) {
    let beat = project
        .tempo_map()
        .time_to_beat(project.time_conv().to_seconds(at));
    let meter = project.meter_map();
    project.add_meter_point(meter.bar_for_beat(beat), meter.meter_at(beat));
}
