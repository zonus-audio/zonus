//! Swiping a take into its comp (the C++ `ArrangementView`'s `paintComp`: `hitTestTakeLane`, the
//! drag, the release): a drag along a row of an open take folder paints that take over the range,
//! a click gives it the part under the pointer -- or, while the region is not comped yet, makes it
//! the take that plays the whole region. Click and swipe are told apart in pixels moved, so short
//! and long comps behave alike.

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::comp_map::{overlay_segment, segment_range_at};
use zonus_model::project::Project;

use crate::arrangement::Arrangement;
use crate::track_layout::{fold_height_px, take_row_height_px};
use crate::view_state::ViewState;

/// Pixels the pointer must move for a press to be a swipe rather than a click.
const SWIPE_PX: f64 = 4.0;

#[derive(Clone, Debug, PartialEq)]
pub struct TakeSwipe {
    pub comp: Uuid,
    /// The row: the take lane painted.
    pub lane: i32,
    region: (i64, i64),
    /// The swiped range so far, in samples, and where the press was in content x.
    pub from: i64,
    pub to: i64,
    start_x: f64,
    last_x: f64,
    /// A plain press on the name of the take that was already selected: a click names it, and
    /// leaves the comp as it was (the click was about the name).
    pub rename: Option<Uuid>,
}

/// An open take folder's row under a point: its comp, its lane, and where the row is in viewport y.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TakeRowHit {
    pub comp: Uuid,
    pub lane: i32,
    pub top: f32,
    pub height: f32,
}

impl Arrangement {
    /// The open folder's row under viewport (x, y): its comp and lane (`hitTestTakeLane`).
    pub fn take_lane_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
    ) -> Option<(Uuid, i32)> {
        self.take_row_at(project, view, x, y)
            .map(|h| (h.comp, h.lane))
    }

    /// The same, with where the row is drawn (`takeLaneRect`).
    pub fn take_row_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
    ) -> Option<TakeRowHit> {
        let lane = *self.lane_at(y)?;
        if lane.small {
            return None;
        }
        let cy = (f64::from(y) + self.scroll_y).floor() as i32;
        let cx = (f64::from(x) + self.scroll_x).floor() as i32;
        let band_top = lane.top + lane.base;
        let tc = project.time_conv();
        for f in &self.rows.tracks[lane.index].folds {
            let band_h = fold_height_px(f, self.rows.take_row_base, view.zoom_y());
            if cy < band_top || cy >= band_top + band_h {
                continue;
            }
            let Some(b) = project.graph().get_box(f.comp) else {
                continue;
            };
            let (rs, rl) = (boxtime::start(b, &tc), boxtime::loop_length(b, &tc));
            let x0 = self.x_of_sample(project, view, rs).max(0);
            let x1 = self.x_of_sample(project, view, rs + rl);
            let row_h = take_row_height_px(f.row_height, self.rows.take_row_base, view.zoom_y());
            let k = (cy - band_top) / row_h;
            if cx >= x0 && cx < x1 && k < f.lanes {
                let top = f64::from(band_top + k * row_h) - self.scroll_y;
                return Some(TakeRowHit {
                    comp: f.comp,
                    lane: k,
                    top: top as f32,
                    height: row_h as f32,
                });
            }
        }
        None
    }
}

impl TakeSwipe {
    /// A press on a take row at viewport x.
    pub fn press(
        a: &Arrangement,
        project: &Project,
        view: &ViewState,
        comp: Uuid,
        lane: i32,
        x: f32,
    ) -> Option<Self> {
        let tc = project.time_conv();
        let b = project.graph().get_box(comp)?;
        let region = (boxtime::start(b, &tc), boxtime::loop_length(b, &tc));
        let cx = f64::from(x) + a.scroll_x;
        let at = Self::sample_at(a, project, view, cx);
        Some(Self {
            comp,
            lane,
            region,
            from: at,
            to: at,
            start_x: cx,
            last_x: cx,
            rename: None,
        })
    }

    /// The timeline position at content x, raw (`sampleForX`): a swipe paints between the pointer's
    /// own positions and does not snap (C++ `ArrangementViewMouse` and `ArrangementViewDrag`).
    fn sample_at(a: &Arrangement, project: &Project, view: &ViewState, cx: f64) -> i64 {
        a.sample_at_x(project, view, cx)
    }

    /// The pointer at viewport x: the range swiped so far.
    pub fn drag_to(&mut self, a: &Arrangement, project: &Project, view: &ViewState, x: f32) {
        self.last_x = f64::from(x) + a.scroll_x;
        self.to = Self::sample_at(a, project, view, self.last_x);
    }

    /// Whether it is still a click: it never moved a swipe's width.
    pub fn is_click(&self) -> bool {
        (self.last_x - self.start_x).abs() < SWIPE_PX
    }

    /// The range drawn on the row while swiping, in samples; None while it is still a click.
    pub fn shown(&self) -> Option<(i64, i64)> {
        (!self.is_click()).then(|| (self.from.min(self.to), self.from.max(self.to)))
    }

    /// The release: the comp's map with this take over the swiped range or the part clicked, as one
    /// undo step. False when nothing changed.
    pub fn release(self, project: &mut Project) -> bool {
        let (rs, rl) = self.region;
        let segs = project.comp_segments(self.comp);
        let click = self.is_click();
        let before = project.graph().history_mark();
        project.graph_mut().begin_transaction();
        if click && segs.is_empty() {
            // Not comped yet: this take plays the whole region.
            project.set_active_take(self.comp, self.lane);
            project.set_comp_segments(self.comp, &[]);
        } else {
            let (from, to) = if click {
                segment_range_at(&segs, rs, rl, self.from.clamp(rs, rs + rl - 1))
            } else {
                (self.from.min(self.to), self.from.max(self.to))
            };
            let active = project.active_take(self.comp);
            let next = overlay_segment(&segs, rs, rs + rl, active, from, to, self.lane);
            if next != segs {
                project.set_comp_segments(self.comp, &next);
            }
        }
        project.graph_mut().commit_transaction();
        project.graph().history_mark() != before
    }
}
