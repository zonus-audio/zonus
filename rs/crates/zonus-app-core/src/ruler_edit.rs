//! The ruler's mouse (the C++ `TimeRuler::mouseDown/Drag/Up`): a drag sets the loop region -- from
//! where it began, or with one edge pinned when it began within 5 px of the other -- live on the
//! transport, kept in the project on the release; a click that never moved 3 px locates the
//! playhead. Both snap to the grid as the view does, ⌘ the other way. And the loop and punch
//! regions as bands over the lanes (`ArrangementView`'s punch / loop shading).
//!
//! The meter's menu on a bar's double click and typing a painted signature are `ruler_meter`'s.

use zonus_model::project::Project;

use crate::arrangement::Arrangement;
use crate::view_state::ViewState;

/// How near a loop edge a press takes it, and how far a press must move to be a drag.
const EDGE: f64 = 5.0;
const DRAG_THRESHOLD: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RulerGesture {
    /// The end that stays: the other edge of a loop being resized, or where a new one began.
    fixed: i64,
    origin_x: f64,
    moved: bool,
}

/// What the release did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RulerRelease {
    /// The loop region the drag left, and whether it loops (a zero-width drag does not).
    Loop {
        start: i64,
        end: i64,
        on: bool,
    },
    Locate(i64),
}

impl Arrangement {
    /// Which loop edge is within 5 px of viewport x: -1 the start, 1 the end, 0 neither (or no
    /// loop on).
    pub fn loop_edge_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        looped: Option<(i64, i64)>,
    ) -> i32 {
        let Some((s, e)) = looped else { return 0 };
        let cx = f64::from(x) + self.scroll_x;
        let near = |at: i64| (cx - f64::from(self.x_of_sample(project, view, at))).abs() <= EDGE;
        if near(s) {
            -1
        } else if near(e) {
            1
        } else {
            0
        }
    }

    /// The span `[from, to)` in samples as viewport x, None when it is empty.
    pub fn region_band(
        &self,
        project: &Project,
        view: &ViewState,
        span: Option<(i64, i64)>,
    ) -> Option<(f32, f32)> {
        let (s, e) = span?;
        let (a, b) = (
            self.x_of_sample(project, view, s),
            self.x_of_sample(project, view, e),
        );
        (b > a).then(|| {
            (
                (f64::from(a) - self.scroll_x) as f32,
                (f64::from(b) - self.scroll_x) as f32,
            )
        })
    }
}

impl RulerGesture {
    /// A press at viewport x; `looped` the loop region while looping is on.
    pub fn press(
        a: &Arrangement,
        project: &Project,
        view: &ViewState,
        x: f32,
        command: bool,
        looped: Option<(i64, i64)>,
    ) -> Self {
        let fixed = match (a.loop_edge_at(project, view, x, looped), looped) {
            (-1, Some((_, e))) => e,
            (1, Some((s, _))) => s,
            _ => {
                let snap = view.is_snap_enabled() != command;
                a.grid_sample_at_x(project, view, f64::from(x) + a.scroll_x, snap)
            }
        };
        Self {
            fixed,
            origin_x: f64::from(x),
            moved: false,
        }
    }

    /// The pointer at viewport x: the loop region it makes, once it is a drag.
    pub fn drag_to(
        &mut self,
        a: &Arrangement,
        project: &Project,
        view: &ViewState,
        x: f32,
        command: bool,
    ) -> Option<(i64, i64)> {
        if !self.moved && (f64::from(x) - self.origin_x).abs() < DRAG_THRESHOLD {
            return None; // a jiggle stays a click
        }
        self.moved = true;
        let snap = view.is_snap_enabled() != command;
        let cur = a.grid_sample_at_x(project, view, f64::from(x) + a.scroll_x, snap);
        Some((self.fixed.min(cur), self.fixed.max(cur)))
    }

    /// The release at viewport x.
    pub fn release(
        mut self,
        a: &Arrangement,
        project: &Project,
        view: &ViewState,
        x: f32,
        command: bool,
    ) -> RulerRelease {
        if self.moved
            && let Some((start, end)) = self.drag_to(a, project, view, x, command)
        {
            return RulerRelease::Loop {
                start,
                end,
                on: end > start,
            };
        }
        let snap = view.is_snap_enabled() != command;
        RulerRelease::Locate(a.grid_sample_at_x(project, view, f64::from(x) + a.scroll_x, snap))
    }
}
