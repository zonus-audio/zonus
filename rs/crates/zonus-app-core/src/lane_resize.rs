//! Resizing in the header column (the C++ `TrackHeaderColumn`'s grips): the bottom 5 px of an
//! envelope's band resizes that band, the bottom 5 px of a track's OWN region (its lane and take
//! folder, not its envelopes, whose edges are theirs) resizes the track. Both heights are view
//! state, so the drag writes as it goes and leaves no undo step; the delta is taken back through
//! the vertical zoom so the grip stays under the pointer at any zoom. A double click on a grip puts
//! the height back to the default.

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::arrangement::Arrangement;
use crate::track_layout::{
    AUTO_LANE_HEIGHT_MAX, AUTO_LANE_HEIGHT_MIN, DEFAULT_TRACK_HEIGHT, MAX_TRACK_HEIGHT,
    MIN_TRACK_HEIGHT, envelope_height_px,
};
use crate::typed_number::round_to_int;
use crate::view_state::ViewState;

/// The grip's height above an edge (`kGripH`).
const GRIP: i32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Track(Uuid),
    Envelope(Uuid),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneResize {
    pub grip: Grip,
    start_y: f64,
    /// The stored height when the drag began, unzoomed.
    start_h: i32,
}

impl Arrangement {
    /// The grip under viewport y in the header column: an envelope band's before the track's, as
    /// C++ asks them.
    pub fn grip_at(&self, view: &ViewState, y: f32) -> Option<Grip> {
        let cy = (f64::from(y) + self.scroll_y).floor() as i32;
        let on = |bottom: i32| cy >= bottom - GRIP && cy <= bottom;
        for lane in self.lanes() {
            for b in self.rows.envelope_bands(lane, view.zoom_y()) {
                if !b.overlay && on(b.top + b.height) {
                    return Some(Grip::Envelope(b.lane));
                }
            }
        }
        self.lanes().iter().find_map(|l| {
            let bottom = l.top + l.base + self.rows.fold_extra(l.index, view.zoom_y());
            on(bottom).then(|| Grip::Track(self.rows.tracks[l.index].id))
        })
    }
}

impl LaneResize {
    /// A press on `grip` at viewport y.
    pub fn press(a: &Arrangement, project: &Project, grip: Grip, y: f32) -> Self {
        let start_h = match grip {
            Grip::Track(id) => a
                .rows
                .find(id)
                .map_or(DEFAULT_TRACK_HEIGHT, |i| a.rows.tracks[i].height),
            Grip::Envelope(lane) => envelope_height_px(project.automation_lane_height(lane), 1.0),
        };
        Self {
            grip,
            start_y: f64::from(y) + a.scroll_y,
            start_h,
        }
    }

    /// The pointer at viewport y: the height written, clamped.
    pub fn drag_to(&self, a: &Arrangement, project: &mut Project, view: &ViewState, y: f32) {
        let zoom = view.zoom_y().max(1.0e-4);
        let delta = round_to_int((f64::from(y) + a.scroll_y - self.start_y) / zoom);
        match self.grip {
            Grip::Track(id) => project.set_track_height(
                id,
                (self.start_h + delta).clamp(MIN_TRACK_HEIGHT, MAX_TRACK_HEIGHT),
            ),
            Grip::Envelope(lane) => project.set_automation_lane_height(
                lane,
                (self.start_h + delta).clamp(AUTO_LANE_HEIGHT_MIN, AUTO_LANE_HEIGHT_MAX),
            ),
        }
    }
}

/// A double click on a grip: the default height again.
pub fn reset(project: &mut Project, grip: Grip) {
    match grip {
        Grip::Track(id) => project.set_track_height(id, DEFAULT_TRACK_HEIGHT),
        Grip::Envelope(lane) => project.set_automation_lane_height(lane, 0),
    }
}
