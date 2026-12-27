//! The pointer over the lanes (C++ `ArrangementView::hoverCursorAt`, `cursorForZone`): what a press
//! there would do, said before the button goes down. The comp splices and a fold's bottom edge are
//! asked first by their own gestures (`comp_edit`, `fold_resize`); this answers for the rest.
//!
//! The ⇧ point tool comes first of all: over a warp band it OVERRIDES what the band would otherwise
//! offer -- add off a marker, remove on one (C++ `warpToolAt`). The tempo and marker lanes answer
//! for themselves below.

use zonus_model::project::Project;

use crate::arrangement::Arrangement;
use crate::clip_hit::ClipZone;
use crate::marker_edit::MarkerZone;
use crate::take_edit::TakeEditKind;
use crate::view_state::ViewState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneCursor {
    Normal,
    /// Trims and a warp marker: sideways either way.
    Sideways,
    /// The gain line.
    UpDown,
    /// Two clips' shared boundary.
    Roll,
    /// A switch, not a drag: the fade corners, the loop switch.
    Hand,
    /// A clip's body, and a take slid with ⌥.
    Grab,
    /// The ⇧ tool off a marker: a diamond with a +.
    AddPoint,
    /// The ⇧ tool on a marker: a diamond with a −.
    RemovePoint,
}

impl Arrangement {
    /// The cursor at viewport (x, y) of the lanes; `tool` is the ⇧ point tool held, `slide` the
    /// take slide's modifier (⌥).
    pub fn lane_cursor(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
        tool: bool,
        slide: bool,
    ) -> LaneCursor {
        // An envelope's band, or one over the clips where its line is (C++
        // `AutomationLane::getMouseCursor`): the ⇧ tool removes on a point and adds off one;
        // without it an overlay's line shows the plain pointer, not the clip's under it.
        if let Some(band) = self.envelope_at(project, view, x, y) {
            if tool {
                return match self.envelope_point_at(project, view, band, x, y) {
                    Some(_) => LaneCursor::RemovePoint,
                    None => LaneCursor::AddPoint,
                };
            }
            if self.envelope_band_at(view, y).is_none() {
                return LaneCursor::Normal;
            }
        }
        let warp = self.warp_at(x, y);
        if tool && let Some(t) = warp.filter(|t| project.can_warp_clip(t.clip).is_ok()) {
            return match t.marker {
                Some(_) => LaneCursor::RemovePoint,
                None => LaneCursor::AddPoint,
            };
        }
        // A marker outranks what is under it: it lives in a band where nothing else claims the
        // mouse, on a take as on a clip.
        if warp.is_some_and(|t| t.marker.is_some()) {
            return LaneCursor::Sideways;
        }
        if let Some(hit) = self.take_edit_at(project, view, x, y, slide) {
            return match hit.kind {
                Some(TakeEditKind::TrimLeft | TakeEditKind::TrimRight) => LaneCursor::Sideways,
                Some(TakeEditKind::FadeIn | TakeEditKind::FadeOut) => LaneCursor::Hand,
                Some(TakeEditKind::Slide) => LaneCursor::Grab,
                None => LaneCursor::Normal,
            };
        }
        match self.clip_at(project, view, x, y).map(|h| h.zone) {
            Some(ClipZone::Body) => LaneCursor::Grab,
            Some(ClipZone::TrimLeft | ClipZone::TrimRight) => LaneCursor::Sideways,
            Some(ClipZone::FadeIn | ClipZone::FadeOut | ClipZone::LoopToggle) => LaneCursor::Hand,
            Some(ClipZone::Roll) => LaneCursor::Roll,
            Some(ClipZone::Gain) => LaneCursor::UpDown,
            None => LaneCursor::Normal,
        }
    }
}

impl Arrangement {
    /// The cursor over the tempo lane at strip (x, y), a lane `height` tall (C++
    /// `TempoLane::getMouseCursor`): only the ⇧ point tool's -- remove on a point, add off one, and
    /// nothing on the start anchor, which cannot go.
    pub fn tempo_cursor(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
        height: f32,
        tool: bool,
    ) -> LaneCursor {
        if !tool {
            return LaneCursor::Normal;
        }
        match self.tempo_point_at(project, view, x, y, height) {
            Some(0) => LaneCursor::Normal,
            Some(_) => LaneCursor::RemovePoint,
            None => LaneCursor::AddPoint,
        }
    }

    /// The cursor over the marker lane at strip x (C++ `MarkerLane::getMouseCursor`): the ⇧ point
    /// tool's -- remove on a marker, add off one -- while it is held; else sideways on a region's
    /// edge, which a drag resizes.
    pub fn marker_cursor(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        tool: bool,
    ) -> LaneCursor {
        let hit = self.marker_at(project, view, x);
        if tool {
            return match hit {
                Some(_) => LaneCursor::RemovePoint,
                None => LaneCursor::AddPoint,
            };
        }
        match hit.map(|(_, zone)| zone) {
            Some(MarkerZone::LeftEdge | MarkerZone::RightEdge) => LaneCursor::Sideways,
            _ => LaneCursor::Normal,
        }
    }
}
